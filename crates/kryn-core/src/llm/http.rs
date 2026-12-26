//! Small helpers shared by the provider clients: JSON requests with a timeout and
//! user-facing error messages.

use std::time::Duration;

use serde::de::DeserializeOwned;

use super::Endpoint;
use crate::error::{CoreError, Result};

/// Timeout for short metadata requests (version, model list, model details).
pub const META_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn get_json<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    ep: &Endpoint,
) -> Result<T> {
    send_json(client.get(url), url, ep).await
}

pub async fn post_json<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    ep: &Endpoint,
    body: &serde_json::Value,
) -> Result<T> {
    send_json(client.post(url).json(body), url, ep).await
}

/// A question that changes nothing on the server: asked again once if the connection breaks, as
/// one kept open may have just been closed by the server.
async fn ask(req: impl Fn() -> reqwest::RequestBuilder, url: &str, ep: &Endpoint) -> Result<reqwest::Response> {
    let send = || ep.authorize(req()).timeout(META_TIMEOUT).send();
    match send().await {
        Err(e) if !e.is_timeout() && !e.is_connect() => send().await,
        r => r,
    }
    .map_err(|e| request_error(url, &e))
}

/// `None`: the server answers, but not that. An error: it could not be asked.
pub async fn get_json_if_known<T: DeserializeOwned>(client: &reqwest::Client, url: &str, ep: &Endpoint) -> Result<Option<T>> {
    let resp = ask(|| client.get(url), url, ep).await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let bytes = resp.bytes().await.map_err(|e| request_error(url, &e))?;
    Ok(serde_json::from_slice(&bytes).ok())
}

/// Same as `post_json`, for a question (see `ask`). `None`: the server has no such address, or
/// nothing there for this body.
pub async fn post_json_if_known<T: DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
    ep: &Endpoint,
    body: &serde_json::Value,
) -> Result<Option<T>> {
    let resp = ask(|| client.post(url).json(body), url, ep).await?;
    if matches!(resp.status().as_u16(), 404 | 405 | 501) {
        return Ok(None);
    }
    read_json(resp, url).await.map(Some)
}

async fn send_json<T: DeserializeOwned>(
    req: reqwest::RequestBuilder,
    url: &str,
    ep: &Endpoint,
) -> Result<T> {
    let resp = ep.authorize(req).timeout(META_TIMEOUT).send().await.map_err(|e| request_error(url, &e))?;
    read_json(resp, url).await
}

async fn read_json<T: DeserializeOwned>(resp: reqwest::Response, url: &str) -> Result<T> {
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
        300..=399 => format!("{url} answered HTTP {code}: it redirects to another server, which Kryn does not follow. Enter the final address."),
        401 | 403 => format!("{url} answered HTTP {code} (API key missing or refused): {detail}"),
        404 => format!("{url} answered HTTP {code} (wrong address or API not supported): {detail}"),
        _ => format!("{url} answered HTTP {code}: {detail}"),
    })
}
