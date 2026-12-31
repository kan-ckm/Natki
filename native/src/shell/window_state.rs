// what the shell knows about its window, and what it asks the event loop to do with it

use super::WindowRequest;

#[derive(Default)]
pub(crate) struct WindowState {
    // what the custom window buttons, the tray or the keyboard asked for, taken by the event loop after the frame
    pub(crate) request: Option<WindowRequest>,
    pub(crate) maximized: bool,
    pub(crate) fullscreen: bool,
    pub(crate) wayland: bool,
    pub(crate) transparent: bool,
    // covered or minimised, so nothing on screen needs moving pictures
    pub(super) hidden: bool,
    // the main window itself is hidden or minimised, even if the floating miniplayer is still open
    pub(super) main_hidden: bool,
    // background restriction is on, so decorative animations and decoders rest until the window is back
    pub(super) restricted: bool,
    // a track changed while hidden or restricted, so its lyrics and animated covers load when the window comes back
    pub(super) media_pending: bool,
}

impl WindowState {
    // someone is looking, so pictures may move and media is worth loading
    pub(super) fn is_awake(&self) -> bool {
        !self.hidden && !self.restricted
    }

    // edge to edge, so there are no corners to round or edges to drag
    pub(crate) fn fills_screen(&self) -> bool {
        self.maximized || self.fullscreen
    }
}
