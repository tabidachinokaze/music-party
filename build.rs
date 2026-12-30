//! 把程序图标和版本说明编进 exe。1 号图标是窗口和任务栏用的那个，托盘也取它。
//! 任务管理器的“启动应用”里显示的名字，就是这里的 FileDescription。
use std::{env, fs, path::Path};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets/icon.ico");
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {}
        // AppImage 里带了几个不是每个系统都有的库，放在程序旁边的 lib 里
        Ok("linux") => return println!("cargo::rustc-link-arg-bins=-Wl,-rpath,$ORIGIN/../lib,--disable-new-dtags"),
        _ => return,
    }
    let v = env::var("CARGO_PKG_VERSION").unwrap();
    let n = v.split(['.', '-', '+']).take(3).collect::<Vec<_>>().join(",");
    let icon = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/icon.ico").to_string_lossy().replace('\\', "/");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {n},0
PRODUCTVERSION {n},0
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "080404B0"
    BEGIN
      VALUE "FileDescription", "一起听"
      VALUE "ProductName", "一起听"
      VALUE "FileVersion", "{v}"
      VALUE "ProductVersion", "{v}"
      VALUE "OriginalFilename", "music-party.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x804, 1200
  END
END
"#
    );
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("app.rc");
    fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap()
}
