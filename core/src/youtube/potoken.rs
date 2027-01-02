// BotGuard / Web Anti-Abuse (WAA) protocol helpers and built-in PoToken provider contract.
// Network calls stay in pure Rust; only the obfuscated BotGuard VM runs in a short-lived WebView.

use crate::youtube::client::YouTubeClient;
use crate::youtube::innertube::IpFamily;
use crate::youtube::session::ProxyConfig;
use base64::Engine;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

pub const BG_REQUEST_KEY: &str = "O43z0dpjhgX20SCx4KAo";
// Public YouTube/Google BotGuard WAA (`jnn-pa.googleapis.com`) client key served to all web
// browsers, not a private credential; secret-scanner alerts on this value are false positives.
pub const BG_API_KEY: &str = "AIzaSyDyT5W0Jh49F30Pqqtyfdf7pDLFKLJoAnw";
pub const WAA_CREATE_URL: &str =
    "https://jnn-pa.googleapis.com/$rpc/google.internal.waa.v1.Waa/Create";
pub const YT_GENERATE_IT_URL: &str = "https://www.youtube.com/api/jnn/v1/GenerateIT";
pub const WAA_GENERATE_IT_URL: &str =
    "https://jnn-pa.googleapis.com/$rpc/google.internal.waa.v1.Waa/GenerateIT";
pub const YT_HOMEPAGE_URL: &str = "https://www.youtube.com/";
// the scripts below run on a page of youtube that has nothing on it
pub const PROOF_PAGE: &str = "https://www.youtube.com/robots.txt";
pub const BUILTIN_POTOKEN_FAIL_COOLDOWN_SECS: u64 = 120;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BgChallenge {
    pub interpreter_js: String,
    pub program: String,
    pub global_name: String,
    #[serde(default)]
    pub yt_config_json: Option<String>,
    #[serde(default)]
    pub homepage_fallback_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoTokenMintSpec {
    pub content_binding: String,
    pub ip_family: IpFamily,
    pub proxy: Option<ProxyConfig>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoTokenMintResult {
    pub po_token: String,
    pub ttl_secs: i64,
}

pub type BuiltinPoTokenFn = Arc<
    dyn Fn(PoTokenMintSpec) -> Pin<Box<dyn Future<Output = Result<PoTokenMintResult, String>> + Send>>
        + Send
        + Sync,
>;

/// Descrambles the base64url challenge string returned by `Waa/Create` (`byte + 97`).
pub fn descramble_challenge(scrambled: &str) -> Option<String> {
    let mut normalized = String::with_capacity(scrambled.len() + 4);
    for ch in scrambled.chars() {
        match ch {
            '-' => normalized.push('+'),
            '_' => normalized.push('/'),
            '.' => normalized.push('='),
            c => normalized.push(c),
        }
    }
    let rem = normalized.len() % 4;
    if rem != 0 {
        for _ in 0..(4 - rem) {
            normalized.push('=');
        }
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(normalized.as_bytes())
        .ok()?;
    let decoded: Vec<u8> = raw.into_iter().map(|b| b.wrapping_add(97)).collect();
    String::from_utf8(decoded).ok()
}

fn first_non_empty_string(val: Option<&Value>) -> Option<String> {
    match val? {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Array(arr) => arr.iter().find_map(|item| {
            item.as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
        }),
        _ => None,
    }
}

/// Parses a `Waa/Create` JSON payload into `(interpreter_js, interpreter_url, program, global_name)`.
pub fn parse_bg_challenge_json(
    raw: &Value,
) -> Result<(Option<String>, Option<String>, String, String), String> {
    let arr = raw
        .as_array()
        .ok_or_else(|| "BotGuard challenge response was not a JSON array.".to_string())?;
    let challenge_val: Value;
    let challenge_data = if arr.len() > 1 {
        if let Some(scrambled) = arr[1].as_str() {
            let descrambled = descramble_challenge(scrambled)
                .ok_or_else(|| "Failed to descramble BotGuard challenge.".to_string())?;
            challenge_val = serde_json::from_str(&descrambled)
                .map_err(|e| format!("Failed to parse descrambled BotGuard challenge: {e}"))?;
            challenge_val
                .as_array()
                .ok_or_else(|| "Descrambled BotGuard challenge was not an array.".to_string())?
        } else if let Some(inner) = arr[0].as_array() {
            inner
        } else {
            return Err("BotGuard challenge payload missing challenge array.".to_string());
        }
    } else if let Some(inner) = arr.first().and_then(Value::as_array) {
        inner
    } else {
        return Err("BotGuard challenge payload was empty.".to_string());
    };

    let interpreter_js = first_non_empty_string(challenge_data.get(1));
    let interpreter_url = first_non_empty_string(challenge_data.get(2));
    let program = challenge_data
        .get(4)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| "BotGuard challenge missing program.".to_string())?;
    let global_name = challenge_data
        .get(5)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| "BotGuard challenge missing globalName.".to_string())?;

    Ok((interpreter_js, interpreter_url, program, global_name))
}

/// Parses a `GenerateIT` JSON payload into `(integrity_token, ttl_secs)`.
pub fn parse_integrity_token_json(raw: &Value) -> Result<(String, i64), String> {
    let arr = raw
        .as_array()
        .ok_or_else(|| "GenerateIT response was not a JSON array.".to_string())?;
    let token = arr
        .first()
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "GenerateIT response missing integrityToken.".to_string())?;
    let ttl = arr
        .get(1)
        .and_then(Value::as_i64)
        .unwrap_or(3600)
        .clamp(300, 3600);
    Ok((token, ttl))
}

pub fn build_potoken_http_client(
    ip_family: IpFamily,
    proxy: Option<&ProxyConfig>,
) -> Result<Client, String> {
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(12));
    if let Some(p) = proxy.and_then(|cfg| cfg.to_reqwest_proxy().transpose()).transpose()? {
        builder = builder.proxy(p);
    } else {
        match ip_family {
            IpFamily::Auto => {}
            IpFamily::V4 => builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
            IpFamily::V6 => builder = builder.local_address(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
        }
    }
    builder
        .build()
        .map_err(|e| format!("Failed to build PoToken HTTP client: {e}"))
}

fn waa_headers(req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    req.header("content-type", "application/json+protobuf")
        .header("x-goog-api-key", BG_API_KEY)
        .header("x-user-agent", "grpc-web-javascript/0.1")
        .header("user-agent", YouTubeClient::WEB_USER_AGENT)
}

fn decode_js_single_quoted(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'x' if i + 3 < bytes.len() => {
                    if let (Some(h), Some(l)) = (hex_val(bytes[i + 2]), hex_val(bytes[i + 3])) {
                        out.push((h << 4) | l);
                        i += 4;
                        continue;
                    }
                }
                b'u' if i + 5 < bytes.len() => {
                    let hex_slice = &raw[i + 2..i + 6];
                    if let Ok(code) = u32::from_str_radix(hex_slice, 16) {
                        if let Some(ch) = char::from_u32(code) {
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            i += 6;
                            continue;
                        }
                    }
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                    continue;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                    continue;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                    continue;
                }
                other => {
                    out.push(other);
                    i += 2;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn extract_balanced_json_object(src: &str, open_brace: usize) -> Option<&str> {
    let bytes = src.as_bytes();
    if *bytes.get(open_brace)? != b'{' {
        return None;
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut i = open_brace;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
        } else {
            match b {
                b'"' => in_string = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&src[open_brace..=i]);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn extract_ytatn_r_string(after_call: &str) -> Option<&str> {
    let r_pos = after_call.find("'R'")?;
    let mut rest = &after_call[r_pos + 3..];
    rest = rest.trim_start();
    rest = rest.strip_prefix(':')?;
    rest = rest.trim_start();
    rest = rest.strip_prefix('\'')?;
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'\'' {
            return Some(&rest[..i]);
        }
        i += 1;
    }
    None
}

/// Parses the `(ytcfg, window.ytAtN)` BotGuard challenge embedded on `https://www.youtube.com/`.
pub fn parse_homepage_challenge(
    html: &str,
) -> Result<(Option<String>, Option<String>, String, String, Option<String>), String> {
    let mut first_valid_cfg: Option<String> = None;
    let mut event_id_cfg: Option<String> = None;
    for (pos, _) in html.match_indices("ytcfg.set({") {
        let brace_pos = pos + "ytcfg.set(".len();
        if let Some(obj) = extract_balanced_json_object(html, brace_pos) {
            if serde_json::from_str::<Value>(obj).is_ok() {
                if obj.contains("\"EVENT_ID\"") {
                    event_id_cfg = Some(obj.to_string());
                    break;
                }
                if first_valid_cfg.is_none() {
                    first_valid_cfg = Some(obj.to_string());
                }
            }
        }
    }
    let yt_config_json = event_id_cfg.or(first_valid_cfg);

    let att_pos = html
        .find("window.ytAtN(")
        .ok_or_else(|| "Homepage HTML missing window.ytAtN challenge.".to_string())?;
    let after_att = &html[att_pos + "window.ytAtN(".len()..];
    let raw_r = extract_ytatn_r_string(after_att)
        .ok_or_else(|| "Homepage window.ytAtN missing 'R' payload.".to_string())?;
    let decoded_r = decode_js_single_quoted(raw_r);
    let att_json: Value = serde_json::from_str(&decoded_r)
        .map_err(|e| format!("Failed to parse homepage ytAtN JSON: {e}"))?;
    let bg = att_json
        .get("bgChallenge")
        .or_else(|| att_json.pointer("/R/bgChallenge"))
        .ok_or_else(|| "Homepage ytAtN payload missing bgChallenge.".to_string())?;

    let interpreter_js = bg
        .pointer("/interpreterJavascript/privateDoNotAccessOrElseSafeScriptWrappedValue")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    let interpreter_url = bg
        .pointer("/interpreterUrl/privateDoNotAccessOrElseTrustedResourceUrlWrappedValue")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    let program = bg
        .get("program")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Homepage bgChallenge missing program.".to_string())?;
    let global_name = bg
        .get("globalName")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Homepage bgChallenge missing globalName.".to_string())?;

    Ok((
        interpreter_js,
        interpreter_url,
        program,
        global_name,
        yt_config_json,
    ))
}

async fn download_interpreter_js(
    http: &Client,
    interpreter_js: Option<String>,
    interpreter_url: Option<String>,
) -> Result<String, String> {
    if let Some(js) = interpreter_js {
        return Ok(js);
    }
    let raw_url = interpreter_url.ok_or_else(|| {
        "[interpreter] BotGuard challenge missing interpreter script and URL.".to_string()
    })?;
    let url = if raw_url.starts_with("//") {
        format!("https:{raw_url}")
    } else {
        raw_url
    };
    let js_resp = http
        .get(&url)
        .header("user-agent", YouTubeClient::WEB_USER_AGENT)
        .send()
        .await
        .map_err(|e| format!("[interpreter] BotGuard interpreter download failed: {e}"))?;
    if !js_resp.status().is_success() {
        return Err(format!(
            "[interpreter] BotGuard interpreter returned HTTP {}.",
            js_resp.status().as_u16()
        ));
    }
    js_resp
        .text()
        .await
        .map_err(|e| format!("[interpreter] BotGuard interpreter read failed: {e}"))
}

async fn fetch_homepage_bg_challenge(http: &Client) -> Result<BgChallenge, String> {
    let resp = http
        .get(YT_HOMEPAGE_URL)
        .header("accept", "*/*")
        .header("accept-language", "en-US,en;q=0.9")
        .header("user-agent", YouTubeClient::WEB_USER_AGENT)
        .send()
        .await
        .map_err(|e| format!("[homepage] YouTube homepage fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "[homepage] YouTube homepage returned HTTP {}.",
            resp.status().as_u16()
        ));
    }
    let html = resp
        .text()
        .await
        .map_err(|e| format!("[homepage] YouTube homepage read failed: {e}"))?;
    let (interpreter_js, interpreter_url, program, global_name, yt_config_json) =
        parse_homepage_challenge(&html).map_err(|e| format!("[homepage] {e}"))?;
    let interpreter_js = download_interpreter_js(http, interpreter_js, interpreter_url).await?;
    Ok(BgChallenge {
        interpreter_js,
        program,
        global_name,
        yt_config_json,
        homepage_fallback_reason: None,
    })
}

pub async fn fetch_bg_challenge(http: &Client) -> Result<BgChallenge, String> {
    // Prefer the homepage (ytcfg, ytAtN) challenge so BotGuard sees the real EVENT_ID.
    let homepage_err = match fetch_homepage_bg_challenge(http).await {
        Ok(challenge) => return Ok(challenge),
        Err(e) => e,
    };
    let resp = waa_headers(http.post(WAA_CREATE_URL))
        .json(&json!([BG_REQUEST_KEY]))
        .send()
        .await
        .map_err(|e| format!("{homepage_err} | [waa/create] request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "{homepage_err} | [waa/create] returned HTTP {}.",
            resp.status().as_u16()
        ));
    }
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| format!("{homepage_err} | [waa/create] invalid JSON: {e}"))?;
    let (interpreter_js, interpreter_url, program, global_name) =
        parse_bg_challenge_json(&payload)
            .map_err(|e| format!("{homepage_err} | [waa/create] {e}"))?;
    let interpreter_js = download_interpreter_js(http, interpreter_js, interpreter_url)
        .await
        .map_err(|e| format!("{homepage_err} | {e}"))?;
    Ok(BgChallenge {
        interpreter_js,
        program,
        global_name,
        yt_config_json: None,
        homepage_fallback_reason: Some(homepage_err),
    })
}

pub async fn generate_integrity_token(
    http: &Client,
    botguard_response: &str,
) -> Result<(String, i64), String> {
    let body = json!([BG_REQUEST_KEY, botguard_response]);
    let mut last_err = String::new();
    for url in [WAA_GENERATE_IT_URL, YT_GENERATE_IT_URL] {
        match waa_headers(http.post(url)).json(&body).send().await {
            Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
                Ok(payload) => return parse_integrity_token_json(&payload)
                    .map_err(|e| format!("[generate-it] {e}")),
                Err(e) => last_err = format!("[generate-it] invalid JSON ({url}): {e}"),
            },
            Ok(resp) => {
                last_err = format!(
                    "[generate-it] ({url}) returned HTTP {}.",
                    resp.status().as_u16()
                );
            }
            Err(e) => {
                last_err = format!("[generate-it] ({url}) failed: {e}");
            }
        }
    }
    Err(last_err)
}

// runs the challenge and posts what it answers, which the integrity token is asked for with
pub fn snapshot_script(challenge: &BgChallenge) -> Result<String, String> {
    let interp_json = serde_json::to_string(&challenge.interpreter_js)
        .map_err(|e| format!("Failed to encode interpreter JS: {e}"))?;
    let program_json = serde_json::to_string(&challenge.program)
        .map_err(|e| format!("Failed to encode BotGuard program: {e}"))?;
    let global_json = serde_json::to_string(&challenge.global_name)
        .map_err(|e| format!("Failed to encode BotGuard global name: {e}"))?;
    let ytcfg_inject = match &challenge.yt_config_json {
        Some(cfg) => {
            let cfg_str = serde_json::to_string(cfg)
                .map_err(|e| format!("Failed to encode ytcfg JSON: {e}"))?;
            format!("window.yt = {{ config_: JSON.parse({cfg_str}) }};\n")
        }
        None => String::new(),
    };
    Ok(format!(
        r#"(async function() {{
  function post(obj) {{
    try {{
      if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(JSON.stringify(obj));
    }} catch (_) {{}}
  }}
  try {{
    {ytcfg_inject}(new Function({interp_json}))();
    var vm = window[{global_json}];
    if (!vm || typeof vm.a !== 'function') {{
      throw new Error('BotGuard VM unavailable');
    }}
    var asyncSnap = null;
    var setupResolve = null;
    var setupPromise = new Promise(function(resolve, reject) {{
      setupResolve = resolve;
      setTimeout(function() {{ reject(new Error('BotGuard setup timed out')); }}, 5000);
    }});
    var noop = function() {{}};
    vm.a(
      {program_json},
      function(asyncSnapshotFn) {{
        asyncSnap = asyncSnapshotFn;
        if (setupResolve) setupResolve(asyncSnapshotFn);
      }},
      true,
      undefined,
      noop,
      [[], []],
      undefined,
      false,
      [noop, noop, noop, noop, noop]
    );
    var snapFn = await setupPromise;
    if (typeof snapFn !== 'function') {{
      throw new Error('BotGuard asyncSnapshot unavailable');
    }}
    window.__natkiWebPoSignalOutput = [];
    var snapPromise = new Promise(function(resolve, reject) {{
      setTimeout(function() {{ reject(new Error('BotGuard snapshot timed out')); }}, 5000);
      snapFn(function(response) {{ resolve(response); }}, [
        undefined,
        undefined,
        window.__natkiWebPoSignalOutput,
        undefined
      ]);
    }});
    var bgResponse = await snapPromise;
    if (typeof bgResponse !== 'string' || !bgResponse) {{
      throw new Error('BotGuard snapshot returned empty response');
    }}
    post({{ kind: 'snapshot', bgResponse: bgResponse }});
  }} catch (e) {{
    post({{ kind: 'error', message: String((e && e.message) || e) }});
  }}
}})();"#
    ))
}

// on the same page after that: posts the token for one binding
pub fn mint_script(integrity_token: &str, content_binding: &str) -> Result<String, String> {
    let it_json = serde_json::to_string(integrity_token)
        .map_err(|e| format!("Failed to encode integrity token: {e}"))?;
    let binding_json = serde_json::to_string(content_binding)
        .map_err(|e| format!("Failed to encode content binding: {e}"))?;
    Ok(format!(
        r#"(async function() {{
  function post(obj) {{
    try {{
      if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(JSON.stringify(obj));
    }} catch (_) {{}}
  }}
  function b64ToU8(raw) {{
    var s = String(raw || '').replace(/-/g, '+').replace(/_/g, '/').replace(/\./g, '=');
    while (s.length % 4 !== 0) s += '=';
    var bin = atob(s);
    var out = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }}
  function u8ToB64Url(bytes) {{
    var bin = '';
    for (var i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
    return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_');
  }}
  try {{
    var getMinter = window.__natkiWebPoSignalOutput && window.__natkiWebPoSignalOutput[0];
    if (typeof getMinter !== 'function') {{
      throw new Error('webPoSignalOutput minter unavailable');
    }}
    var mintFn = await getMinter(b64ToU8({it_json}));
    if (typeof mintFn !== 'function') {{
      throw new Error('WebPO mint callback unavailable');
    }}
    var minted = await mintFn(new TextEncoder().encode({binding_json}));
    if (!(minted instanceof Uint8Array) || minted.length === 0) {{
      throw new Error('WebPO minter returned invalid bytes');
    }}
    post({{ kind: 'token', poToken: u8ToB64Url(minted) }});
  }} catch (e) {{
    post({{ kind: 'error', message: String((e && e.message) || e) }});
  }}
}})();"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scramble(plain: &str) -> String {
        let shifted: Vec<u8> = plain.bytes().map(|b| b.wrapping_sub(97)).collect();
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(shifted)
    }

    #[test]
    fn descrambles_and_parses_waa_create_challenge() {
        let inner = json!([
            "msg-1",
            ["var bg=1;"],
            null,
            "hash123",
            "PROG_BYTES",
            "trayride",
            null,
            "exp"
        ]);
        let scrambled = scramble(&inner.to_string());
        let raw = json!([null, scrambled]);
        let (js, url, program, global_name) = parse_bg_challenge_json(&raw).unwrap();
        assert_eq!(js.as_deref(), Some("var bg=1;"));
        assert_eq!(url, None);
        assert_eq!(program, "PROG_BYTES");
        assert_eq!(global_name, "trayride");
    }

    #[test]
    fn parses_direct_array_challenge_and_integrity_token() {
        let raw = json!([[
            "msg-2",
            null,
            ["//www.google.com/js/th/abc.js"],
            "hash456",
            "PROG2",
            "myglobal"
        ]]);
        let (js, url, program, global_name) = parse_bg_challenge_json(&raw).unwrap();
        assert_eq!(js, None);
        assert_eq!(url.as_deref(), Some("//www.google.com/js/th/abc.js"));
        assert_eq!(program, "PROG2");
        assert_eq!(global_name, "myglobal");

        let it = json!(["tok_abc", 1800, 300, "fallback"]);
        assert_eq!(parse_integrity_token_json(&it).unwrap(), ("tok_abc".into(), 1800));
        assert_eq!(
            parse_integrity_token_json(&json!(["tok_short", 10])).unwrap(),
            ("tok_short".into(), 300)
        );
        assert_eq!(
            parse_integrity_token_json(&json!(["tok_long", 99999])).unwrap(),
            ("tok_long".into(), 3600)
        );
    }

    #[test]
    fn parses_homepage_ytcfg_and_ytatn_challenge() {
        let html = r#"<script>ytcfg.set('EMERGENCY_BASE_URL', '\/error_204?x={not_ytcfg}');
ytcfg.set({"EVENT_ID":"evt_123","NEST":{"a":"b}"}});</script>
<script>window.ytAtN({'R': '\x7b\x22bgChallenge\x22:\x7b\x22program\x22:\x22PROG_HP\x22,\x22globalName\x22:\x22tray_hp\x22,\x22interpreterUrl\x22:\x7b\x22privateDoNotAccessOrElseTrustedResourceUrlWrappedValue\x22:\x22//www.google.com/js/th/hp.js\x22\x7d\x7d\x7d','T':'sig',});</script>"#;
        let (js, url, program, global_name, cfg) = parse_homepage_challenge(html).unwrap();
        assert_eq!(js, None);
        assert_eq!(url.as_deref(), Some("//www.google.com/js/th/hp.js"));
        assert_eq!(program, "PROG_HP");
        assert_eq!(global_name, "tray_hp");
        let cfg_str = cfg.expect("ytcfg JSON extracted");
        assert!(cfg_str.contains("\"EVENT_ID\":\"evt_123\""));
        assert!(cfg_str.contains("\"a\":\"b}\""));
    }
}
