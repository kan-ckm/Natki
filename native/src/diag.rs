// writes startup gpu info and panics to natki.log and shows a dialog on windows if the window cannot open

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static LOG_LOCK: Mutex<()> = Mutex::new(());

fn path() -> &'static PathBuf {
    LOG_PATH.get_or_init(|| {
        let dir = natki_core::profiles::base_dir();
        let _ = fs::create_dir_all(&dir);
        dir.join("natki.log")
    })
}

pub fn init() {
    let p = path();
    // the last run's log stays beside the new one, since reopening the app is what people do right after something went wrong
    let _ = fs::rename(p, p.with_file_name("natki.prev.log"));
    let header = format!("natki {} ({}/{})\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let _ = fs::write(p, header);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(&format!("panic: {info}"));
        prev(info);
    }));
}

pub fn log(line: &str) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path()) {
        let entry = format!("{line}\n");
        let _ = f.write_all(entry.as_bytes());
    }
}

pub fn fatal(msg: &str) {
    eprintln!("{msg}");
    log(&format!("fatal: {msg}"));
    #[cfg(target_os = "windows")]
    show_windows_error(msg);
}

#[cfg(target_os = "windows")]
fn show_windows_error(msg: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let body = format!("{msg}\n\nLog saved to:\n{}", path().display());
    let wide = |s: &str| OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let text = wide(&body);
    let title = wide("Natki failed to start");
    unsafe {
        MessageBoxW(core::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x0000_0010);
    }
}
