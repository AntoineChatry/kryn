//! Small helpers shared by the provider clients: JSON requests with a timeout and
//! user-facing error messages.

use std::time::Duration;

use serde::de::DeserializeOwned;

use crate::error::{CoreError, Result};

/// Timeout for short metadata requests (version, model list, model details).
pub const META_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn get_json<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    api_key: Option<&str>,
) -> Result<T> {
    send_json(client.get(url), url, api_key).await
}

pub async fn post_json<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    api_key: Option<&str>,
    body: &serde_json::Value,
) -> Result<T> {
    send_json(client.post(url).json(body), url, api_key).await
}

async fn send_json<T: DeserializeOwned>(
    mut req: reqwest::RequestBuilder,
    url: &str,
    api_key: Option<&str>,
) -> Result<T> {
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }
    let resp = req.timeout(META_TIMEOUT).send().await.map_err(|e| request_error(url, &e))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(status_error(url, status, &body));
    }
    let bytes = resp.bytes().await.map_err(|e| request_error(url, &e))?;
    serde_json::from_slice(&bytes).map_err(|e| {
        CoreError::Provider(format!("Unexpected answer from {url}: {e}"))
    })
}

fn request_error(url: &str, e: &reqwest::Error) -> CoreError {
    let msg = if e.is_connect() {
        format!("Could not connect to {url}: is the server running?")
    } else if e.is_timeout() {
        format!("No answer from {url} in time.")
    } else {
        format!("Network error with {url}: {e}")
    };
    CoreError::Provider(msg)
}

fn status_error(url: &str, status: reqwest::StatusCode, body: &str) -> CoreError {
    // Servers usually answer `{"error": "..."}` or `{"error": {"message": "..."}}`.
    let detail = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            let e = v.get("error")?;
            e.as_str()
                .or_else(|| e.get("message").and_then(|m| m.as_str()))
                .map(str::to_owned)
        })
        .unwrap_or_else(|| body.chars().take(200).collect());
    let detail = match detail.trim() {
        "" => status.canonical_reason().unwrap_or("no details"),
        d => d,
    };
    let code = status.as_u16();
    CoreError::Provider(match code {
        401 | 403 => format!("{url} answered HTTP {code} (API key missing or refused): {detail}"),
        404 => format!("{url} answered HTTP {code} (wrong address or API not supported): {detail}"),
        _ => format!("{url} answered HTTP {code}: {detail}"),
    })
}
