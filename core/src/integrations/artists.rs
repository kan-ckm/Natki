// the artists someone follows elsewhere, found on youtube by their names

use crate::integrations::matcher::pace::pacing_delay;
use crate::youtube::innertube::InnerTube;
use crate::youtube::models::{ArtistItem, YTItem};
use crate::youtube::search::fold_phrase;

// one of a long list, which is why it waits before all but the first. fails when youtube wants a break, and then the rest would too
pub async fn find(innertube: &InnerTube, name: &str, picture: Option<&str>, step: usize) -> Result<Option<ArtistItem>, String> {
    if step > 0 {
        tokio::time::sleep(pacing_delay(step)).await;
    }
    if let Some(wait) = innertube.bot_cooldown_remaining() {
        return Err(format!("YouTube asked for a break of {}s.", wait.as_secs()));
    }
    match innertube.search(name, "artists").await {
        Ok(found) => Ok(best(&found.items, name, picture)),
        Err(e) if InnerTube::is_bot_check_error(&e) => Err(e),
        Err(_) => Ok(None),
    }
}

// the first one with the same name, or else whoever youtube put on top
fn best(items: &[YTItem], name: &str, picture: Option<&str>) -> Option<ArtistItem> {
    let wanted = fold_phrase(name);
    let score = |artist: &ArtistItem| {
        let title = fold_phrase(&artist.title);
        match () {
            _ if wanted.is_empty() => 1,
            _ if title == wanted => 3,
            _ if title.contains(&wanted) || wanted.contains(&title) => 2,
            _ => 1,
        }
    };
    let artists = items.iter().filter_map(|item| match item {
        YTItem::Artist(a) if a.id.starts_with("UC") => Some(a),
        _ => None,
    });
    let mut artist = artists.rev().max_by_key(|a| score(a))?.clone();
    artist.thumbnail = artist.thumbnail.filter(|url| !url.trim().is_empty()).or_else(|| picture.map(str::to_string));
    Some(artist)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artist(id: &str, title: &str) -> YTItem {
        YTItem::Artist(ArtistItem { id: id.into(), title: title.into(), thumbnail: None, subtitle: None })
    }

    #[test]
    fn the_same_name_comes_before_the_top_result() {
        let found = [artist("UC1", "Mỹ Tâm Cover"), artist("MPLA2", "Mỹ Tâm"), artist("UC3", "My Tam"), artist("UC4", "Mỹ Tâm")];
        assert_eq!(best(&found, "Mỹ Tâm", None).unwrap().id, "UC3");
        assert_eq!(best(&found, "Someone else", Some("https://p")).map(|a| (a.id, a.thumbnail)), Some(("UC1".into(), Some("https://p".into()))));
        assert!(best(&found[1..2], "Mỹ Tâm", None).is_none(), "only pages that can be followed");
    }
}
