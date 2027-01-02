// songs played with an account need a token that only a browser can make. the app lends its web view for that

use natki_core::youtube::client::YouTubeClient;
use natki_core::youtube::potoken::{build_potoken_http_client, fetch_bg_challenge, generate_integrity_token, mint_script, snapshot_script, BuiltinPoTokenFn, PoTokenMintResult, PoTokenMintSpec, PROOF_PAGE};
use serde_json::Value;
use std::sync::Arc;

// both block, they are called on a thread of their own
#[uniffi::export(with_foreign)]
pub trait ProofPage: Send + Sync {
    // runs the script on that page, opened as that browser and kept until it is let go, and gives what it posts to window.ipc. none when it took too long
    fn ask(&self, url: String, agent: String, script: String) -> Option<String>;
    fn let_go(&self);
}

pub(crate) fn maker(page: Arc<dyn ProofPage>) -> BuiltinPoTokenFn {
    Arc::new(move |spec| {
        let page = page.clone();
        Box::pin(async move {
            let made = make(&page, spec).await;
            let _ = tokio::task::spawn_blocking(move || page.let_go()).await;
            made
        })
    })
}

async fn make(page: &Arc<dyn ProofPage>, spec: PoTokenMintSpec) -> Result<PoTokenMintResult, String> {
    let http = build_potoken_http_client(spec.ip_family, spec.proxy.as_ref())?;
    let challenge = fetch_bg_challenge(&http).await?;
    let answer = ask(page, snapshot_script(&challenge)?, "bgResponse").await?;
    let (token, ttl_secs) = generate_integrity_token(&http, &answer).await?;
    let po_token = ask(page, mint_script(&token, &spec.content_binding)?, "poToken").await?;
    Ok(PoTokenMintResult { po_token, ttl_secs })
}

async fn ask(page: &Arc<dyn ProofPage>, script: String, wanted: &str) -> Result<String, String> {
    let page = page.clone();
    let said = tokio::task::spawn_blocking(move || page.ask(PROOF_PAGE.to_string(), YouTubeClient::WEB_USER_AGENT.to_string(), script)).await.map_err(|e| e.to_string())?;
    let said: Value = serde_json::from_str(&said.ok_or("the page gave no answer")?).map_err(|e| e.to_string())?;
    match said.get(wanted).and_then(Value::as_str).filter(|answer| !answer.is_empty()) {
        Some(answer) => Ok(answer.to_string()),
        None => Err(said.get("message").and_then(Value::as_str).unwrap_or("the page gave an empty answer").to_string()),
    }
}
