// the connection and account settings youtube is asked with

use super::*;

pub(super) fn network_config_from_settings(s: &AppSettings) -> YouTubeNetworkConfig {
    let ip_family = match s
        .prefs
        .pointer("/network/ipVersion")
        .and_then(Value::as_str)
        .unwrap_or("auto")
    {
        "v4" => IpFamily::V4,
        "v6" => IpFamily::V6,
        _ => IpFamily::Auto,
    };
    let enabled = s.prefs.pointer("/network/proxyEnabled").and_then(Value::as_bool).unwrap_or(false);
    let scheme = match s
        .prefs
        .pointer("/network/proxyScheme")
        .and_then(Value::as_str)
        .unwrap_or("http")
    {
        "socks5" => ProxyScheme::Socks5,
        _ => ProxyScheme::Http,
    };
    let host_port = s
        .prefs
        .pointer("/network/proxyHostPort")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let username = s
        .prefs
        .pointer("/network/proxyUser")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let password = s
        .prefs
        .pointer("/network/proxyPass")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let proxy = if enabled && !host_port.trim().is_empty() {
        Some(ProxyConfig { enabled, scheme, host_port, username, password })
    } else {
        None
    };
    let potoken_url = s
        .prefs
        .pointer("/network/potokenUrl")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_string);
    YouTubeNetworkConfig { ip_family, proxy, potoken_url }
}

pub(super) fn ytmusic_auth_flags(s: &AppSettings) -> (bool, bool) {
    let playback = s
        .prefs
        .pointer("/ytmusic/useAuthForPlayback")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let browse = s
        .prefs
        .pointer("/ytmusic/useAuthForBrowse")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    (playback, browse)
}

pub(super) async fn sync_ytmusic_auth(innertube: &Arc<InnerTube>, ytmusic: &YouTubeMusicStore, settings: &AppSettings) {
    let (use_playback, use_browse) = ytmusic_auth_flags(settings);
    let auth = ytmusic.to_session_auth(use_playback, use_browse);
    let should_warm = auth.use_for_playback && auth.has_cookie();
    innertube.set_session_auth(auth).await;
    if should_warm {
        let it_warm = innertube.clone();
        tokio::spawn(async move {
            it_warm.warm_builtin_potoken().await;
        });
    }
}
