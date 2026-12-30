// everything natki knows that isn't drawing
// what has no cfg is shared with the phone app through mobile/ffi, the rest is only for the desktop

#[cfg(feature = "desktop")]
pub mod ai_filter;
#[cfg(feature = "desktop")]
pub mod autoeq;
#[cfg(feature = "desktop")]
pub mod backup;
pub mod integrations;
#[cfg(feature = "desktop")]
pub mod library;
#[cfg(feature = "desktop")]
pub mod link;
#[cfg(feature = "desktop")]
pub mod local;
#[cfg(feature = "desktop")]
pub mod logs;
pub mod lyrics;
#[cfg(feature = "desktop")]
pub mod mcp;
#[cfg(feature = "desktop")]
pub mod modules;
#[cfg(feature = "desktop")]
pub mod offline;
#[cfg(feature = "desktop")]
pub mod palette;
#[cfg(feature = "desktop")]
pub mod profiles;
#[cfg(feature = "desktop")]
pub mod recommend;
#[cfg(feature = "desktop")]
pub mod replaygain;
pub mod romanize;
pub mod secrets;
#[cfg(feature = "desktop")]
pub mod song_about;
#[cfg(feature = "desktop")]
pub mod sources;
pub mod storage;
#[cfg(feature = "desktop")]
pub mod updater;
pub mod youtube;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
