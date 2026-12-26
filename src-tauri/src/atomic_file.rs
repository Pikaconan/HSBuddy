use std::{fs, io::Write, path::Path};

pub fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| format!("创建临时文件失败: {e}"))?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        // Same directory. std uses MoveFileExW with MOVEFILE_REPLACE_EXISTING on Windows.
        fs::rename(&tmp, path)
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(tmp);
        format!("原子替换失败: {e}")
    })
}
#[test]
fn concurrent_replaces_are_complete_and_failure_preserves_target() {
    let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::thread::scope(|s| {
        for i in 1..5 {
            let p = &path;
            s.spawn(move || replace(p, &[i; 4096]).unwrap());
        }
    });
    let data = fs::read(&path).unwrap();
    assert_eq!(data, vec![data[0]; 4096]);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert!(replace(&path, b"partial").is_err());
        assert_eq!(fs::read(&path).unwrap(), data);
        drop(lock);
    }
    fs::remove_file(path).unwrap();
}
