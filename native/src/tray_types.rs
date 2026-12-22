// the windows menu has a single toggle item, so showwindow and hidewindow are only built on linux
#[cfg_attr(windows, allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow(Option<String>),
    HideWindow,
    ToggleWindow(Option<String>),
    PlayPause,
    Next,
    Previous,
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraySnapshot {
    pub window_visible: bool,
    pub playing: bool,
    pub has_track: bool,
    pub track_label: String,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_control: bool,
    // the tray icon hides itself while the gnome top bar buttons already show mochy in the panel
    pub hide_icon: bool,
    // forces tray menus to rebuild when the app language changes
    pub lang: u8,
}
