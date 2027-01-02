// the pictures playlists have at the service they came from

use std::time::Duration;

const MAX_BYTES: usize = 10 * 1024 * 1024;

// apple hands out a small one for its lists
pub fn large(url: &str) -> String {
    if url.contains("mzstatic.com/") {
        url.replace("/256x256cc.jpg", "/720x720cc.jpg")
    } else {
        url.to_string()
    }
}

pub async fn fetch(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let answer = http.get(large(url)).timeout(Duration::from_secs(15)).send().await.map_err(|e| e.without_url().to_string())?;
    if !answer.status().is_success() {
        return Err(format!("HTTP {}", answer.status().as_u16()));
    }
    if answer.content_length().is_some_and(|len| len > MAX_BYTES as u64) {
        return Err("too large".into());
    }
    let bytes = answer.bytes().await.map_err(|e| e.without_url().to_string())?;
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err("empty or too large".into());
    }
    Ok(bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::large;

    #[test]
    fn only_apples_pictures_come_in_another_size() {
        assert_eq!(large("https://is1-ssl.mzstatic.com/image/thumb/abc/256x256cc.jpg"), "https://is1-ssl.mzstatic.com/image/thumb/abc/720x720cc.jpg");
        assert_eq!(large("https://i.scdn.co/image/cover"), "https://i.scdn.co/image/cover");
    }
}
