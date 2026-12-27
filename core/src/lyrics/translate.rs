// zero-API-key bilingual lyrics translator using Google Translate's public web widget endpoint

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;
use tokio::sync::Semaphore;

const LINE_MARKER: &str = "\n@@@\n";
const BATCH_CHAR_BUDGET: usize = 1_500;
const LINE_PARALLELISM: usize = 4;

static MARKER_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*@@@\s*").expect("valid MARKER_RE"));

// splits lines into batches under BATCH_CHAR_BUDGET so long songs never get truncated
pub fn split_batches(lines: &[String], budget: usize) -> Vec<Vec<String>> {
    let mut batches = Vec::new();
    let mut cur = Vec::new();
    let mut cur_len = 0usize;
    for line in lines {
        let add = line.chars().count() + LINE_MARKER.len();
        if cur_len + add > budget && !cur.is_empty() {
            batches.push(cur);
            cur = Vec::new();
            cur_len = 0;
        }
        cur.push(line.clone());
        cur_len += add;
    }
    if !cur.is_empty() {
        batches.push(cur);
    }
    batches
}

// joins the nested Google Translate response array and splits back on the line marker
pub fn parse_google_translate_response(body: &str, expected: usize) -> Option<Vec<String>> {
    let root: Value = serde_json::from_str(body).ok()?;
    let segments = root.get(0)?.as_array()?;
    let mut joined = String::new();
    for seg in segments {
        if let Some(piece) = seg.get(0).and_then(Value::as_str) {
            joined.push_str(piece);
        }
    }
    let parts: Vec<String> = MARKER_RE.split(&joined).map(|s| s.trim().to_string()).collect();
    (parts.len() == expected).then_some(parts)
}

// returns None for lines that came back identical to the source so already-native lines aren't duplicated
pub fn suppress_identical(sources: &[String], translated: Vec<String>) -> Vec<Option<String>> {
    sources
        .iter()
        .zip(translated)
        .map(|(src, tr)| {
            let trimmed = tr.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(src.trim()) {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
        .collect()
}

pub async fn translate_lines(client: &reqwest::Client, lines: &[String], target_lang: &str) -> Result<Vec<Option<String>>, String> {
    let target = target_lang.trim();
    if target.is_empty() {
        return Err("Pick a target language first.".into());
    }
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    // translate only non-blank lines while remembering their original positions
    let mut non_empty_idx = Vec::new();
    let mut non_empty_txt = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !line.trim().is_empty() {
            non_empty_idx.push(i);
            non_empty_txt.push(line.clone());
        }
    }
    if non_empty_txt.is_empty() {
        return Ok(vec![None; lines.len()]);
    }

    let mut out_dense = Vec::with_capacity(non_empty_txt.len());
    for batch in split_batches(&non_empty_txt, BATCH_CHAR_BUDGET) {
        let translated = match translate_batch(client, &batch, target).await {
            Some(parts) => parts,
            None => translate_line_by_line(client, &batch, target)
                .await
                .ok_or_else(|| "Couldn't translate lyrics right now.".to_string())?,
        };
        out_dense.extend(translated);
    }
    if out_dense.len() != non_empty_txt.len() {
        return Err("Translation didn't line up with the lyrics.".into());
    }

    let filtered = suppress_identical(&non_empty_txt, out_dense);
    let mut result = vec![None; lines.len()];
    for (orig_i, tr) in non_empty_idx.into_iter().zip(filtered) {
        result[orig_i] = tr;
    }
    Ok(result)
}

async fn translate_batch(client: &reqwest::Client, lines: &[String], target_lang: &str) -> Option<Vec<String>> {
    let payload = lines.join(LINE_MARKER);
    let resp = client
        .get("https://translate.googleapis.com/translate_a/single")
        .query(&[
            ("client", "gtx"),
            ("sl", "auto"),
            ("tl", target_lang),
            ("dt", "t"),
            ("q", payload.as_str()),
        ])
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    parse_google_translate_response(&body, lines.len())
}

async fn translate_line_by_line(client: &reqwest::Client, lines: &[String], target_lang: &str) -> Option<Vec<String>> {
    let gate = std::sync::Arc::new(Semaphore::new(LINE_PARALLELISM));
    let mut handles = Vec::with_capacity(lines.len());
    for line in lines {
        let client = client.clone();
        let line = line.clone();
        let target = target_lang.to_string();
        let gate = gate.clone();
        handles.push(tokio::spawn(async move {
            let _permit = gate.acquire_owned().await.ok()?;
            translate_batch(&client, std::slice::from_ref(&line), &target)
                .await
                .and_then(|mut v| v.pop())
        }));
    }
    let mut results = Vec::with_capacity(lines.len());
    let mut any_ok = false;
    for (orig, handle) in lines.iter().zip(handles) {
        match handle.await.ok().flatten() {
            Some(t) => {
                any_ok = true;
                results.push(t);
            }
            None => results.push(orig.clone()),
        }
    }
    any_ok.then_some(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_batches_respects_budget_and_order() {
        let lines = vec!["hello world".into(), "second line here".into(), "third line".into()];
        let batches = split_batches(&lines, 24);
        assert_eq!(batches.len(), 3);
        let flat: Vec<String> = batches.into_iter().flatten().collect();
        assert_eq!(flat, lines);
    }

    #[test]
    fn parse_google_translate_joins_segments_and_splits_markers() {
        let body = r#"[
            [["Xin chào\n", "Hello\n", null, null, 1],
             ["@@@\n", "@@@\n", null, null, 1],
             ["Thế giới", "World", null, null, 1]],
            null, "en"
        ]"#;
        let parsed = parse_google_translate_response(body, 2).expect("parsed 2 lines");
        assert_eq!(parsed, vec!["Xin chào", "Thế giới"]);
        assert!(parse_google_translate_response(body, 3).is_none());
    }

    #[test]
    fn suppress_identical_hides_unchanged_lines() {
        let src = vec!["Hello".into(), "Goodbye".into(), "Yeah".into()];
        let tr = vec!["hello".into(), "Tạm biệt".into(), "  ".into()];
        assert_eq!(
            suppress_identical(&src, tr),
            vec![None, Some("Tạm biệt".into()), None]
        );
    }
}
