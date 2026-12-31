//! Gives `matty.exe` its icon and version details on Windows: Explorer,
//! the taskbar and the window's title bar all read the icon from the
//! binary, and GPUI loads resource 1 as each window's icon. The icon is
//! `packaging/icons/matty.ico`, which `packaging/icons/make.py` draws.

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Windows gives the main thread the stack the linker reserves, 1 MiB
    // unless told otherwise; Linux and macOS give it 8. A debug build needs
    // just over 1 MiB to draw its first frame, so it overflowed at launch.
    // The reserve is address space: memory is used only as the stack grows.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:{}", 8 * 1024 * 1024);
    }

    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let icon = manifest_dir.join("../../packaging/icons/matty.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon = icon
        .canonicalize()
        .expect("packaging/icons/matty.ico exists");

    // A Windows version is four numbers. The fourth ranks the pre-release
    // (scripts/windows-package does the same for the MSI), so each beta's
    // matty.exe is newer than the last and an installer replaces it.
    let version = env::var("CARGO_PKG_VERSION").expect("set by cargo");
    let (release, pre) = version.split_once('-').unwrap_or((&version, ""));
    let mut parts = release
        .split(['.', '+'])
        .take(3)
        .map(|part| part.parse::<u16>().unwrap_or(0));
    let [major, minor, patch] = [(); 3].map(|()| parts.next().unwrap_or(0));
    let rank = pre_release_rank(pre);

    let rc = format!(
        r#"#include <winver.h>

1 ICON "{icon}"

VS_VERSION_INFO VERSIONINFO
FILEVERSION {major},{minor},{patch},{rank}
PRODUCTVERSION {major},{minor},{patch},{rank}
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Karya Labs"
      VALUE "FileDescription", "Matty"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "matty"
      VALUE "OriginalFilename", "matty.exe"
      VALUE "ProductName", "Matty"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        // rc.exe reads a string's backslashes as escapes.
        icon = icon
            .display()
            .to_string()
            .replace(r"\\?\", "")
            .replace('\\', r"\\"),
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by cargo")).join("matty.rc");
    fs::write(&out, rc).expect("write matty.rc");
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_optional()
        .expect("compile matty.rc");
}

/// Orders pre-releases below their release within one number: alpha.N is
/// N, beta.N is 300 + N, rc.N is 600 + N, and the release itself is 999.
fn pre_release_rank(pre: &str) -> u16 {
    if pre.is_empty() {
        return 999;
    }
    let (kind, number) = pre.split_once('.').unwrap_or((pre, "0"));
    let number = number.parse::<u16>().unwrap_or(0).min(299);
    match kind {
        "alpha" => number,
        "beta" => 300 + number,
        "rc" => 600 + number,
        _ => 0,
    }
}
