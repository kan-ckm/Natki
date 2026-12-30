#[cfg(feature = "desktop")]
pub mod cipher;
// the phone never asks as the web player, the only one whose links need its script run
#[cfg(not(feature = "desktop"))]
#[path = "cipher_off.rs"]
pub mod cipher;
pub mod client;
pub mod innertube;
pub mod json;
pub mod models;
pub mod potoken;
#[cfg(feature = "desktop")]
pub mod proxy;
pub mod renderers;
pub mod search;
pub mod session;
pub mod transport;