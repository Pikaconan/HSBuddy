use crate::models::AppSettings;
use base64::{engine::general_purpose::STANDARD, Engine};
const PREFIX: &str = "dpapi:v1:";

#[cfg(windows)]
fn transform(input: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use std::{ffi::c_void, ptr::null_mut};
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    type Ptr = *mut c_void;
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            src: &Blob,
            description: Ptr,
            entropy: Ptr,
            reserved: Ptr,
            prompt: Ptr,
            flags: u32,
            out: &mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            src: &Blob,
            description: Ptr,
            entropy: Ptr,
            reserved: Ptr,
            prompt: Ptr,
            flags: u32,
            out: &mut Blob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(p: Ptr) -> Ptr;
    }
    let source = Blob {
        len: input.len().try_into().map_err(|_| "Key 过长")?,
        data: input.as_ptr().cast_mut(),
    };
    let mut result = Blob {
        len: 0,
        data: null_mut(),
    };
    // DPAPI reads source synchronously and owns the output until LocalFree.
    unsafe {
        let call = if encrypt {
            CryptProtectData
        } else {
            CryptUnprotectData
        };
        if call(
            &source,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            1,
            &mut result,
        ) == 0
            || result.data.is_null()
        {
            return Err("Windows 无法保护或读取 API Key，请重新设置".into());
        }
        let data = std::slice::from_raw_parts(result.data, result.len as usize).to_vec();
        LocalFree(result.data.cast());
        Ok(data)
    }
}
#[cfg(not(windows))]
fn transform(_: &[u8], _: bool) -> Result<Vec<u8>, String> {
    Err("需要 Windows DPAPI".into())
}

pub fn seal(url: &str, key: &str) -> Result<String, String> {
    if key.trim().is_empty() {
        return Ok(String::new());
    }
    let url = crate::ai_advisor::validate_ai_base_url(url)?;
    encrypt_payload(&url, key)
}

fn encrypt_payload(url: &str, key: &str) -> Result<String, String> {
    let bytes = serde_json::to_vec(&(url, key.trim())).map_err(|_| "Key 编码失败")?;
    Ok(format!(
        "{PREFIX}{}",
        STANDARD.encode(transform(&bytes, true)?)
    ))
}
pub fn bound(settings: &AppSettings, url: &str) -> Result<String, String> {
    let value = &settings.ai_advisor_api_key;
    if value.is_empty() {
        return Ok(String::new());
    }
    let err = "API Key 无效，请重新设置";
    let bytes = STANDARD
        .decode(value.strip_prefix(PREFIX).ok_or(err)?)
        .map_err(|_| err)?;
    let (endpoint, key): (String, String) =
        serde_json::from_slice(&transform(&bytes, false)?).map_err(|_| err)?;
    Ok(
        if endpoint == crate::ai_advisor::validate_ai_base_url(url)? {
            key
        } else {
            String::new()
        },
    )
}
pub fn stored(settings: &AppSettings) -> Result<String, String> {
    let key = &settings.ai_advisor_api_key;
    if key.is_empty() || key.starts_with(PREFIX) {
        Ok(key.clone())
    } else {
        // Legacy users could save a key before entering an address. Encrypt it
        // unbound so it cannot be forwarded to the next configured provider.
        let url = crate::ai_advisor::validate_ai_base_url(&settings.ai_advisor_base_url)
            .unwrap_or_default();
        encrypt_payload(&url, key)
    }
}
