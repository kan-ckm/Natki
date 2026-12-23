
use std::cell::RefCell;
use std::sync::mpsc;
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{ns_string, NSAppleEventDescriptor, NSAppleEventManager, NSDistributedNotificationCenter, NSString};

use super::{estimated_position_secs, MprisCommand, MprisPlayback, MprisSnapshot};
use crate::backend::Wake;

const fn code(text: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*text)
}

const CORE: u32 = code(b"core");
const GET: u32 = code(b"getd");
const SET: u32 = code(b"setd");
const SUITE: u32 = code(b"Mchy");
const PLAYPAUSE: u32 = code(b"PlPs");
const PLAY: u32 = code(b"Play");
const PAUSE: u32 = code(b"Paus");
const NEXT: u32 = code(b"Next");
const PREVIOUS: u32 = code(b"Prev");
const EVENTS: [(u32, u32); 7] = [(CORE, GET), (CORE, SET), (SUITE, PLAYPAUSE), (SUITE, PLAY), (SUITE, PAUSE), (SUITE, NEXT), (SUITE, PREVIOUS)];

const CURRENT_TRACK: u32 = code(b"pTrk");
const PLAYER_STATE: u32 = code(b"pPlS");
const PLAYER_POSITION: u32 = code(b"pPos");
const ID: u32 = code(b"ID  ");
const NAME: u32 = code(b"pnam");
const ARTIST: u32 = code(b"pArt");
const ALBUM: u32 = code(b"pAlb");
const DURATION: u32 = code(b"pDur");
const ARTWORK_URL: u32 = code(b"aUrl");

const STOPPED: u32 = code(b"kPSS");
const PLAYING: u32 = code(b"kPSP");
const PAUSED: u32 = code(b"kPSp");

const KEY_DIRECT: u32 = code(b"----");
const KEY_DATA: u32 = code(b"data");
const KEY_ERROR: u32 = code(b"errn");
const KEY_FORM: u32 = code(b"form");
const KEY_SELECTOR: u32 = code(b"seld");
const KEY_CONTAINER: u32 = code(b"from");
const FORM_PROPERTY: u32 = code(b"prop");
const TYPE_NULL: u32 = code(b"null");
const TYPE_SPECIFIER: u32 = code(b"obj ");
const TYPE_DOUBLE: u32 = code(b"doub");

const ERR_COERCION: i32 = -1700;
const ERR_NOT_HANDLED: i32 = -1708;
const ERR_NO_SUCH_OBJECT: i32 = -1728;
const ERR_WRITE_DENIED: i32 = -10006;

pub struct MprisService {
    handler: Option<Retained<Handler>>,
    cmd_rx: mpsc::Receiver<MprisCommand>,
}

impl MprisService {
    pub fn start(wake: Wake) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let handler = MainThreadMarker::new().map(|mtm| Handler::install(mtm, cmd_tx, wake));
        Self { handler, cmd_rx }
    }

    pub fn poll_commands(&mut self) -> impl Iterator<Item = MprisCommand> + '_ {
        std::iter::from_fn(move || self.cmd_rx.try_recv().ok())
    }

    pub fn publish(&self, snapshot: MprisSnapshot) {
        let Some(handler) = &self.handler else { return };
        let prev = handler.ivars().snapshot.replace(snapshot);
        let next = handler.ivars().snapshot.borrow();
        if prev.playback != next.playback || prev.track != next.track || prev.seek_seq != next.seek_seq {
            let center = NSDistributedNotificationCenter::defaultCenter();
            let name = ns_string!("com.natki.desktop.PlaybackStateChanged");
            unsafe { center.postNotificationName_object_userInfo_deliverImmediately(name, None, None, true) };
        }
    }
}

impl Drop for MprisService {
    fn drop(&mut self) {
        if self.handler.is_some() {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            for (class, id) in EVENTS {
                manager.removeEventHandlerForEventClass_andEventID(class, id);
            }
        }
    }
}

struct Ivars {
    snapshot: RefCell<MprisSnapshot>,
    cmd_tx: mpsc::Sender<MprisCommand>,
    wake: Wake,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Handler;

    impl Handler {
        #[unsafe(method(handleEvent:withReply:))]
        fn handle_event(&self, event: &NSAppleEventDescriptor, reply: &NSAppleEventDescriptor) {
            let answer = answer(event, &self.ivars().snapshot.borrow(), Instant::now());
            let (key, value) = match answer {
                Answer::Value(value) => (KEY_DIRECT, value),
                Answer::Run(cmd) => {
                    if self.ivars().cmd_tx.send(cmd).is_ok() {
                        (self.ivars().wake)();
                    }
                    return;
                }
                Answer::Ignore => return,
                Answer::Fail(err) => (KEY_ERROR, NSAppleEventDescriptor::descriptorWithInt32(err)),
            };
            if reply.descriptorType() != TYPE_NULL {
                reply.setParamDescriptor_forKeyword(&value, key);
            }
        }
    }
);

impl Handler {
    fn install(mtm: MainThreadMarker, cmd_tx: mpsc::Sender<MprisCommand>, wake: Wake) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars { snapshot: RefCell::new(MprisSnapshot::default()), cmd_tx, wake });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let manager = NSAppleEventManager::sharedAppleEventManager();
        for (class, id) in EVENTS {
            unsafe { manager.setEventHandler_andSelector_forEventClass_andEventID(&this, sel!(handleEvent:withReply:), class, id) };
        }
        this
    }
}

#[derive(Debug)]
enum Answer {
    Value(Retained<NSAppleEventDescriptor>),
    Run(MprisCommand),
    Ignore,
    Fail(i32),
}

fn answer(event: &NSAppleEventDescriptor, snap: &MprisSnapshot, now: Instant) -> Answer {
    match (event.eventClass(), event.eventID()) {
        (CORE, GET) => get(event, snap, now),
        (CORE, SET) => set(event, snap),
        (SUITE, id) => command(id, snap),
        _ => Answer::Fail(ERR_NOT_HANDLED),
    }
}

fn command(id: u32, snap: &MprisSnapshot) -> Answer {
    let (cmd, allowed) = match id {
        PLAYPAUSE => (MprisCommand::PlayPause, snap.can_play || snap.can_pause),
        PLAY => (MprisCommand::Play, snap.can_play),
        PAUSE => (MprisCommand::Pause, snap.can_pause),
        NEXT => (MprisCommand::Next, snap.can_next),
        PREVIOUS => (MprisCommand::Previous, snap.can_prev),
        _ => return Answer::Fail(ERR_NOT_HANDLED),
    };
    if snap.can_control && allowed {
        Answer::Run(cmd)
    } else {
        Answer::Ignore
    }
}

fn get(event: &NSAppleEventDescriptor, snap: &MprisSnapshot, now: Instant) -> Answer {
    let Some(spec) = event.paramDescriptorForKeyword(KEY_DIRECT) else { return Answer::Fail(ERR_NO_SUCH_OBJECT) };
    let value = match property(&spec) {
        Some((PLAYER_STATE, Of::App)) => Some(NSAppleEventDescriptor::descriptorWithEnumCode(match snap.playback {
            MprisPlayback::Stopped => STOPPED,
            MprisPlayback::Playing => PLAYING,
            MprisPlayback::Paused => PAUSED,
        })),
        Some((PLAYER_POSITION, Of::App)) => Some(NSAppleEventDescriptor::descriptorWithDouble(estimated_position_secs(snap, now))),
        Some((CURRENT_TRACK, Of::App)) => snap.track.as_ref().map(|_| spec.clone()),
        Some((prop, Of::Track)) => snap.track.as_ref().and_then(|track| {
            let text = |s: &str| Some(NSAppleEventDescriptor::descriptorWithString(&NSString::from_str(s)));
            match prop {
                ID => text(&track.id),
                NAME => text(&track.title),
                ARTIST => text(&track.artists.join(", ")),
                ALBUM => text(&track.album),
                ARTWORK_URL => text(&track.art_url),
                DURATION => track.duration_secs.map(NSAppleEventDescriptor::descriptorWithDouble),
                _ => None,
            }
        }),
        _ => None,
    };
    value.map_or(Answer::Fail(ERR_NO_SUCH_OBJECT), Answer::Value)
}

fn set(event: &NSAppleEventDescriptor, snap: &MprisSnapshot) -> Answer {
    let Some(spec) = event.paramDescriptorForKeyword(KEY_DIRECT) else { return Answer::Fail(ERR_NO_SUCH_OBJECT) };
    if property(&spec) != Some((PLAYER_POSITION, Of::App)) {
        return Answer::Fail(ERR_WRITE_DENIED);
    }
    let secs = event
        .paramDescriptorForKeyword(KEY_DATA)
        .and_then(|data| data.coerceToDescriptorType(TYPE_DOUBLE))
        .map(|data| data.doubleValue())
        .filter(|secs| secs.is_finite());
    let Some(secs) = secs else { return Answer::Fail(ERR_COERCION) };
    if snap.can_control && snap.can_seek {
        Answer::Run(MprisCommand::SeekTo(secs.max(0.0)))
    } else {
        Answer::Ignore
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    App,
    Track,
}

fn property(spec: &NSAppleEventDescriptor) -> Option<(u32, Of)> {
    let (prop, container) = property_of(spec)?;
    if is_application(container.as_deref()) {
        return Some((prop, Of::App));
    }
    let (outer, root) = property_of(&*container?)?;
    (outer == CURRENT_TRACK && is_application(root.as_deref())).then_some((prop, Of::Track))
}

fn property_of(spec: &NSAppleEventDescriptor) -> Option<(u32, Option<Retained<NSAppleEventDescriptor>>)> {
    if spec.descriptorType() != TYPE_SPECIFIER || spec.descriptorForKeyword(KEY_FORM)?.enumCodeValue() != FORM_PROPERTY {
        return None;
    }
    Some((spec.descriptorForKeyword(KEY_SELECTOR)?.typeCodeValue(), spec.descriptorForKeyword(KEY_CONTAINER)))
}

fn is_application(container: Option<&NSAppleEventDescriptor>) -> bool {
    container.is_none_or(|c| c.descriptorType() == TYPE_NULL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mpris::MprisTrack;

    fn specifier(prop: u32, container: &NSAppleEventDescriptor) -> Retained<NSAppleEventDescriptor> {
        let record = NSAppleEventDescriptor::recordDescriptor();
        record.setDescriptor_forKeyword(&NSAppleEventDescriptor::descriptorWithTypeCode(code(b"prop")), code(b"want"));
        record.setDescriptor_forKeyword(&NSAppleEventDescriptor::descriptorWithEnumCode(FORM_PROPERTY), KEY_FORM);
        record.setDescriptor_forKeyword(&NSAppleEventDescriptor::descriptorWithTypeCode(prop), KEY_SELECTOR);
        record.setDescriptor_forKeyword(container, KEY_CONTAINER);
        record.coerceToDescriptorType(TYPE_SPECIFIER).expect("a record coerces to an object specifier")
    }

    fn of_app(prop: u32) -> Retained<NSAppleEventDescriptor> {
        specifier(prop, &NSAppleEventDescriptor::nullDescriptor())
    }

    fn of_track(prop: u32) -> Retained<NSAppleEventDescriptor> {
        specifier(prop, &of_app(CURRENT_TRACK))
    }

    fn event(class: u32, id: u32, direct: Option<&NSAppleEventDescriptor>, data: Option<&NSAppleEventDescriptor>) -> Retained<NSAppleEventDescriptor> {
        let event = NSAppleEventDescriptor::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(class, id, None, -1, 0);
        if let Some(direct) = direct {
            event.setParamDescriptor_forKeyword(direct, KEY_DIRECT);
        }
        if let Some(data) = data {
            event.setParamDescriptor_forKeyword(data, KEY_DATA);
        }
        event
    }

    fn get_of(spec: &NSAppleEventDescriptor, snap: &MprisSnapshot, now: Instant) -> Answer {
        answer(&event(CORE, GET, Some(spec), None), snap, now)
    }

    fn playing() -> MprisSnapshot {
        MprisSnapshot {
            playback: MprisPlayback::Playing,
            clock_running: true,
            position_secs: 10.0,
            track: Some(MprisTrack {
                id: "dQw4w9WgXcQ".into(),
                title: "Song".into(),
                artists: vec!["A".into(), "B".into()],
                album: "Album".into(),
                art_url: "https://lh3.googleusercontent.com/art".into(),
                duration_secs: Some(212.5),
            }),
            can_next: true,
            can_prev: true,
            can_play: true,
            can_pause: true,
            can_seek: true,
            can_control: true,
            ..Default::default()
        }
    }

    fn text(answer: Answer) -> String {
        let Answer::Value(value) = answer else { panic!("expected a value, got {answer:?}") };
        value.stringValue().expect("a text value").to_string()
    }

    fn number(answer: Answer) -> f64 {
        let Answer::Value(value) = answer else { panic!("expected a value, got {answer:?}") };
        value.doubleValue()
    }

    #[test]
    fn reads_player_state_and_track_properties() {
        let snap = playing();
        let now = snap.measured_at;
        let Answer::Value(state) = get_of(&of_app(PLAYER_STATE), &snap, now) else { panic!("no player state") };
        assert_eq!(state.enumCodeValue(), PLAYING);
        assert_eq!(text(get_of(&of_track(ID), &snap, now)), "dQw4w9WgXcQ");
        assert_eq!(text(get_of(&of_track(NAME), &snap, now)), "Song");
        assert_eq!(text(get_of(&of_track(ARTIST), &snap, now)), "A, B");
        assert_eq!(text(get_of(&of_track(ALBUM), &snap, now)), "Album");
        assert_eq!(text(get_of(&of_track(ARTWORK_URL), &snap, now)), "https://lh3.googleusercontent.com/art");
        assert_eq!(number(get_of(&of_track(DURATION), &snap, now)), 212.5);
        assert!(matches!(get_of(&of_app(CURRENT_TRACK), &snap, now), Answer::Value(_)));
    }

    #[test]
    fn position_runs_on_from_the_last_snapshot() {
        let snap = playing();
        let later = snap.measured_at + std::time::Duration::from_millis(1500);
        assert_eq!(number(get_of(&of_app(PLAYER_POSITION), &snap, later)), 11.5);
    }

    #[test]
    fn nothing_playing_has_no_current_track() {
        let snap = MprisSnapshot::default();
        let now = snap.measured_at;
        let Answer::Value(state) = get_of(&of_app(PLAYER_STATE), &snap, now) else { panic!("no player state") };
        assert_eq!(state.enumCodeValue(), STOPPED);
        assert!(matches!(get_of(&of_app(CURRENT_TRACK), &snap, now), Answer::Fail(ERR_NO_SUCH_OBJECT)));
        assert!(matches!(get_of(&of_track(NAME), &snap, now), Answer::Fail(ERR_NO_SUCH_OBJECT)));
        assert!(matches!(get_of(&of_app(code(b"pVol")), &snap, now), Answer::Fail(ERR_NO_SUCH_OBJECT)));
    }

    #[test]
    fn commands_follow_what_the_player_allows() {
        let snap = playing();
        assert!(matches!(command(PLAYPAUSE, &snap), Answer::Run(MprisCommand::PlayPause)));
        assert!(matches!(command(NEXT, &snap), Answer::Run(MprisCommand::Next)));
        assert!(matches!(command(PREVIOUS, &snap), Answer::Run(MprisCommand::Previous)));
        assert!(matches!(command(NEXT, &MprisSnapshot { can_next: false, ..playing() }), Answer::Ignore));
        assert!(matches!(command(PLAY, &MprisSnapshot { can_control: false, ..playing() }), Answer::Ignore));
        assert!(matches!(command(code(b"Stop"), &snap), Answer::Fail(ERR_NOT_HANDLED)));
    }

    #[test]
    fn only_player_position_can_be_set() {
        let snap = playing();
        let to = |secs: f64| NSAppleEventDescriptor::descriptorWithDouble(secs);
        let set_to = |spec: &NSAppleEventDescriptor, data: &NSAppleEventDescriptor, snap: &MprisSnapshot| answer(&event(CORE, SET, Some(spec), Some(data)), snap, snap.measured_at);
        assert!(matches!(set_to(&of_app(PLAYER_POSITION), &to(42.0), &snap), Answer::Run(MprisCommand::SeekTo(42.0))));
        assert!(matches!(set_to(&of_app(PLAYER_POSITION), &NSAppleEventDescriptor::descriptorWithInt32(-5), &snap), Answer::Run(MprisCommand::SeekTo(0.0))));
        assert!(matches!(set_to(&of_app(PLAYER_POSITION), &to(42.0), &MprisSnapshot { can_seek: false, ..playing() }), Answer::Ignore));
        assert!(matches!(set_to(&of_track(NAME), &to(1.0), &snap), Answer::Fail(ERR_WRITE_DENIED)));
        let words = NSAppleEventDescriptor::descriptorWithString(ns_string!("soon"));
        assert!(matches!(set_to(&of_app(PLAYER_POSITION), &words, &snap), Answer::Fail(ERR_COERCION)));
    }
}
