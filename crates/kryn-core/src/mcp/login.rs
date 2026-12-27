//! Signing in to a remote MCP server (OAuth 2.1, as the MCP specification defines it; the
//! protocol itself is in the official SDK).
//!
//! The user signs in in their browser: Kryn never sees a password. It gets a token made for
//! this server, kept in the vault under the address of the server, so that it
//! is never given to another one.

use std::time::Duration;

use rmcp::transport::auth::{AuthError, AuthorizationManager, AuthorizationRequest, CredentialStore, OAuthState, StoredCredentials};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use super::client::brief;
use super::McpServer;
use crate::error::{CoreError, Result};
use crate::secrets;
use crate::storage::Db;

/// Time left to the user to sign in.
pub(crate) const WAIT: Duration = Duration::from_secs(300);
/// For a browser to send its request, and to read the answer.
const READ: Duration = Duration::from_secs(10);
const MAX_REQUEST: usize = 16 * 1024;

/// Token of a server, in the vault: its reference, and the address it is bound to.
#[derive(Clone)]
struct Token(String, String);

impl Token {
    /// `None` for a local server.
    fn of(server: &McpServer) -> Option<Self> {
        let origin = server.origin()?;
        Some(Self(format!("mcp-login:{}:{origin}", server.secret_ref), origin))
    }

    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&str, &str) -> Result<T> + Send + 'static,
    ) -> std::result::Result<T, AuthError> {
        let Self(reference, origin) = self.clone();
        tokio::task::spawn_blocking(move || f(&reference, &origin))
            .await
            .map_err(|e| AuthError::CredentialStoreError(e.to_string()))?
            .map_err(|e| AuthError::CredentialStoreError(e.to_string()))
    }
}

#[async_trait::async_trait]
impl CredentialStore for Token {
    async fn load(&self) -> std::result::Result<Option<StoredCredentials>, AuthError> {
        let text = self.run(|r, to| secrets::get(r, Some(to))).await?;
        // Not readable: as if the user had never signed in.
        Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
    }

    async fn save(&self, credentials: StoredCredentials) -> std::result::Result<(), AuthError> {
        let text = serde_json::to_string(&credentials).map_err(|e| AuthError::CredentialStoreError(e.to_string()))?;
        self.run(move |r, to| secrets::set(r, Some(to), &text)).await
    }

    async fn clear(&self) -> std::result::Result<(), AuthError> {
        self.run(|r, _| secrets::delete(r)).await
    }
}

/// Where the token of a remote server is in the vault, if the user signed in.
pub(super) fn reference(server: &McpServer) -> Option<String> {
    Token::of(server).map(|t| t.0)
}

/// Whether the user signed in to this server. Blocking.
pub fn signed_in(server: &McpServer) -> Result<bool> {
    Token::of(server).map_or(Ok(false), |t| Ok(secrets::get(&t.0, Some(&t.1))?.is_some()))
}

/// Forgets the token of a server. Blocking.
pub fn sign_out(server: &McpServer) -> Result<()> {
    Token::of(server).map_or(Ok(()), |t| secrets::delete(&t.0))
}

/// Same, for a server that is already deleted or moved.
pub(super) fn forget(server: &McpServer) {
    if let Some(t) = Token::of(server) {
        secrets::forget(&t.0);
    }
}

/// To call once the user signed in: what they agreed to with another account no longer
/// applies. If the server was deleted or moved in the meantime, the token is forgotten.
pub fn applied(db: &Db, server: &McpServer) -> Result<()> {
    let sql = "UPDATE mcp_servers SET revision = revision + 1 WHERE id = ?1 AND url = ?2";
    if db.conn()?.execute(sql, (server.id, &server.url))? == 0 {
        sign_out(server)?;
        return Err(super::not_found(server.id));
    }
    Ok(())
}

/// For the connection: `None` if the user never signed in.
pub(super) async fn manager(server: &McpServer, url: &str) -> std::result::Result<Option<AuthorizationManager>, AuthError> {
    let Some(vault) = Token::of(server) else { return Ok(None) };
    // A vault that does not open must not stop the servers that need no sign-in: the others
    // will ask for it.
    if !matches!(vault.load().await, Ok(Some(_))) {
        return Ok(None);
    }
    let mut manager = AuthorizationManager::new(url).await?;
    manager.set_credential_store(vault);
    Ok(manager.initialize_from_store().await?.then_some(manager))
}

fn failed(e: AuthError) -> CoreError {
    CoreError::InvalidInput(match e {
        AuthError::NoAuthorizationSupport => "This server has no sign-in: it may need a key in a header.".into(),
        AuthError::RegistrationFailed(_) => "This server does not accept new applications: it needs a key in a header.".into(),
        e => format!("The sign-in failed: {}.", brief(e)),
    })
}

/// Opens the page of the server with `open`, and waits for the user to come back from it.
/// `page`: what their browser then shows.
pub async fn sign_in(
    server: &McpServer,
    page: &str,
    open: impl FnOnce(&str) -> Result<()>,
    stop: &CancellationToken,
) -> Result<()> {
    let bad = |m: &str| CoreError::InvalidInput(m.into());
    let (Some(url), Some(vault)) = (&server.url, Token::of(server)) else {
        return Err(bad("A local server has no sign-in."));
    };
    let wait = async {
        // Only this computer can reach it.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let callback = format!("http://127.0.0.1:{}/callback", listener.local_addr()?.port());
        let mut state = OAuthState::new(url, None).await.map_err(failed)?;
        if let OAuthState::Unauthorized(m) = &mut state {
            m.set_credential_store(vault);
        }
        let request = AuthorizationRequest::new(&callback).with_client_name("Kryn");
        state.start_authorization(request).await.map_err(failed)?;
        let address = state.get_authorization_url().await.map_err(failed)?;
        // Chosen by the server: nothing else than a web page is opened.
        let parsed = super::address(&address)?;
        let expected = reqwest::Url::parse(&parsed)
            .ok()
            .and_then(|u| u.query_pairs().find(|(k, _)| k == "state").map(|(_, v)| v.into_owned()))
            .ok_or_else(|| bad("The sign-in failed: the server gave an invalid address."))?;
        open(&parsed)?;
        let answer = answered(&listener, &callback, &expected, page).await?;
        if let Some((_, why)) = answer.query_pairs().find(|(k, _)| k == "error") {
            return Err(CoreError::InvalidInput(format!("The sign-in was refused: {}.", brief(why))));
        }
        state.handle_callback_url(answer.as_str()).await.map_err(failed)
    };
    tokio::select! {
        _ = stop.cancelled() => Err(bad("The sign-in was cancelled.")),
        r = tokio::time::timeout(WAIT, wait) => r.unwrap_or_else(|_| Err(bad("The sign-in took too long: start it again."))),
    }
}

/// Waits for the page of the server to send the browser back. Any program or page can call
/// this address: only the answer to this sign-in (`state`) ends the wait.
pub(crate) async fn answered(listener: &TcpListener, callback: &str, expected: &str, page: &str) -> Result<reqwest::Url> {
    let own = reqwest::Url::parse(callback).map_err(|e| CoreError::Internal(format!("return address: {e}")))?;
    loop {
        let (mut stream, _) = listener.accept().await?;
        let path = tokio::time::timeout(READ, requested(&mut stream)).await.ok().flatten();
        let url = path
            .filter(|p| p.starts_with('/'))
            .and_then(|p| own.join(&p).ok())
            .filter(|u| u.origin() == own.origin() && u.path() == own.path())
            .filter(|u| u.query_pairs().any(|(k, v)| k == "state" && v == expected));
        let (status, text) = if url.is_some() { ("200 OK", page) } else { ("404 Not Found", "") };
        let text = text.replace('&', "&amp;").replace('<', "&lt;");
        let html = format!("<!doctype html><meta charset=\"utf-8\"><title>Kryn</title><body style=\"font:16px system-ui;margin:3em\">{text}");
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
            html.len()
        );
        let reply = async {
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(html.as_bytes()).await?;
            stream.shutdown().await
        };
        // The browser may be gone: the answer is what counts.
        let _ = tokio::time::timeout(READ, reply).await;
        if let Some(url) = url {
            return Ok(url);
        }
    }
}

/// Path of a `GET` request.
async fn requested(stream: &mut TcpStream) -> Option<String> {
    let mut got = vec![];
    let mut part = [0; 1024];
    while !got.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut part).await.ok()?;
        if n == 0 || got.len() + n > MAX_REQUEST {
            return None;
        }
        got.extend_from_slice(&part[..n]);
    }
    let text = String::from_utf8(got).ok()?;
    let mut line = text.lines().next()?.split(' ');
    (line.next()? == "GET").then(|| line.next().map(str::to_owned))?
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    use super::super::client::{Servers, State};
    use super::super::{delete, get, save, McpInput};
    use super::*;
    use crate::storage::Storage;

    /// Server whose tools need a token, and that signs in by itself.
    async fn protected() -> MockServer {
        let s = MockServer::start().await;
        let at = s.uri();
        let reply = |v: serde_json::Value| ResponseTemplate::new(200).set_body_json(v);
        let resource = json!({ "resource": format!("{at}/mcp"), "authorization_servers": [at] });
        Mock::given(path("/.well-known/oauth-protected-resource/mcp")).respond_with(reply(resource)).mount(&s).await;
        let metadata = json!({
            "issuer": at,
            "authorization_endpoint": format!("{at}/authorize"),
            "token_endpoint": format!("{at}/token"),
            "registration_endpoint": format!("{at}/register"),
            "response_types_supported": ["code"],
            "code_challenge_methods_supported": ["S256"]
        });
        Mock::given(path("/.well-known/oauth-authorization-server")).respond_with(reply(metadata)).mount(&s).await;
        let register = |r: &Request| {
            let mut v: serde_json::Value = r.body_json().unwrap();
            assert_eq!(v["client_name"], "Kryn");
            v["client_id"] = "c1".into();
            ResponseTemplate::new(201).set_body_json(v)
        };
        Mock::given(method("POST")).and(path("/register")).respond_with(register).mount(&s).await;
        let token = json!({ "access_token": "t".repeat(4000), "token_type": "Bearer", "expires_in": 3600, "refresh_token": "r" });
        Mock::given(method("POST")).and(path("/token")).respond_with(reply(token)).mount(&s).await;
        let mcp = |r: &Request| {
            let token = r.headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
            if token != format!("Bearer {}", "t".repeat(4000)) {
                return ResponseTemplate::new(401).insert_header("WWW-Authenticate", "Bearer");
            }
            let Ok(m) = r.body_json::<serde_json::Value>() else { return ResponseTemplate::new(405) };
            let result = match m["method"].as_str().unwrap_or_default() {
                "initialize" => json!({
                    "protocolVersion": m["params"]["protocolVersion"], "capabilities": { "tools": {} },
                    "serverInfo": { "name": "x", "version": "1" }
                }),
                "tools/list" => json!({ "tools": [{ "name": "echo", "inputSchema": { "type": "object" } }] }),
                _ => return ResponseTemplate::new(202),
            };
            ResponseTemplate::new(200).set_body_json(json!({ "jsonrpc": "2.0", "id": m["id"], "result": result }))
        };
        Mock::given(path("/mcp")).respond_with(mcp).mount(&s).await;
        s
    }

    fn added(st: &Storage, id: Option<i64>, url: String) -> McpServer {
        let input = McpInput { id, name: "web".into(), url: Some(url), command: String::new(), args: vec![], env: vec![], enabled: true };
        save(&st.config, &input).unwrap()
    }

    /// The browser: goes back to Kryn with `answer` in place of the code.
    fn browser(answer: &'static str) -> impl FnOnce(&str) -> Result<()> {
        move |address: &str| {
            let url = reqwest::Url::parse(address).unwrap();
            let get = |name: &str| url.query_pairs().find(|(k, _)| k == name).unwrap().1.into_owned();
            let (back, state) = (get("redirect_uri"), get("state"));
            tokio::spawn(async move {
                let client = reqwest::Client::new();
                // Other pages of the browser cannot end the sign-in.
                let wrong = client.get(format!("{back}?code=evil&state=guess")).send().await.unwrap();
                assert_eq!(wrong.status(), 404);
                let page = client.get(format!("{back}?{answer}&state={state}")).send().await.unwrap().text().await.unwrap();
                assert!(page.contains("a &lt;b>"), "{page}");
            });
            Ok(())
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn sign_in_then_out() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Arc::new(Storage::open(tmp.path()).unwrap());
        let web = protected().await;
        let s = added(&st, None, format!("{}/mcp", web.uri()));
        let servers = Servers::default();
        let failure = async |s: &McpServer| {
            servers.start(st.clone(), s.clone());
            let mut changes = servers.changes();
            while servers.status(s.id).state != State::Failed {
                tokio::time::timeout(Duration::from_secs(20), changes.changed()).await.unwrap().unwrap();
            }
            servers.status(s.id).error.unwrap()
        };
        assert_eq!(failure(&s).await, "The server asks for a key or a sign-in.");

        let stop = CancellationToken::new();
        let e = sign_in(&s, "a <b>", browser("error=access_denied"), &stop).await.unwrap_err().to_string();
        assert_eq!(e, "The sign-in was refused: access_denied.");
        assert!(!signed_in(&s).unwrap());
        let stopped = CancellationToken::new();
        stopped.cancel();
        assert!(sign_in(&s, "", |_| Ok(()), &stopped).await.unwrap_err().to_string().contains("cancelled"));

        sign_in(&s, "a <b>", browser("code=ok"), &stop).await.unwrap();
        applied(&st.config, &s).unwrap();
        assert!(signed_in(&s).unwrap());
        let s = get(&st.config, s.id).unwrap();
        assert_eq!(s.revision, 2);
        servers.start(st.clone(), s.clone());
        assert_eq!(servers.ready(&["web__echo".into()]).await.unwrap().len(), 1);

        // The token stays with the address it was given for.
        let moved = added(&st, Some(s.id), "http://127.0.0.1:9/mcp".into());
        assert!(!signed_in(&moved).unwrap() && !signed_in(&s).unwrap());
        // Signed in to a server that was moved in the meantime.
        Token::of(&s).unwrap().save(StoredCredentials::new("c".into(), None, vec![], None)).await.unwrap();
        assert!(applied(&st.config, &s).is_err() && !signed_in(&s).unwrap());

        let s = added(&st, Some(s.id), format!("{}/mcp", web.uri()));
        sign_in(&s, "a <b>", browser("code=ok"), &stop).await.unwrap();
        sign_out(&s).unwrap();
        assert_eq!(failure(&s).await, "The server asks for a key or a sign-in.");
        sign_in(&s, "a <b>", browser("code=ok"), &stop).await.unwrap();
        delete(&st, s.id).unwrap();
        assert!(!signed_in(&s).unwrap());
    }

    #[tokio::test]
    async fn a_server_without_sign_in() {
        let tmp = tempfile::tempdir().unwrap();
        let st = Storage::open(tmp.path()).unwrap();
        let web = MockServer::start().await;
        let s = added(&st, None, format!("{}/mcp", web.uri()));
        let e = sign_in(&s, "", |_| panic!("no page to open"), &CancellationToken::new()).await.unwrap_err().to_string();
        assert!(e.contains("key in a header"), "{e}");
    }
}
