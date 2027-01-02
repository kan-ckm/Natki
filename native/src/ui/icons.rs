// the app's svg icons from assets/icons, drawn into the glyph atlas so they tint and batch like text

use crate::gfx::{Color, Rect, Scene, TextSystem};
use resvg::{tiny_skia, usvg};
use std::cell::RefCell;
use std::collections::HashMap;

macro_rules! icon_files {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../assets/icons/", $name, ".svg")))),*]
    };
}

const SOURCES: &[(&str, &str)] = icon_files!(
    "album", "arrowLeft", "arrowRight", "artist", "calendar", "chevron", "clock", "close", "computer", "download", "edit", "expand", "flask", "folder", "folderFilled", "heart", "heartFilled",
    "home", "homeFilled", "library", "libraryFilled", "lyrics", "miniPlayer", "more", "music", "mute", "next", "pause", "phone", "pin",
    "play", "playlistAdd", "playlistPlay", "plus", "pointer", "prev", "profile", "queue", "queueMusic", "radio", "repeat",
    "repeatOne", "search", "searchFilled", "settings", "share", "shuffle", "sidebar", "sidebarExpand", "skipTriangle",
    "skipTriangleBack", "sparkles", "swap", "volume", "winMin", "winMax", "winRestore", "winClose", "lock", "link", "update", "chart",
    "grid", "list", "check", "info", "graphicEq", "headphones", "moon", "trash", "undo", "minusCircle", "speed", "spotify", "appleMusic", "youtubeMusic",
);

pub struct Icons {
    // parsed on first use so startup doesn't parse dozens of svgs before the first frame
    trees: RefCell<HashMap<&'static str, Option<usvg::Tree>>>,
}

impl Default for Icons {
    fn default() -> Self {
        Self::new()
    }
}

impl Icons {
    pub fn new() -> Self {
        Self { trees: RefCell::new(HashMap::with_capacity(SOURCES.len())) }
    }

    // drops parsed svg trees while hidden so they only sit in memory when drawn again
    pub fn trim_background(&self) {
        let mut trees = self.trees.borrow_mut();
        trees.clear();
        trees.shrink_to_fit();
    }

    // draws the icon fitted inside rect (scene units), keeping its shape, in color
    pub fn draw(&self, scene: &mut Scene, text: &mut TextSystem, name: &str, rect: Rect, color: Color) {
        let s = scene.scale();
        let (w, h) = ((rect.w * s).round().max(1.0) as u32, (rect.h * s).round().max(1.0) as u32);
        let key = icon_key(name, w, h);
        let slot = text.custom_mask(key, w, h, || {
            let mut trees = self.trees.borrow_mut();
            let tree = if let Some(entry) = trees.get(name) {
                entry.as_ref()
            } else {
                let Some(&(key_name, svg)) = SOURCES.iter().find(|(n, _)| *n == name) else { return vec![0; (w * h) as usize] };
                let parsed = usvg::Tree::from_str(svg, &usvg::Options::default()).ok();
                trees.insert(key_name, parsed);
                trees.get(key_name).and_then(Option::as_ref)
            };
            match tree {
                Some(t) => rasterize(t, w, h),
                None => vec![0; (w * h) as usize],
            }
        });
        if let Some(slot) = slot {
            scene.mask(text, slot, (rect.x * s).round(), (rect.y * s).round(), color);
        }
    }
}

fn icon_key(name: &str, w: u32, h: u32) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in name.as_bytes() {
        hash = (hash ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    hash = (hash ^ w as u64).wrapping_mul(0x100_0000_01b3);
    (hash ^ h as u64).wrapping_mul(0x100_0000_01b3)
}

// one icon on its own, for the places the system draws
#[cfg(any(windows, test))]
pub fn icon_mask(name: &str, side: u32) -> Option<Vec<u8>> {
    let (_, svg) = SOURCES.iter().find(|(n, _)| *n == name)?;
    Some(rasterize(&usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?, side, side))
}

// the icon's coverage, centred in a w by h box, as one byte a pixel
fn rasterize(tree: &usvg::Tree, w: u32, h: u32) -> Vec<u8> {
    let Some(mut pixmap) = tiny_skia::Pixmap::new(w, h) else { return vec![0; (w * h) as usize] };
    let size = tree.size();
    let fit = (w as f32 / size.width()).min(h as f32 / size.height());
    let (dx, dy) = ((w as f32 - size.width() * fit) * 0.5, (h as f32 - size.height() * fit) * 0.5);
    resvg::render(tree, tiny_skia::Transform::from_row(fit, 0.0, 0.0, fit, dx, dy), &mut pixmap.as_mut());
    pixmap.data().chunks(4).map(|p| p[3]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_parses_and_draws_something() {
        let options = usvg::Options::default();
        for (name, svg) in SOURCES {
            let tree = usvg::Tree::from_str(svg, &options).unwrap_or_else(|e| panic!("{name} failed to parse: {e}"));
            assert!(icon_mask(name, 16).is_some_and(|mask| mask.len() == 256));
            let mask = rasterize(&tree, 24, 24);
            assert!(mask.iter().any(|a| *a > 0), "{name} came out blank");
        }
    }

    #[test]
    fn repeat_one_differs_from_repeat_icon() {
        let options = usvg::Options::default();
        let render = |target: &str| {
            let svg = SOURCES.iter().find(|(n, _)| *n == target).expect("icon exists").1;
            let tree = usvg::Tree::from_str(svg, &options).expect("icon parses");
            rasterize(&tree, 24, 24)
        };
        assert_ne!(render("repeat"), render("repeatOne"), "repeatOne must render a distinct vector digit '1' without font support");
    }
}
