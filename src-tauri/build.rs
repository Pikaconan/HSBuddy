use std::path::PathBuf;

/// Work around an upstream `tauri-codegen` caching quirk:
/// `EmbeddedAssets::compress_file` creates `<OUT_DIR>/tauri-codegen-assets/<hash>.<ext>`
/// and skips re-compressing whenever `out_path.exists()`. If a previous build was
/// interrupted mid-compression, a 0-byte or truncated brotli file stays cached and is
/// silently embedded into the release binary, causing `BrotliDecompress` to fail at
/// runtime and fall back to `index.html` (blank page / `Unexpected token '<'`).
fn purge_cached_codegen_assets() {
    let Ok(out_dir) = std::env::var("OUT_DIR") else {
        return;
    };
    let assets_dir = PathBuf::from(out_dir).join("tauri-codegen-assets");
    if assets_dir.exists() {
        let _ = std::fs::remove_dir_all(&assets_dir);
    }
}

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/32x32.png");
    println!("cargo:rerun-if-changed=icons/128x128.png");
    println!("cargo:rerun-if-changed=../dist");
    println!("cargo:rerun-if-changed=../dist/assets");
    purge_cached_codegen_assets();
    tauri_build::build()
}
