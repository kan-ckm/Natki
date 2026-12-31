// the previous, play and next buttons windows shows under the app's picture when the pointer rests on its taskbar button

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows::core::w;
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TaskbarList, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THB_FLAGS, THB_ICON,
    THB_TOOLTIP, THUMBBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, RegisterWindowMessageW, HICON, SM_CXSMICON, WM_COMMAND, WM_DPICHANGED, WM_NCDESTROY, WM_SETTINGCHANGE,
};

use crate::backend::Wake;
use crate::tray_types::TrayCommand;

// far from the small numbers menus use
const FIRST_ID: u32 = 0x4e00;
const SUBCLASS: usize = 0x6e61;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub playing: bool,
    pub can_prev: bool,
    pub can_play: bool,
    pub can_next: bool,
    // the tips are in this language
    pub lang: u8,
}

// what the window's messages leave for the next frame
struct Hook {
    // explorer sends this whenever it makes the window a taskbar button, and only from then on can the button hold others
    button_made: u32,
    fresh: AtomicBool,
    restyled: AtomicBool,
    presses: Mutex<Vec<TrayCommand>>,
    wake: Wake,
}

struct Glyphs {
    prev: HICON,
    play: HICON,
    pause: HICON,
    next: HICON,
}

pub struct ThumbBar {
    hwnd: HWND,
    list: ITaskbarList3,
    hook: Arc<Hook>,
    glyphs: Option<Glyphs>,
    shown: Option<Shown>,
    added: bool,
}

impl ThumbBar {
    // on the thread that owns the window, where its messages arrive
    pub fn start(hwnd: *mut std::ffi::c_void, wake: Wake) -> Option<Self> {
        let hwnd = HWND(hwnd);
        unsafe {
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
            list.HrInit().ok()?;
            let hook = Arc::new(Hook {
                button_made: RegisterWindowMessageW(w!("TaskbarButtonCreated")),
                fresh: AtomicBool::new(false),
                restyled: AtomicBool::new(false),
                presses: Mutex::default(),
                wake,
            });
            // the window keeps a share of its own until it's unhooked
            let share = Arc::into_raw(hook.clone());
            if !SetWindowSubclass(hwnd, Some(on_message), SUBCLASS, share as usize).as_bool() {
                drop(Arc::from_raw(share));
                return None;
            }
            Some(Self { hwnd, list, hook, glyphs: None, shown: None, added: false })
        }
    }

    pub fn presses(&self) -> Vec<TrayCommand> {
        self.hook.presses.lock().map(|mut presses| std::mem::take(&mut *presses)).unwrap_or_default()
    }

    // only talks to explorer when something really changed
    pub fn show(&mut self, shown: Shown) {
        let fresh = self.hook.fresh.swap(false, Ordering::AcqRel);
        let restyled = self.hook.restyled.swap(false, Ordering::AcqRel);
        if fresh {
            self.added = false;
        }
        let old = if restyled { self.glyphs.take() } else { None };
        if !fresh && self.glyphs.is_some() && self.shown == Some(shown) {
            return;
        }
        if self.glyphs.is_none() {
            self.glyphs = Glyphs::draw(self.hwnd);
        }
        let Some(glyphs) = &self.glyphs else { return };
        let (toggle, toggle_tip) = if shown.playing { (glyphs.pause, "Pause") } else { (glyphs.play, "Play") };
        let buttons = [
            button(0, glyphs.prev, "Previous", shown.can_prev),
            button(1, toggle, toggle_tip, shown.can_play),
            button(2, glyphs.next, "Next", shown.can_next),
        ];
        unsafe {
            // before explorer has made the taskbar button this fails, and its message brings us back here
            if !self.added {
                self.added = self.list.ThumbBarAddButtons(self.hwnd, &buttons).is_ok();
            }
            // also after adding: explorer keeps buttons it was given before, and then only takes updates
            let _ = self.list.ThumbBarUpdateButtons(self.hwnd, &buttons);
        }
        self.shown = Some(shown);
        // explorer has the new ones by now
        drop(old);
    }
}

impl Drop for ThumbBar {
    fn drop(&mut self) {
        unsafe {
            // false when the window went first, which already gave its share back
            if RemoveWindowSubclass(self.hwnd, Some(on_message), SUBCLASS).as_bool() {
                Arc::decrement_strong_count(Arc::as_ptr(&self.hook));
            }
        }
    }
}

unsafe extern "system" fn on_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, share: usize) -> LRESULT {
    let hook = &*(share as *const Hook);
    match msg {
        WM_COMMAND if (wparam.0 >> 16) as u32 & 0xffff == THBN_CLICKED => {
            let press = match (wparam.0 as u32 & 0xffff).wrapping_sub(FIRST_ID) {
                0 => Some(TrayCommand::Previous),
                1 => Some(TrayCommand::PlayPause),
                2 => Some(TrayCommand::Next),
                _ => None,
            };
            if let Some(press) = press {
                if let Ok(mut presses) = hook.presses.lock() {
                    presses.push(press);
                }
                (hook.wake)();
                return LRESULT(0);
            }
        }
        WM_SETTINGCHANGE | WM_DPICHANGED => {
            hook.restyled.store(true, Ordering::Release);
            (hook.wake)();
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(on_message), SUBCLASS);
            let done = DefSubclassProc(hwnd, msg, wparam, lparam);
            drop(Arc::from_raw(share as *const Hook));
            return done;
        }
        _ if msg == hook.button_made && msg != 0 => {
            hook.fresh.store(true, Ordering::Release);
            (hook.wake)();
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

fn button(at: u32, glyph: HICON, tip: &'static str, enabled: bool) -> THUMBBUTTON {
    let mut button = THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: FIRST_ID + at,
        hIcon: glyph,
        dwFlags: if enabled { THBF_ENABLED } else { THBF_DISABLED },
        ..Default::default()
    };
    // the last place stays zero, which is where the tip ends
    let room = button.szTip.len() - 1;
    for (to, from) in button.szTip[..room].iter_mut().zip(crate::i18n::tr_str(tip).encode_utf16()) {
        *to = from;
    }
    button
}

impl Glyphs {
    fn draw(hwnd: HWND) -> Option<Self> {
        let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(hwnd).max(96)) }.clamp(16, 64) as u32;
        let ink = if taskbar_is_light() { [0x1c, 0x1c, 0x1c] } else { [0xff, 0xff, 0xff] };
        // the skip arrows are wide and the others tall, so these come out the same height
        let icon = |name: &str, fill: f32| glyph(name, side, fill, ink);
        let mut made = Self { prev: HICON::default(), play: HICON::default(), pause: HICON::default(), next: HICON::default() };
        made.prev = icon("prev", 0.94)?;
        made.play = icon("play", 0.72)?;
        made.pause = icon("pause", 0.72)?;
        made.next = icon("next", 0.94)?;
        Some(made)
    }
}

impl Drop for Glyphs {
    fn drop(&mut self) {
        for icon in [self.prev, self.play, self.pause, self.next] {
            if !icon.is_invalid() {
                let _ = unsafe { DestroyIcon(icon) };
            }
        }
    }
}

fn glyph(name: &str, side: u32, fill: f32, ink: [u8; 3]) -> Option<HICON> {
    let inner = ((side as f32 * fill).round() as u32).clamp(1, side);
    let mask = crate::ui::icon_mask(name, inner)?;
    let pad = (side - inner) / 2;
    let mut colors = vec![0u8; (side * side * 4) as usize];
    for (i, alpha) in mask.into_iter().enumerate() {
        let (x, y) = (i as u32 % inner + pad, i as u32 / inner + pad);
        let at = ((y * side + x) * 4) as usize;
        colors[at..at + 4].copy_from_slice(&[ink[2], ink[1], ink[0], alpha]);
    }
    // the colours carry the alpha, the old one bit mask only has to be there, in rows of whole words
    let solid = vec![0u8; (side.div_ceil(16) * 2 * side) as usize];
    unsafe { CreateIcon(None, side as i32, side as i32, 1, 32, solid.as_ptr(), colors.as_ptr()) }.ok()
}

// the picture's frame follows the taskbar's own light or dark, and white buttons would vanish on a light one
fn taskbar_is_light() -> bool {
    let (mut light, mut size) = (0u32, 4u32);
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut size),
        )
    };
    read == ERROR_SUCCESS && light != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, GetIconInfo, SendMessageW, ICONINFO, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW};

    #[test]
    fn clicks_reach_the_player_and_the_window_lets_go() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("natki"), WS_OVERLAPPEDWINDOW, 0, 0, 200, 100, None, None, None, None).expect("window");
            let woken = Arc::new(AtomicBool::new(false));
            let flag = woken.clone();
            let mut bar = ThumbBar::start(hwnd.0, Arc::new(move || flag.store(true, Ordering::Release))).expect("thumb bar");
            let hook = Arc::downgrade(&bar.hook);
            let shown = Shown { playing: false, can_prev: true, can_play: true, can_next: false, lang: 0 };
            bar.show(shown);
            let glyphs = bar.glyphs.as_ref().expect("glyphs");
            for icon in [glyphs.prev, glyphs.play, glyphs.pause, glyphs.next] {
                assert!(GetIconInfo(icon, &mut ICONINFO::default()).is_ok());
            }
            for at in [2, 0, 1, 7] {
                SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(((THBN_CLICKED << 16) | (FIRST_ID + at)) as usize)), None);
            }
            assert!(woken.load(Ordering::Acquire));
            assert_eq!(bar.presses(), [TrayCommand::Next, TrayCommand::Previous, TrayCommand::PlayPause]);
            assert!(bar.presses().is_empty());
            // an ordinary command isn't a press
            SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(FIRST_ID as usize)), None);
            assert!(bar.presses().is_empty());
            // a new taskbar button has none of ours yet
            SendMessageW(hwnd, bar.hook.button_made, None, None);
            assert!(bar.hook.fresh.load(Ordering::Acquire));
            bar.show(shown);
            assert!(!bar.hook.fresh.load(Ordering::Acquire));
            // either may go first
            DestroyWindow(hwnd).expect("destroyed");
            assert_eq!(hook.strong_count(), 1);
            drop(bar);
            assert_eq!(hook.strong_count(), 0);
        }
    }

    #[test]
    fn tips_end_inside_their_room() {
        let made = button(1, HICON::default(), "Pause", true);
        assert_eq!(String::from_utf16_lossy(&made.szTip[..5]), "Pause");
        assert_eq!((made.szTip[5], made.iId), (0, FIRST_ID + 1));
    }
}
