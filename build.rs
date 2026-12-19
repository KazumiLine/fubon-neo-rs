//! 依 target 選擇 vendored `libfubon` 原生庫、設定連結與 rpath，
//! 並把原生庫複製到產出目錄（profile dir 與其 `deps/`）旁邊，
//! 讓 `cargo test` 與下游 binary 都能直接載入。
//!
//! 支援 target：
//! - linux x86_64 / aarch64（glibc；無 musl 版）
//! - macos x86_64 / aarch64
//! - windows x86_64 / x86（x86 import library 由 DLL 匯出表自行產生，見 vendor/PROVENANCE.md）
//!
//! 環境變數覆寫：
//! - `FUBON_NEO_LIB_DIR`：改用指定目錄內的原生庫（檔名依 OS 慣例）。
//! - `FUBON_NEO_NO_COPY=1`：不複製原生庫到產出目錄（自行部署時用）。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());

    let (rid, lib_file) = match (target_os.as_str(), target_arch.as_str()) {
        ("linux", "x86_64") => ("linux-x64", "libfubon.so"),
        ("linux", "aarch64") => ("linux-arm64", "libfubon.so"),
        ("macos", "x86_64") => ("osx-x64", "libfubon.dylib"),
        ("macos", "aarch64") => ("osx-arm64", "libfubon.dylib"),
        ("windows", "x86_64") => ("win-x64", "fubon.dll"),
        ("windows", "x86") => ("win-x86", "fubon.dll"),
        _ => panic!(
            "fubon-neo: 不支援的 target {target_os}/{target_arch}。\
             官方 libfubon 僅提供 linux x86_64/aarch64、macos x86_64/aarch64、\
             windows x86_64/x86；若你有其他平台的 libfubon，\
             可用 FUBON_NEO_LIB_DIR 指定目錄並自行確認 ABI（UniFFI contract v26）。"
        ),
    };

    let lib_dir = match env::var_os("FUBON_NEO_LIB_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => manifest_dir.join("vendor").join(rid),
    };
    let lib_path = lib_dir.join(lib_file);
    if !lib_path.exists() {
        panic!(
            "fubon-neo: 找不到原生庫 {}（rid={rid}）。\
             請確認 vendor/ 完整，或用 FUBON_NEO_LIB_DIR 指定 libfubon 所在目錄。",
            lib_path.display()
        );
    }

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", lib_path.display());
    println!("cargo:rerun-if-env-changed=FUBON_NEO_LIB_DIR");
    println!("cargo:rerun-if-env-changed=FUBON_NEO_NO_COPY");

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=dylib=fubon");

    // rpath：原生庫與執行檔同目錄（$ORIGIN / @loader_path），
    // 以及 cargo test 執行檔所在的 deps/ 上一層。
    match target_os.as_str() {
        "linux" => {
            println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
            println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/..");
        }
        "macos" => {
            println!("cargo:rustc-link-arg=-Wl,-rpath,@loader_path");
            println!("cargo:rustc-link-arg=-Wl,-rpath,@loader_path/..");
        }
        _ => {}
    }

    if env::var_os("FUBON_NEO_NO_COPY").is_none() {
        if let Some(profile_dir) = profile_dir() {
            copy_lib(&lib_path, &profile_dir.join(lib_file));
            copy_lib(&lib_path, &profile_dir.join("deps").join(lib_file));
        }
    }
}

/// OUT_DIR 在 <target>/<profile>/build/... 之下，profile dir 是 build 的上一層。
fn profile_dir() -> Option<PathBuf> {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR")?);
    for anc in out_dir.ancestors() {
        if anc.file_name().is_some_and(|n| n == "build") {
            return anc.parent().map(Path::to_path_buf);
        }
    }
    out_dir.ancestors().nth(3).map(Path::to_path_buf)
}

fn copy_lib(src: &Path, dst: &Path) {
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    // 內容相同就不覆寫，避免觸發不必要的重新連結/檔案鎖定問題（Windows）。
    let same = match (fs::metadata(src), fs::metadata(dst)) {
        (Ok(a), Ok(b)) => a.len() == b.len(),
        _ => false,
    };
    if !same {
        if let Err(e) = fs::copy(src, dst) {
            println!(
                "cargo:warning=fubon-neo: 複製原生庫到 {} 失敗: {e}；\
                 執行時請自行把 {} 放到執行檔旁邊",
                dst.display(),
                src.display()
            );
        }
    }
}
