// which keys do what, whatever the keyboard layout

use super::*;

// allows regular text, AltGr (Ctrl+Alt) on Windows/Linux, and Option on macOS while keeping Ctrl/Cmd shortcuts blocked
pub(super) fn allow_text_input(ctrl: bool, alt: bool, super_key: bool, is_macos: bool) -> bool {
    if is_macos {
        !super_key && !ctrl
    } else {
        (!ctrl && !super_key && !alt) || (ctrl && alt && !super_key)
    }
}

// maps physical key positions to ASCII letters so shortcuts stay usable on non-Latin keyboard layouts
pub(super) fn physical_ascii_letter(key: &PhysicalKey) -> Option<&'static str> {
    let PhysicalKey::Code(code) = key else { return None };
    Some(match code {
        KeyCode::KeyA => "a",
        KeyCode::KeyB => "b",
        KeyCode::KeyC => "c",
        KeyCode::KeyD => "d",
        KeyCode::KeyE => "e",
        KeyCode::KeyF => "f",
        KeyCode::KeyG => "g",
        KeyCode::KeyH => "h",
        KeyCode::KeyI => "i",
        KeyCode::KeyJ => "j",
        KeyCode::KeyK => "k",
        KeyCode::KeyL => "l",
        KeyCode::KeyM => "m",
        KeyCode::KeyN => "n",
        KeyCode::KeyO => "o",
        KeyCode::KeyP => "p",
        KeyCode::KeyQ => "q",
        KeyCode::KeyR => "r",
        KeyCode::KeyS => "s",
        KeyCode::KeyT => "t",
        KeyCode::KeyU => "u",
        KeyCode::KeyV => "v",
        KeyCode::KeyW => "w",
        KeyCode::KeyX => "x",
        KeyCode::KeyY => "y",
        KeyCode::KeyZ => "z",
        KeyCode::Comma => ",",
        KeyCode::Slash => "/",
        _ => return None,
    })
}

pub(super) fn logical_or_physical_shortcut(logical_key: &Key, physical_key: &PhysicalKey) -> Option<String> {
    match logical_key {
        Key::Character(c) if c.is_ascii() => Some(c.to_lowercase()),
        Key::Character(_) => physical_ascii_letter(physical_key).map(str::to_string),
        _ => None,
    }
}

// returns +1 to zoom in, -1 to zoom out, or 0 to reset ui zoom
pub(super) fn zoom_shortcut(logical_key: &Key, physical_key: &PhysicalKey) -> Option<i8> {
    match logical_key {
        Key::Character(c) if matches!(c.as_str(), "+" | "=") => return Some(1),
        Key::Character(c) if matches!(c.as_str(), "-" | "_") => return Some(-1),
        Key::Character(c) if c == "0" => return Some(0),
        _ => {}
    }
    match physical_key {
        PhysicalKey::Code(KeyCode::Equal | KeyCode::NumpadAdd) => Some(1),
        PhysicalKey::Code(KeyCode::Minus | KeyCode::NumpadSubtract) => Some(-1),
        PhysicalKey::Code(KeyCode::Digit0 | KeyCode::Numpad0) => Some(0),
        _ => None,
    }
}

// the keyboard's play, pause, stop and skip keys, as the shell's shortcut names
pub(super) fn media_shortcut(key: &Key) -> Option<&'static str> {
    // windows hands the media keys to the system media controls, so handling them here too would fire twice
    if cfg!(target_os = "windows") {
        return None;
    }
    match key {
        Key::Named(NamedKey::MediaPlayPause) => Some("media_play_pause"),
        Key::Named(NamedKey::MediaPlay) => Some("media_play"),
        Key::Named(NamedKey::MediaPause) => Some("media_pause"),
        Key::Named(NamedKey::MediaStop) => Some("media_stop"),
        Key::Named(NamedKey::MediaTrackNext) => Some("media_next"),
        Key::Named(NamedKey::MediaTrackPrevious) => Some("media_prev"),
        _ => None,
    }
}
