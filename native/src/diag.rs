// writes startup gpu info, failures and panics to natki.log, cleaned so it can be posted in public, and shows a dialog on windows if the window cannot open

use natki_core::logs::Cleaner;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
// one cleaner for the whole run, so an address keeps its label from the first line to the last
static CLEANER: Mutex<Option<Cleaner>> = Mutex::new(None);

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
    let prev_log = p.with_file_name("natki.prev.log");
    let _ = fs::rename(p, &prev_log);
    clean_file(&prev_log);
    let header = format!("natki {} ({}/{})\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let _ = fs::write(p, header);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // the panic may have started while a line was being written, so this never waits for that
        let line = format!("panic: {info}");
        match CLEANER.try_lock() {
            Ok(mut held) => write_line(held.get_or_insert_with(Cleaner::for_this_user), &line),
            Err(_) => write_line(&mut Cleaner::for_this_user(), &line),
        }
        prev(info);
    }));
}

// versions up to 2.10.0 wrote links and addresses as they were, and this is the file people send
fn clean_file(file: &Path) {
    let Ok(bytes) = fs::read(file) else { return };
    let text = String::from_utf8_lossy(&bytes);
    let clean = Cleaner::for_this_user().clean(&text);
    if clean != text {
        let _ = fs::write(file, clean);
    }
}

pub fn log(line: &str) {
    let mut held = CLEANER.lock().unwrap_or_else(|e| e.into_inner());
    write_line(held.get_or_insert_with(Cleaner::for_this_user), line);
}

fn write_line(cleaner: &mut Cleaner, line: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path()) {
        let entry = format!("{} {}\n", natki_core::logs::clock(), cleaner.clean(line));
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
