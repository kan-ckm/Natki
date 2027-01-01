// natki link: two devices on one wi-fi, paired with a code, keeping one library
// what has no cfg is what the phone needs too, and hub is the computer that answers it

pub mod auth;
pub mod brake;
pub mod caller;
pub mod door;
pub mod first;
pub mod http;
pub mod marks;
pub mod pocket;
mod seal;
pub mod sync;

#[cfg(feature = "desktop")]
pub mod cloud;
#[cfg(feature = "desktop")]
pub mod follow;
#[cfg(feature = "desktop")]
mod hub;
#[cfg(feature = "desktop")]
pub mod mdns;
#[cfg(feature = "desktop")]
pub mod snapshot;

#[cfg(feature = "desktop")]
pub use hub::*;

pub const LINK_PORT: u16 = 47801;
pub const PAIR_PORT: u16 = 47802;
// 2 signs every call and pairs without sending the key
pub const PROTOCOL: i64 = 2;

pub fn base_url(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("http://[{}]:{}", host, port)
    } else {
        format!("http://{}:{}", host, port)
    }
}
