// the moving pictures: animated covers in the player, on an open page and behind an artist, and the playing song's video

use super::player::VideoAmbient;
use super::*;
use crate::canvas::CanvasPlayer;
use crate::gfx::ImageId;
use crate::video::YoutubeVideoPlayer;

// a looping clip and its newest frame on the gpu
#[derive(Default)]
pub(super) struct Clip {
    player: Option<CanvasPlayer>,
    pub(super) image: Option<ImageId>,
    // a small blurred copy of that frame, mirrored to the right of the cover behind the player
    pub(super) behind: Option<ImageId>,
}

impl Clip {
    pub(super) fn is_for(&self, key: &str) -> bool {
        self.player.as_ref().is_some_and(|c| c.song_id() == key)
    }

    fn stop(&mut self, renderer: &mut Renderer) {
        if let Some(old) = self.player.take() {
            old.dispose(renderer);
        }
        self.image = None;
        self.behind = None;
    }

    // plays while it can be seen, and otherwise rests on its last frame
    fn show(&mut self, visible: bool, behind: bool, gpu: &Gpu, renderer: &mut Renderer) {
        let Some(player) = self.player.as_mut() else { return };
        player.set_visible(visible);
        player.set_background(visible && behind);
        if visible {
            self.image = player.upload(gpu, renderer);
            self.behind = if behind { player.upload_bg(gpu, renderer) } else { None };
        }
    }

    fn release(&mut self, renderer: &mut Renderer) {
        if let Some(player) = self.player.as_mut() {
            player.release_gpu(renderer);
        }
        self.image = None;
        self.behind = None;
    }
}

// the music video synced to the playhead
#[derive(Default)]
pub(super) struct Video {
    player: Option<YoutubeVideoPlayer>,
    pub(super) image: Option<ImageId>,
    // the song it was last asked for and in which quality, so nothing is asked twice
    asked: Option<(String, bool)>,
    // its edge colors, eased, for the player's backdrop
    pub(super) ambient: VideoAmbient,
}

impl Video {
    fn is_for(&self, song_id: &str) -> bool {
        self.player.as_ref().is_some_and(|v| v.song_id() == song_id)
    }

    fn stop(&mut self, renderer: &mut Renderer) {
        if let Some(old) = self.player.take() {
            old.dispose(renderer);
            self.image = None;
            self.ambient.reset();
        }
    }
}

#[derive(Default)]
pub(super) struct MovingArt {
    pub(super) cover: Clip,
    pub(super) collection: Clip,
    pub(super) artist: Clip,
    pub(super) video: Video,
    // textures let go while the renderer wasn't at hand, freed with the next drawn frame
    retired: Vec<ImageId>,
}

impl MovingArt {
    // what moves in place of the playing song's cover, its video before its animated cover
    pub(super) fn playing(&self) -> Option<ImageId> {
        self.video.image.or(self.cover.image)
    }

    // the old song's decoders stop right away, so skipping in the background never leaves any running
    pub(super) fn drop_song(&mut self) {
        if let Some(mut old) = self.cover.player.take() {
            self.retired.extend(old.stop_and_take_textures());
        }
        self.cover = Clip::default();
        self.drop_video();
    }

    pub(super) fn drop_video(&mut self) {
        if let Some(mut old) = self.video.player.take() {
            self.retired.extend(old.stop_and_take_textures());
        }
        self.video = Video::default();
    }

    pub(super) fn rest(&self) {
        for clip in [&self.cover, &self.collection, &self.artist] {
            if let Some(player) = &clip.player {
                player.set_visible(false);
            }
        }
        if let Some(video) = &self.video.player {
            video.set_visible(false);
        }
    }

    // frees every frame, the clips stay ready to go on
    pub(super) fn release(&mut self, renderer: &mut Renderer) {
        self.free_retired(renderer);
        for clip in [&mut self.cover, &mut self.collection, &mut self.artist] {
            clip.release(renderer);
        }
        if let Some(video) = self.video.player.as_mut() {
            video.release_gpu(renderer);
        }
        self.video.image = None;
    }

    pub(super) fn has_retired(&self) -> bool {
        !self.retired.is_empty()
    }

    pub(super) fn free_retired(&mut self, renderer: &mut Renderer) -> bool {
        let any = self.has_retired();
        for id in self.retired.drain(..) {
            renderer.remove_image(id);
        }
        any
    }
}

impl Shell {
    // starts a clip or video that just arrived, if what it's for is still there, and gives back any other reply
    pub(super) fn take_moving_art(&mut self, reply: Reply, renderer: &mut Renderer) -> Option<Reply> {
        let covers = settings_prefs::animated_covers_enabled(&self.settings);
        let hq = settings_prefs::canvas_high_quality(&self.settings);
        match reply {
            Reply::Canvas { song_id, clip } => {
                if covers && self.current.as_ref().is_some_and(|s| s.id == song_id) {
                    self.moving.cover.stop(renderer);
                    self.moving.cover.player = clip.map(|path| CanvasPlayer::start(song_id, path, hq, self.wake.clone()));
                }
            }
            Reply::CollectionCanvas { key, clip } => {
                if covers && self.pages.collection.get().is_some_and(|p| format!("{:?}", p.opened.id) == key) {
                    self.moving.collection.stop(renderer);
                    self.moving.collection.player = clip.map(|path| CanvasPlayer::start(key, path, hq, self.wake.clone()));
                }
            }
            Reply::ArtistClip { id, clip } => {
                if covers && self.pages.artist.get().is_some_and(|a| a.id == id) {
                    self.moving.artist.stop(renderer);
                    let (bw, bh) = if hq { crate::canvas::BANNER_HQ } else { crate::canvas::BANNER_LQ };
                    self.moving.artist.player = clip.map(|path| CanvasPlayer::start_sized(id, path, bw, bh, self.wake.clone()));
                }
            }
            Reply::VideoStream { song_id, stream } => {
                if self.current.as_ref().is_some_and(|s| s.id == song_id) && settings_prefs::yt_video_enabled(&self.settings) {
                    self.moving.video.stop(renderer);
                    let (at, paused) = (self.position(), !self.playing());
                    self.moving.video.player = stream.map(|info| YoutubeVideoPlayer::start(song_id, info, hq, at, paused, self.wake.clone()));
                }
            }
            other => return Some(other),
        }
        None
    }

    // stops what no longer belongs to anything on screen, and brings the newest frames of the rest to the gpu
    pub(super) fn pump_moving_art(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.want_video_for_open_player();
        let player_up = self.player_showing();
        let awake = self.window.is_awake();
        let covers = !self.window.main_hidden && settings_prefs::animated_covers_enabled(&self.settings);
        let videos = !self.window.main_hidden && settings_prefs::yt_video_enabled(&self.settings);
        let (at, paused) = (self.position(), !self.playing());
        let song_id = self.current.as_ref().map(|s| s.id.as_str());

        let video = &mut self.moving.video;
        if !(videos && song_id.is_some_and(|id| video.is_for(id))) {
            video.stop(renderer);
        } else if let Some(player) = video.player.as_mut() {
            let showing = player_up && awake;
            player.sync_clock(at, paused);
            player.set_visible(showing);
            if showing {
                video.image = player.upload(gpu, renderer);
                if let Some(edges) = player.take_edges() {
                    video.ambient.follow(edges, self.clock_at);
                }
            }
        }

        // the animated cover rests while the video draws over it
        let showing = player_up && awake && self.moving.video.image.is_none();
        let cover = &mut self.moving.cover;
        if covers && song_id.is_some_and(|id| cover.is_for(id)) {
            cover.show(showing, settings_prefs::canvas_background_enabled(&self.settings), gpu, renderer);
        } else {
            cover.stop(renderer);
        }

        let collection = &mut self.moving.collection;
        let open = covers && !self.full_open && collection.player.is_some();
        if open && self.pages.collection.get().is_some_and(|r| collection.is_for(&format!("{:?}", r.opened.id))) {
            collection.show(awake, false, gpu, renderer);
        } else {
            collection.stop(renderer);
        }

        // the artist's banner moves only while their page and hero are on screen
        let artist = &mut self.moving.artist;
        if covers && self.pages.artist.get().is_some_and(|a| artist.is_for(&a.id)) {
            let visible = awake && !self.full_open && !self.pages.collection.is_open() && self.pages.banner_visible;
            artist.show(visible, false, gpu, renderer);
        } else {
            artist.stop(renderer);
        }
    }

    // an open player whose song is ready and hasn't been asked about yet gets its video
    pub(super) fn want_video_for_open_player(&mut self) {
        let Some(song) = self.current.as_ref() else { return };
        let asked = self.moving.video.asked.as_ref().is_some_and(|(id, _)| *id == song.id);
        let kept_off = self.notes.edit(&song.id).is_some_and(|e| e.no_video);
        if self.player_showing() && !asked && !kept_off && self.play.want_now.is_none() && self.stream_meta.is_some() {
            self.maybe_request_yt_video(false);
        }
    }

    // deduplicates video stream requests per (song_id, high_quality) so alt-tab/settings never spam /player
    pub(crate) fn maybe_request_yt_video(&mut self, force: bool) {
        if !settings_prefs::yt_video_enabled(&self.settings) {
            return;
        }
        if !self.window.is_awake() {
            self.window.media_pending = true;
            return;
        }
        // nobody sees a video while the player is closed, so it's asked for once the player opens
        if !force && !self.player_showing() {
            return;
        }
        let Some(song) = self.current.clone() else { return };
        let edit = self.notes.edit(&song.id);
        // the song keeps its own id, the answer is matched to the playing song by it
        let picked = edit.and_then(|e| e.video_id.clone());
        if edit.is_some_and(|e| e.no_video) {
            self.moving.drop_video();
            return;
        }
        let hq = settings_prefs::canvas_high_quality(&self.settings);
        if !force {
            if self.moving.video.is_for(&song.id) {
                return;
            }
            if self.moving.video.asked.as_ref() == Some(&(song.id.clone(), hq)) {
                return;
            }
        }
        self.moving.video.asked = Some((song.id.clone(), hq));
        self.backend.video_stream(song, picked, hq);
    }
}
