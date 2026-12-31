// the pages lying over the tab: an artist's page, and an album or playlist that can open on top of it
// each grows out of the card that was clicked and shrinks back into it

use crate::gfx::{Rect, Scene};
use crate::pages::artist::ArtistView;
use crate::pages::collection::CollectionPage;

pub(crate) struct Layer<P> {
    page: Option<P>,
    // the page that was just left, still drawn while it shrinks back
    closing: Option<P>,
    from: Option<Rect>,
}

impl<P> Default for Layer<P> {
    fn default() -> Self {
        Self { page: None, closing: None, from: None }
    }
}

impl<P> Layer<P> {
    pub(super) fn open(&mut self, page: P, from: Option<Rect>) {
        *self = Self { page: Some(page), closing: None, from };
    }

    pub(super) fn close(&mut self) {
        if let Some(page) = self.page.take() {
            self.closing = Some(page);
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.page.is_some()
    }

    pub(super) fn is_closing(&self) -> bool {
        self.page.is_none() && self.closing.is_some()
    }

    // open, or still on its way out
    pub(super) fn is_drawn(&self) -> bool {
        self.page.is_some() || self.closing.is_some()
    }

    pub(super) fn get(&self) -> Option<&P> {
        self.page.as_ref()
    }

    pub(super) fn get_mut(&mut self) -> Option<&mut P> {
        self.page.as_mut()
    }

    // it has shrunk all the way back
    pub(super) fn drop_closed(&mut self) {
        self.closing = None;
    }

    // lends the page out for drawing, and says whether it's the one on its way out
    pub(super) fn take(&mut self) -> Option<(P, bool)> {
        match self.page.take() {
            Some(page) => Some((page, false)),
            None => self.closing.take().map(|page| (page, true)),
        }
    }

    pub(super) fn put_back(&mut self, page: P, closing: bool) {
        *(if closing { &mut self.closing } else { &mut self.page }) = Some(page);
    }

    // the card it grows from, or a spot in the middle when it wasn't opened from one
    pub(super) fn card(&self, main: Rect) -> Rect {
        self.from.unwrap_or(Rect::new(main.x + main.w * 0.5 - 90.0, main.y + main.h * 0.5 - 90.0, 180.0, 180.0))
    }
}

pub(crate) struct OpenPages {
    pub(super) collection: Layer<CollectionPage>,
    pub(super) artist: Layer<ArtistView>,
    // pins how far a page has opened, for snapshots
    pub(crate) pinned: Option<f32>,
    // whether the artist's banner is in view, so its video rests once it's scrolled away
    pub(super) banner_visible: bool,
}

impl Default for OpenPages {
    fn default() -> Self {
        Self { collection: Layer::default(), artist: Layer::default(), pinned: None, banner_visible: true }
    }
}

impl OpenPages {
    pub(super) fn any_open(&self) -> bool {
        self.collection.is_open() || self.artist.is_open()
    }

    // an artist's page only moves while no collection covers it
    pub(super) fn is_closing(&self) -> bool {
        self.pinned.is_none() && (self.collection.is_closing() || (self.artist.is_closing() && !self.collection.is_open()))
    }

    pub(super) fn is_loading(&self) -> bool {
        self.collection.get().is_some_and(|p| p.loaded.is_none()) || self.artist.get().is_some_and(|a| a.loaded.is_none())
    }
}

// clips and scales what's drawn next to where a page is between its card and the whole of main, corner being how round the card is
pub(super) fn begin_morph(scene: &mut Scene, main: Rect, card: Rect, corner: f32, open: f32) {
    let lerp = |a: f32, b: f32| a + (b - a) * open;
    let rect = Rect::new(lerp(card.x, main.x), lerp(card.y, main.y), lerp(card.w, main.w), lerp(card.h, main.h));
    let radius = corner * (1.0 - open) + 28.0 * (std::f32::consts::PI * open).sin();
    let (scale, offset) = super::morph_transform(main, rect);
    scene.push_clip(rect, radius);
    scene.push_transform(scale, (0.0, 0.0), offset);
    scene.push_opacity((open * 2.8).min(1.0));
}

pub(super) fn end_morph(scene: &mut Scene) {
    scene.pop_opacity();
    scene.pop_transform();
    scene.pop_clip();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_left_is_drawn_until_it_has_shrunk_back() {
        let mut layer = Layer::default();
        layer.open("album", None);
        assert!(layer.is_open() && !layer.is_closing());

        layer.close();
        assert!(!layer.is_open() && layer.is_closing() && layer.is_drawn());
        let (page, closing) = layer.take().expect("still shrinking");
        assert!(closing);
        layer.put_back(page, closing);
        assert!(!layer.is_open() && layer.is_closing());

        // closing again with nothing open keeps the one on its way out
        layer.close();
        assert!(layer.is_closing());
        layer.drop_closed();
        assert!(!layer.is_drawn());
    }

    #[test]
    fn opening_another_page_drops_the_one_shrinking() {
        let mut layer = Layer::default();
        layer.open("first", Some(Rect::new(1.0, 2.0, 3.0, 4.0)));
        layer.close();
        layer.open("second", None);
        assert_eq!(layer.get(), Some(&"second"));
        layer.close();
        assert_eq!(layer.take(), Some(("second", true)));
        assert!(!layer.is_drawn());
    }

    #[test]
    fn an_artist_closing_under_an_album_asks_for_no_frames() {
        let mut pages = OpenPages::default();
        pages.artist.open(ArtistView::new("a".into(), "A".into()), None);
        pages.artist.close();
        assert!(pages.is_closing());
        pages.pinned = Some(1.0);
        assert!(!pages.is_closing());
    }
}
