// requests to youtube leave through the app's own http stack, see natki-core's transport.rs for why

use crate::convert::IpChoice;
use natki_core::youtube::transport::{ApiAnswer, ApiRequest, SendFn};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, uniffi::Record)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub family: IpChoice,
    pub timeout_ms: u64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct HttpAnswer {
    pub status: u16,
    pub retry_after: Option<String>,
    pub body: Vec<u8>,
    // automatic when it isn't known
    pub family: IpChoice,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SendError {
    #[error("timed out")]
    TimedOut,
    #[error("{detail}")]
    Failed { detail: String },
}

// anything the app didn't expect to go wrong while sending
impl From<uniffi::UnexpectedUniFFICallbackError> for SendError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { detail: e.reason }
    }
}

// blocks until the answer is there, it is always called on a thread of its own
#[uniffi::export(with_foreign)]
pub trait HttpSender: Send + Sync {
    fn send(&self, request: HttpRequest) -> Result<HttpAnswer, SendError>;
}

pub(crate) fn through(sender: Arc<dyn HttpSender>) -> SendFn {
    Arc::new(move |request: ApiRequest| {
        let sender = sender.clone();
        Box::pin(async move {
            let request = HttpRequest {
                method: request.method,
                url: request.url,
                headers: request.headers.into_iter().collect(),
                body: request.body,
                family: request.family.into(),
                timeout_ms: request.timeout.as_millis() as u64,
            };
            let answer = tokio::task::spawn_blocking(move || sender.send(request))
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
            Ok(ApiAnswer {
                status: answer.status,
                retry_after: answer.retry_after,
                body: answer.body,
                family: answer.family.known(),
            })
        })
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::Duration;

    // stands in for the app when the tests run on a computer
    #[derive(Default)]
    pub(crate) struct Reqwest(reqwest::blocking::Client);

    impl HttpSender for Reqwest {
        fn send(&self, request: HttpRequest) -> Result<HttpAnswer, SendError> {
            let failed = |e: reqwest::Error| if e.is_timeout() { SendError::TimedOut } else { SendError::Failed { detail: e.to_string() } };
            let local: Option<std::net::IpAddr> = match request.family {
                IpChoice::Auto => None,
                IpChoice::V4 => Some(std::net::Ipv4Addr::UNSPECIFIED.into()),
                IpChoice::V6 => Some(std::net::Ipv6Addr::UNSPECIFIED.into()),
            };
            let client = match local {
                None => self.0.clone(),
                some => reqwest::blocking::Client::builder().local_address(some).build().map_err(failed)?,
            };
            let mut out = client
                .request(request.method.parse().unwrap(), &request.url)
                .timeout(Duration::from_millis(request.timeout_ms))
                .body(request.body);
            for (k, v) in &request.headers {
                out = out.header(k, v);
            }
            let answer = out.send().map_err(failed)?;
            Ok(HttpAnswer {
                status: answer.status().as_u16(),
                retry_after: None,
                family: answer.remote_addr().map_or(IpChoice::Auto, |a| if a.is_ipv6() { IpChoice::V6 } else { IpChoice::V4 }),
                body: answer.bytes().map_err(failed)?.to_vec(),
            })
        }
    }

    #[test]
    fn a_timeout_reads_the_way_the_core_looks_for_it() {
        assert!(SendError::TimedOut.to_string().starts_with("timed out"));
    }
}
