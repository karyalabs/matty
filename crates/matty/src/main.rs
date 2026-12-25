//! The `matty` binary: parses the command line and starts the app.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(windows)]
use windows::Win32::System::Console::{STD_ERROR_HANDLE, STD_HANDLE, STD_OUTPUT_HANDLE};

// Explorer and browser callbacks must not open a console. Explicit CLI
// requests can still write to the console they were launched from.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "attaching to the parent console is a Win32 call"
)]
fn attach_cli_console(output: STD_HANDLE) {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle};

    // SAFETY: both arguments are Win32 constants. The borrowed standard
    // handle is only checked, never closed. Leave redirected output alone.
    unsafe {
        if !GetStdHandle(output).is_ok_and(|handle| !handle.is_invalid()) {
            // Failure is expected if the caller has no console.
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Keeps glibc from holding on to the memory of decoded pictures. Left
/// alone, it raises its threshold for `mmap` after the first big free, so
/// later pictures come from the heap and leave holes there that stay
/// resident. Fixed thresholds give every buffer this large a mapping of its
/// own, which goes back to the system when it is freed.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[expect(unsafe_code, reason = "glibc's malloc is tuned through a C call")]
fn return_large_buffers() {
    use std::ffi::c_int;

    const M_TRIM_THRESHOLD: c_int = -1;
    const M_MMAP_THRESHOLD: c_int = -3;
    unsafe extern "C" {
        fn mallopt(param: c_int, value: c_int) -> c_int;
    }
    // SAFETY: `mallopt` takes plain integers, and `main` calls this before
    // any other thread starts. If glibc refuses a value, it keeps its own.
    unsafe {
        mallopt(M_MMAP_THRESHOLD, 256 << 10);
        // Setting one threshold also freezes the other, at 128 KiB. That is
        // less than drawing a frame frees, so the heap would shrink and grow
        // again every frame.
        mallopt(M_TRIM_THRESHOLD, 8 << 20);
    }
}

#[expect(
    clippy::print_stdout,
    reason = "--version and --help answer on stdout before the app or its logger starts"
)]
fn main() -> ExitCode {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    return_large_buffers();
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        // A Matty already running takes this launch's link, or only comes
        // forward, and this one exits (#84).
        None if matty_app::instance::forward(None) => ExitCode::SUCCESS,
        None => {
            matty_app::run();
            ExitCode::SUCCESS
        }
        // The login item's launch; a Matty already running takes it, as a
        // plain launch does.
        Some(matty_app::login_item::AT_LOGIN) if matty_app::instance::forward(None) => {
            ExitCode::SUCCESS
        }
        Some(matty_app::login_item::AT_LOGIN) => {
            matty_app::run_at_login();
            ExitCode::SUCCESS
        }
        Some("--offline") => {
            matty_app::run_offline();
            ExitCode::SUCCESS
        }
        Some("--demo") => {
            #[cfg(windows)]
            attach_cli_console(STD_ERROR_HANDLE);
            let Some(path) = args.next() else {
                eprintln!("matty: --demo needs a demo.sqlite file");
                return ExitCode::from(2);
            };
            match std::fs::read(&path) {
                Ok(snapshot) => {
                    matty_app::run_demo(Vec::leak(snapshot));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("matty: cannot read {path}: {error}");
                    ExitCode::from(2)
                }
            }
        }
        Some("--version" | "-V") => {
            #[cfg(windows)]
            attach_cli_console(STD_OUTPUT_HANDLE);
            println!("matty {}", matty_app::VERSION);
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") => {
            #[cfg(windows)]
            attach_cli_console(STD_OUTPUT_HANDLE);
            println!(
                "matty {}\n\nUSAGE:\n    matty [--offline | --at-login | --demo <file> | --version | --help | <link>]\n\n    --offline    open the last account's cache without connecting\n    --at-login   how the login item starts Matty; minimized if Launch minimized is on\n    --demo       open a sample workspace (the web demo's demo.sqlite) without connecting\n    <link>       open a matty://, mattermost:// or https:// link: a channel, a post, or the SSO hand-off",
                matty_app::VERSION
            );
            ExitCode::SUCCESS
        }
        // A deep link, such as the SSO hand-off a browser passes to
        // `matty mattermost://…` on systems that launch the handler.
        Some(link) if link.contains("://") && matty_app::instance::forward(Some(link)) => {
            ExitCode::SUCCESS
        }
        Some(link) if link.contains("://") => {
            matty_app::run_with_links(vec![link.to_string()]);
            ExitCode::SUCCESS
        }
        Some(other) => {
            #[cfg(windows)]
            attach_cli_console(STD_ERROR_HANDLE);
            eprintln!("matty: unknown argument `{other}`; try `matty --help`");
            ExitCode::from(2)
        }
    }
}
