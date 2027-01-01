// the pictures playlists were given here, for a paired phone

use super::*;
use crate::link::sync::{Cover, CoversReply};
use base64::Engine;
use std::collections::BTreeMap;

// pictures are kept at 720 pixels or so and far below this
const MOST_COVER: u64 = 1 << 20;
// one answer with pictures stays below what a phone takes in comfortably
const COVERS_AT_ONCE: usize = 2 << 20;

// says which picture it is without reading it. a style drawn from the title and the songs is no picture, so it has none
fn cover_tag(cover: Option<&str>) -> Option<String> {
    let path = cover.map(Path::new).filter(|p| p.is_absolute())?;
    let about = fs::metadata(path).ok().filter(|m| m.is_file() && (1..=MOST_COVER).contains(&m.len()))?;
    let at = about.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    Some(format!("{}-{}-{at}", path.file_stem()?.to_string_lossy(), about.len()))
}

impl Library {
    // the pictures of the playlists a phone asks about, as far as it doesn't have them
    pub async fn covers_for_phone(&self, have: &BTreeMap<String, String>) -> CoversReply {
        let paths: HashMap<String, Option<String>> = self.data.read().await.playlists.iter().map(|p| (p.id.clone(), p.cover.clone())).collect();
        let mut reply = CoversReply::default();
        let mut size = 0;
        for (list, known) in have {
            let Some(path) = paths.get(list) else { continue };
            let tag = cover_tag(path.as_deref()).unwrap_or_default();
            if tag == *known {
                continue;
            }
            if size >= COVERS_AT_ONCE {
                reply.more = true;
                break;
            }
            let picture = match path {
                Some(path) if !tag.is_empty() => match fs::read(path) {
                    Ok(bytes) => base64::engine::general_purpose::STANDARD.encode(bytes),
                    Err(_) => continue,
                },
                _ => String::new(),
            };
            size += picture.len();
            reply.covers.push(Cover { list: list.clone(), tag, picture });
        }
        reply
    }
}
