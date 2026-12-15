//! exe にバージョン情報とマニフェスト（asInvoker）を埋め込む。
//!
//! バージョン情報や発行元の欄が空の exe は、ウイルス対策ソフトの機械学習による判定で
//! 疑われやすい。Cargo.toml の値から .rc を作り、毎回同じ内容で埋め込む。

use std::env;
use std::fs;
use std::path::PathBuf;

// アイコンの絵は本体と同じ関数で描く
#[path = "src/icon.rs"]
#[allow(dead_code)]
mod icon;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=res/shutdown-lens.exe.manifest");
    println!("cargo:rerun-if-changed=src/icon.rs");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    let major: u16 = env_num("CARGO_PKG_VERSION_MAJOR");
    let minor: u16 = env_num("CARGO_PKG_VERSION_MINOR");
    let patch: u16 = env_num("CARGO_PKG_VERSION_PATCH");
    let version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");

    let manifest = manifest_dir.join("res").join("shutdown-lens.exe.manifest");
    let manifest = rc_string(&manifest.to_string_lossy());

    let ico_path = out_dir.join("shutdown-lens.ico");
    fs::write(
        &ico_path,
        icon::ico_file(&[16, 20, 24, 32, 40, 48, 64], icon::NORMAL),
    )
    .expect("write .ico");
    let ico = rc_string(&ico_path.to_string_lossy());

    // RT_MANIFEST = 24, CREATEPROCESS_MANIFEST_RESOURCE_ID = 1, VS_VERSION_INFO = 1。アイコンは ID 1（エクスプローラーは最初のアイコンを使う）
    // winver.h を include すると SDK の include パスが必要になるので、定数は数値で書く。
    let rc = format!(
        r#"#pragma code_page(65001)
1 24 "{manifest}"
1 ICON "{ico}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3F
FILEFLAGS 0x0
FILEOS 0x40004
FILETYPE 0x1
FILESUBTYPE 0x0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "ShutdownLens contributors"
      VALUE "FileDescription", "ShutdownLens - reports what blocks Windows shutdown"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "shutdown-lens"
      VALUE "LegalCopyright", "MIT OR Apache-2.0"
      VALUE "OriginalFilename", "shutdown-lens.exe"
      VALUE "ProductName", "ShutdownLens"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );

    let rc_path = out_dir.join("shutdown-lens.rc");
    fs::write(&rc_path, rc).expect("write .rc");
    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_required()
        .expect("リソースの埋め込みに失敗（rc.exe が見つからない場合は Windows SDK を入れる）");
}

fn env_num(name: &str) -> u16 {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("{name} が数値でない"))
}

/// .rc の文字列リテラル用に `\` と `"` をエスケープする。
fn rc_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\"\"")
}
