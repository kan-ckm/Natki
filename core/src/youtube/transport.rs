// one request to youtube, sent by this program's own http client or by the app around it
// android phones send them through the app, so that everything goes over one connection. youtube refused nearly every
// song asked for over a second one opened seconds after the first (measured on android in december 2026)

use crate::youtube::innertube::IpFamily;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct ApiRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    // the kind of address to connect over, links only work over the one they were given to
    pub family: IpFamily,
    pub timeout: Duration,
}

#[derive(Clone, Debug, Default)]
pub struct ApiAnswer {
    pub status: u16,
    pub retry_after: Option<String>,
    pub body: Vec<u8>,
    // the kind of address that was really used
    pub family: Option<IpFamily>,
}

// errors come back as text, starting with "timed out" when nothing answered in time
pub type SendFn = Arc<dyn Fn(ApiRequest) -> Pin<Box<dyn Future<Output = Result<ApiAnswer, String>> + Send>> + Send + Sync>;
