//! "Sign in with ChatGPT" (docs/DESIGN.md §11): the models of OpenAI, paid by the ChatGPT plan of
//! the user. OpenAI documents it for open source applications, and gives Kryn a token of its own.
//!
//! The user signs in on the page of OpenAI, in their browser: Kryn never sees a password, and never
//! reads the sign-in of another program (Codex). The token stays in the vault, bound to the address
//! of the API. Kryn renews it, and has it revoked when the user signs out.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
use chacha20poly1305::aead::{Generate, Key};
use chacha20poly1305::XChaCha20Poly1305;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::error::{CoreError, Result};
use crate::llm::{ModelInfo, ModelKind};
use crate::mcp::login::{answered, WAIT};
use crate::providers::origin;
use crate::secrets;

const API: &str = "https://api.openai.com/v1";
/// Address of the provider. Not the same text as with an API key: it is another account, so that
/// what the user agreed to send to one is not given to the other.
pub const ADDRESS: &str = "https://api.openai.com/v1 (ChatGPT)";
const ISSUER: &str = "https://auth.openai.com";
/// Only to register: OpenAI then gives Kryn a client of its own, for this user.
const NEW_CLIENT: &str = "dynamic_agent_client";
const PLAN: &str = "chatgpt.tokens.use.direct";
const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Group of the tools of Kryn in a request: this service wants them in one.
const TOOLS: &str = "kryn";
const TIMEOUT: Duration = Duration::from_secs(20);
/// A token is renewed this long before its end, in seconds.
const MARGIN: u64 = 300;
/// A sign-out does not wait longer for OpenAI.
const REVOKE_WAIT: Duration = Duration::from_secs(20);
/// Difference allowed between the clocks, in seconds.
const SKEW: u64 = 120;
/// Attempts to revoke, one second apart then two.
const REVOKE: u64 = 3;

/// Not for what starts by itself: the plan of the user is only spent on what they ask.
pub fn not_alone() -> CoreError {
    CoreError::InvalidInput("Not with ChatGPT: Kryn only uses your plan for the messages you write.".into())
}

tokio::task_local! {
    static ALONE: bool;
}

/// Runs an answer. `alone`: nobody wrote its message just now, so that no model it uses can be one
/// of ChatGPT, not even that of an agent it asks.
pub async fn within<F: Future>(alone: bool, answer: F) -> F::Output {
    ALONE.scope(alone, answer).await
}

fn signed_out() -> CoreError {
    CoreError::Provider("ChatGPT is not signed in: click “Continue with ChatGPT” in Providers.".into())
}

fn no_plan() -> CoreError {
    CoreError::Provider("You did not let Kryn use your ChatGPT plan: click “Continue with ChatGPT” in Providers to change it.".into())
}

fn failed(why: impl std::fmt::Display) -> CoreError {
    CoreError::Provider(format!("The sign-in to ChatGPT failed: {why}."))
}

/// What the vault keeps. Without tokens once signed out: OpenAI asks to keep the same client for
/// the same user, and the same host for the same installation.
#[derive(Clone, Serialize, Deserialize)]
struct Record {
    host: String,
    client: Option<String>,
    /// Who the client was made for.
    subject: Option<String>,
    email: Option<String>,
    /// The user was told once that their plan is in use.
    told: bool,
    tokens: Option<Tokens>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    /// Seconds since 1970.
    ends: u64,
    scopes: Vec<String>,
}

impl Tokens {
    fn plan(&self) -> bool {
        self.scopes.iter().any(|s| s == PLAN)
    }
}

/// What the interface shows: never a token.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub signed_in: bool,
    pub email: Option<String>,
    /// The user lets Kryn use their plan.
    pub plan: bool,
    /// First time that their plan is in use: to be told.
    pub first: bool,
}

impl Account {
    fn of(record: Option<&Record>) -> Self {
        let tokens = record.and_then(|r| r.tokens.as_ref());
        Self {
            signed_in: tokens.is_some(),
            email: record.and_then(|r| r.email.clone()),
            plan: tokens.is_some_and(Tokens::plan),
            first: false,
        }
    }
}

/// Held while the tokens change: a renewal replaces them all, and the previous ones are refused.
static CHANGES: Mutex<()> = Mutex::const_new(());

/// Where the requests go.
pub fn api(base_url: &str) -> &str {
    if base_url == ADDRESS { API } else { base_url }
}

const PREFIX: &str = "chatgpt:";

pub fn reference(base_url: &str) -> String {
    format!("{PREFIX}{}", api(base_url))
}

/// The address of a reference, if it is one of ChatGPT.
pub fn of_reference(reference: &str) -> Option<&str> {
    reference.strip_prefix(PREFIX)
}

/// Blocking.
fn read(base_url: &str) -> Result<Option<Record>> {
    let text = secrets::get(&reference(base_url), origin(base_url).as_deref())?;
    // Not readable: as if the user had never signed in.
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| CoreError::Internal(format!("vault task failed: {e}")))?
}

async fn load(base_url: &str) -> Result<Option<Record>> {
    let base = base_url.to_owned();
    blocking(move || read(&base)).await
}

async fn save(base_url: &str, record: &Record) -> Result<()> {
    let (base, text) = (base_url.to_owned(), serde_json::to_string(record)?);
    blocking(move || secrets::set(&reference(&base), origin(&base).as_deref(), &text)).await
}

/// Blocking.
pub fn account(base_url: &str) -> Result<Account> {
    Ok(Account::of(read(base_url)?.as_ref()))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn random() -> [u8; 32] {
    Key::<XChaCha20Poly1305>::generate().into()
}

fn random_text() -> String {
    BASE64_URL_SAFE_NO_PAD.encode(random())
}

/// Tells this installation from the others of the same user, and nothing else.
fn new_host() -> String {
    let mut b = [0; 16];
    b.copy_from_slice(&random()[..16]);
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("urn:uuid:{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

fn issuer(base_url: &str) -> String {
    // The tests play OpenAI themselves.
    if cfg!(test) && api(base_url) != API { format!("{base_url}/auth") } else { ISSUER.to_owned() }
}

/// Machine name of an error: `{"error": "x"}` or `{"error": {"code": "x"}}`.
fn code(v: &Value) -> Option<&str> {
    v["error"].as_str().or_else(|| v["error"]["code"].as_str()).or_else(|| v["error"]["type"].as_str())
}

async fn post(client: &reqwest::Client, url: &str, form: &[(&str, &str)]) -> Result<(reqwest::StatusCode, Value)> {
    let sent = client.post(url).timeout(TIMEOUT).form(form).send().await;
    // Its address holds nothing, but an error of the library could quote more than that.
    let answer = sent.map_err(|e| failed(e.without_url()))?;
    let status = answer.status();
    let body = answer.bytes().await.map_err(|e| failed(e.without_url()))?;
    Ok((status, serde_json::from_slice(&body).unwrap_or_default()))
}

/// An address of the sign-in service, as it publishes them. Never on another server.
async fn published(client: &reqwest::Client, base_url: &str, name: &str) -> Result<String> {
    let issuer = issuer(base_url);
    let asked = client.get(format!("{issuer}/.well-known/openid-configuration")).timeout(TIMEOUT).send().await;
    let v: Value = asked.map_err(|e| failed(e.without_url()))?.json().await.map_err(|e| failed(e.without_url()))?;
    let url = v[name].as_str().unwrap_or_default();
    if origin(url).is_none() || origin(url) != origin(&issuer) {
        return Err(failed(format!("OpenAI did not give its address “{name}”")));
    }
    Ok(url.to_owned())
}

struct Granted {
    tokens: Tokens,
    subject: String,
    email: Option<String>,
}

/// The claims of an identity token, once its signature and what it is for are checked.
fn claims(token: &str, keys: &Value, issuer: &str, client: &str, nonce: &str) -> Option<Value> {
    let decode = |s: &str| BASE64_URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok();
    let (signed, signature) = token.rsplit_once('.')?;
    let (head, body) = signed.split_once('.')?;
    let head: Value = serde_json::from_slice(&decode(head)?).ok()?;
    if head["alg"] != "RS256" {
        return None;
    }
    let key = keys["keys"].as_array()?.iter().find(|k| k["kty"] == "RSA" && k["kid"] == head["kid"])?;
    let (n, e) = (decode(key["n"].as_str()?)?, decode(key["e"].as_str()?)?);
    if !rsa::verified(&n, &e, &Sha256::digest(signed), &decode(signature)?) {
        return None;
    }
    let c: Value = serde_json::from_slice(&decode(body)?).ok()?;
    let for_us = c["aud"] == client || c["aud"].as_array().is_some_and(|a| a.iter().any(|x| x == client));
    let current = c["exp"].as_u64()? + SKEW > now();
    let valid = c["iss"] == issuer && for_us && current && c["nonce"] == nonce && !c["sub"].as_str()?.trim().is_empty();
    valid.then_some(c)
}

fn tokens(v: &Value, known: Option<&[String]>) -> Option<Tokens> {
    let text = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let scopes = text("scope").map(|s| s.split_whitespace().map(str::to_owned).collect());
    Some(Tokens {
        access: text("access_token")?,
        refresh: text("refresh_token")?,
        ends: now() + v["expires_in"].as_u64().unwrap_or(3600),
        scopes: scopes.or_else(|| known.map(<[String]>::to_vec)).unwrap_or_default(),
    })
}

/// Opens the page of OpenAI with `open`, and waits for the user to come back from it.
/// `page`: what their browser then shows.
pub async fn sign_in(
    client: &reqwest::Client,
    base_url: &str,
    page: &str,
    open: impl FnOnce(&str) -> Result<()>,
    stop: &CancellationToken,
) -> Result<Account> {
    let record = match load(base_url).await? {
        Some(r) => r,
        None => {
            let r = Record { host: new_host(), client: None, subject: None, email: None, told: false, tokens: None };
            save(base_url, &r).await?;
            r
        }
    };
    let wait = async {
        // Only this computer can reach it.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let callback = format!("http://127.0.0.1:{}/auth/callback", listener.local_addr()?.port());
        let (state, nonce, verifier) = (random_text(), random_text(), random_text());
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let issuer = issuer(base_url);
        let mut asked = vec![
            ("client_id", record.client.as_deref().unwrap_or(NEW_CLIENT)),
            ("ext_agent_host_id", &record.host),
            ("response_type", "code"),
            ("redirect_uri", &callback),
            ("scope", SCOPES),
            ("resource", API),
            ("state", &state),
            ("nonce", &nonce),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ];
        if record.client.is_none() {
            asked.push(("agent_name_hint", "Kryn"));
        } else if let Some(email) = &record.email {
            asked.push(("login_hint", email));
        }
        // Signed in, but not for the plan: asked again.
        if record.tokens.as_ref().is_some_and(|t| !t.plan()) {
            asked.push(("prompt", "consent"));
        }
        let address = reqwest::Url::parse_with_params(&format!("{issuer}/api/accounts/authorize"), asked)
            .map_err(|e| CoreError::Internal(format!("sign-in address: {e}")))?;
        open(address.as_str())?;

        let answer = answered(&listener, &callback, &state, page).await?;
        let given = |name: &str| answer.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
        if given("iss").is_some_and(|i| i != issuer) {
            return Err(failed("the answer does not come from OpenAI"));
        }
        if let Some(why) = given("error") {
            return Err(CoreError::InvalidInput(format!("The sign-in was refused: {}.", brief(&why))));
        }
        let own = match (&record.client, given("client_id")) {
            (Some(known), Some(other)) if *known != other => return Err(failed("OpenAI answered for another registration")),
            (Some(known), _) => known.clone(),
            (None, Some(new)) if !new.is_empty() && new != NEW_CLIENT => new,
            (None, _) => return Err(failed("OpenAI did not register Kryn")),
        };
        let code = given("code").ok_or_else(|| failed("OpenAI gave no code"))?;
        Ok(Answer { own, code, verifier, callback, nonce })
    };
    let answer = tokio::select! {
        _ = stop.cancelled() => Err(cancelled()),
        r = tokio::time::timeout(WAIT, wait) => {
            r.unwrap_or_else(|_| Err(CoreError::InvalidInput("The sign-in took too long: start it again.".into())))
        }
    }?;
    let (client, base, stop) = (client.clone(), base_url.to_owned(), stop.clone());
    // On its own: tokens given by OpenAI are stored or revoked, never left behind.
    tokio::spawn(async move { finish(&client, &base, answer, record, &stop).await })
        .await
        .map_err(|e| CoreError::Internal(format!("sign-in task failed: {e}")))?
}

fn cancelled() -> CoreError {
    CoreError::InvalidInput("The sign-in was cancelled.".into())
}

/// What the browser of the user brought back, with what Kryn had asked.
struct Answer {
    own: String,
    code: String,
    verifier: String,
    callback: String,
    nonce: String,
}

async fn finish(client: &reqwest::Client, base_url: &str, answer: Answer, asked: Record, stop: &CancellationToken) -> Result<Account> {
    let granted = exchange(client, base_url, &answer).await?;
    let (own, refresh) = (answer.own, granted.tokens.refresh.clone());
    let _alone = CHANGES.lock().await;
    let kept = keep(base_url, &own, granted, asked, stop).await;
    if kept.is_err() {
        revoke(client, base_url, &own, &refresh).await;
    }
    kept
}

/// `CHANGES` is held.
async fn keep(base_url: &str, own: &str, granted: Granted, asked: Record, stop: &CancellationToken) -> Result<Account> {
    // It may have been signed out, or signed in again, since then.
    let mut record = load(base_url).await?.unwrap_or(asked);
    if stop.is_cancelled() {
        return Err(cancelled());
    }
    if record.subject.as_ref().is_some_and(|s| *s != granted.subject) || record.client.as_ref().is_some_and(|c| c != own) {
        return Err(CoreError::InvalidInput("This is another ChatGPT account: sign in with the same one, or delete ChatGPT from the providers and add it again.".into()));
    }
    let first = granted.tokens.plan() && !record.told;
    record.told |= first;
    (record.client, record.subject) = (Some(own.to_owned()), Some(granted.subject));
    record.email = granted.email.or(record.email);
    record.tokens = Some(granted.tokens);
    save(base_url, &record).await?;
    Ok(Account { first, ..Account::of(Some(&record)) })
}

fn brief(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(120).collect()
}

/// Keeps the client OpenAI gave, for a code that was refused: the next sign-in must use it, not
/// register Kryn again.
async fn register(base_url: &str, own: &str) -> Result<()> {
    let _alone = CHANGES.lock().await;
    // None: ChatGPT was deleted from the providers since then.
    if let Some(mut record) = load(base_url).await?.filter(|r| r.client.is_none()) {
        record.client = Some(own.to_owned());
        save(base_url, &record).await?;
    }
    Ok(())
}

async fn exchange(client: &reqwest::Client, base_url: &str, a: &Answer) -> Result<Granted> {
    let issuer = issuer(base_url);
    // Before: without them, tokens would be given for nothing.
    let keys = client.get(published(client, base_url, "jwks_uri").await?).timeout(TIMEOUT).send().await;
    let keys: Value = keys.map_err(|e| failed(e.without_url()))?.json().await.map_err(|e| failed(e.without_url()))?;
    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", &a.own),
        ("code", &a.code),
        ("code_verifier", &a.verifier),
        ("redirect_uri", &a.callback),
        ("resource", API),
    ];
    let (status, v) = post(client, &format!("{issuer}/api/accounts/oauth/token"), &form).await?;
    if code(&v) == Some("invalid_grant") {
        register(base_url, &a.own).await?;
        return Err(CoreError::InvalidInput("OpenAI refused this sign-in: its code may have expired, or your ChatGPT plan may not include this use. Click “Continue with ChatGPT” to try again.".into()));
    }
    if !status.is_success() {
        return Err(failed(format!("HTTP {} {}", status.as_u16(), brief(code(&v).unwrap_or_default()))));
    }
    let id = v["id_token"].as_str().unwrap_or_default();
    let Some(c) = claims(id, &keys, &issuer, &a.own, &a.nonce) else {
        if let Some(refresh) = v["refresh_token"].as_str() {
            revoke(client, base_url, &a.own, refresh).await;
        }
        return Err(failed("the identity given by OpenAI could not be verified"));
    };
    let text = |k: &str| c[k].as_str().map(str::to_owned);
    Ok(Granted {
        tokens: tokens(&v, None).ok_or_else(|| failed("OpenAI gave no token"))?,
        subject: text("sub").unwrap_or_default(),
        email: text("email").filter(|e| !e.is_empty()),
    })
}

/// Token for a request, renewed if it is about to end.
pub async fn token(client: &reqwest::Client, base_url: &str) -> Result<String> {
    if ALONE.try_with(|a| *a).unwrap_or(false) {
        return Err(not_alone());
    }
    let (client, base) = (client.clone(), base_url.to_owned());
    // On its own: once asked for, new tokens must be stored, even if the answer that needed them is
    // stopped. The previous ones are already refused.
    tokio::spawn(async move { current(&client, &base).await })
        .await
        .map_err(|e| CoreError::Internal(format!("token task failed: {e}")))?
}

async fn current(client: &reqwest::Client, base_url: &str) -> Result<String> {
    let _alone = CHANGES.lock().await;
    let mut record = load(base_url).await?.ok_or_else(signed_out)?;
    let (Some(own), Some(t)) = (&record.client, &record.tokens) else { return Err(signed_out()) };
    if !t.plan() {
        return Err(no_plan());
    }
    if t.ends > now() + MARGIN {
        return Ok(t.access.clone());
    }
    let form = [("grant_type", "refresh_token"), ("client_id", own), ("refresh_token", &t.refresh), ("resource", API)];
    let (status, v) = post(client, &format!("{}/api/accounts/oauth/token", issuer(base_url)), &form).await?;
    if !status.is_success() {
        const OVER: [&str; 6] =
            ["invalid_grant", "invalid_refresh_token", "token_expired", "refresh_token_expired", "refresh_token_invalidated", "refresh_token_reused"];
        let why = code(&v).unwrap_or_default();
        if !OVER.contains(&why) {
            // Perhaps for a moment only: the tokens stay.
            return Err(CoreError::Provider(format!("OpenAI did not renew the sign-in to ChatGPT (HTTP {} {}): try again.", status.as_u16(), brief(why))));
        }
        record.tokens = None;
        save(base_url, &record).await?;
        return Err(CoreError::Provider("Your sign-in to ChatGPT has ended: click “Continue with ChatGPT” in Providers.".into()));
    }
    let new = tokens(&v, Some(&t.scopes)).ok_or_else(|| failed("OpenAI gave no token"))?;
    let (access, plan) = (new.access.clone(), new.plan());
    record.tokens = Some(new);
    save(base_url, &record).await?;
    if plan { Ok(access) } else { Err(no_plan()) }
}

/// Whether OpenAI confirmed it.
async fn revoke(client: &reqwest::Client, base_url: &str, own: &str, refresh: &str) -> bool {
    let form = [("token", refresh), ("token_type_hint", "refresh_token"), ("client_id", own)];
    let tries = async {
        for n in 0..REVOKE {
            tokio::time::sleep(Duration::from_secs(n)).await;
            let Ok(url) = published(client, base_url, "revocation_endpoint").await else { continue };
            match post(client, &url, &form).await {
                Ok((s, _)) if s.is_success() => return true,
                // Asked again, it would say the same.
                Ok((s, _)) if s.is_client_error() => return false,
                _ => {}
            }
        }
        false
    };
    tokio::time::timeout(REVOKE_WAIT, tries).await.unwrap_or(false)
}

/// Has the token revoked, and forgets it in any case. Returns whether OpenAI confirmed it.
pub async fn sign_out(client: &reqwest::Client, base_url: &str) -> Result<bool> {
    let _alone = CHANGES.lock().await;
    let Some(mut record) = load(base_url).await? else { return Ok(true) };
    let Some(t) = record.tokens.take() else { return Ok(true) };
    let done = revoke(client, base_url, record.client.as_deref().unwrap_or_default(), &t.refresh).await;
    save(base_url, &record).await?;
    Ok(done)
}

/// The models of the account.
pub async fn models(client: &reqwest::Client, ep: &crate::llm::Endpoint) -> Result<Vec<ModelInfo>> {
    let answer = ep.authorize(client.get(format!("{}/models", ep.base_url))).timeout(TIMEOUT).send().await;
    let answer = answer.map_err(|e| CoreError::Provider(format!("OpenAI could not be reached: {e}.")))?;
    let status = answer.status();
    let v: Value = serde_json::from_slice(&answer.bytes().await.unwrap_or_default()).unwrap_or_default();
    if !status.is_success() {
        let why = v["error"]["message"].as_str().or_else(|| v["detail"].as_str()).unwrap_or_default();
        let told = || CoreError::Provider(format!("OpenAI refused to give the models of this account (HTTP {}): {}", status.as_u16(), brief(why)));
        return Err(refusal(&v["error"]).unwrap_or_else(told));
    }
    let all = v["models"].as_array().ok_or_else(|| CoreError::Provider("OpenAI gave no list of models for this account.".into()))?;
    let shown = all.iter().filter(|m| m["visibility"] == "list");
    Ok(shown
        .filter_map(|m| {
            Some(ModelInfo {
                display_name: m["display_name"].as_str().map(str::to_owned),
                supports_tools: Some(true),
                // Not in the documentation: read if they are there.
                supports_vision: m["input_modalities"].as_array().map(|i| i.iter().any(|x| x == "image")),
                context_length: m["context_window"].as_u64(),
                ..ModelInfo::named(m["slug"].as_str()?.to_owned(), ModelKind::Chat)
            })
        })
        .collect())
}

/// A request of the Responses API, as this service takes it.
pub fn adapt(mut body: Value) -> Value {
    if let Some(b) = body.as_object_mut() {
        for refused in ["temperature", "top_p", "max_output_tokens"] {
            b.remove(refused);
        }
    }
    if body["tools"].is_array() {
        let tools = body["tools"].take();
        body["tools"] = json!([{ "type": "namespace", "name": TOOLS, "description": "Tools of Kryn, the application of the user.", "tools": tools }]);
    }
    for item in body["input"].as_array_mut().into_iter().flatten() {
        if item["type"] == "function_call" && item["namespace"].is_null() {
            item["namespace"] = TOOLS.into();
        }
    }
    body
}

/// What the errors of this service mean for the user. `None`: said as it is, or worth another try.
pub fn refusal(error: &Value) -> Option<CoreError> {
    let message = match error["code"].as_str()? {
        "subscription_sharing_usage_limit_exceeded" => {
            "Usage limit reached: that of your ChatGPT plan, or the one you set for Kryn. “Manage usage” shows them.".into()
        }
        "subscription_sharing_user_not_eligible" => {
            "OpenAI does not allow the use of this ChatGPT plan here: your account, your workspace or its rules do not permit it.".into()
        }
        "subscription_sharing_invalid_user" => "OpenAI no longer accepts this sign-in: sign out of ChatGPT in Providers, then sign in again.".into(),
        "subscription_sharing_unsupported_capability" => {
            format!("OpenAI does not offer this with a ChatGPT plan: {}.", brief(error["param"].as_str().unwrap_or("?")))
        }
        "subscription_sharing_route_not_supported" | "chatpass_v2_scope_not_authorized" | "chatpass_v2_invalid_authorization_context" => {
            format!("OpenAI refused the use of your ChatGPT plan ({}).", brief(error["code"].as_str()?))
        }
        _ => return None,
    };
    Some(CoreError::Provider(message))
}

/// RSA signatures (PKCS #1 v1.5, SHA-256), checked by Windows.
#[cfg(windows)]
mod rsa {
    use std::ptr::null_mut;

    use windows_sys::Win32::Security::Cryptography::*;

    /// `n`, `e`: the public key, highest byte first.
    pub fn verified(n: &[u8], e: &[u8], hash: &[u8], signature: &[u8]) -> bool {
        // A short key can be broken; a long one only wastes time.
        if !(256..=1024).contains(&n.len()) || n[0] == 0 || e.is_empty() || e.len() > 8 {
            return false;
        }
        let head = [BCRYPT_RSAPUBLIC_MAGIC, n.len() as u32 * 8, e.len() as u32, n.len() as u32, 0, 0];
        let blob: Vec<u8> = head.iter().flat_map(|x| x.to_le_bytes()).chain(e.iter().copied()).chain(n.iter().copied()).collect();
        let mut key = null_mut();
        // SAFETY: the pointers and their sizes are those of buffers that outlive the calls; the
        // key is used only if it was made, and destroyed once.
        unsafe {
            if BCryptImportKeyPair(BCRYPT_RSA_ALG_HANDLE, null_mut(), BCRYPT_RSAPUBLIC_BLOB, &mut key, blob.as_ptr(), blob.len() as u32, 0) != 0 {
                return false;
            }
            let padding = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
            let info = (&raw const padding).cast();
            let status = BCryptVerifySignature(key, info, hash.as_ptr(), hash.len() as u32, signature.as_ptr(), signature.len() as u32, BCRYPT_PAD_PKCS1);
            BCryptDestroyKey(key);
            status == 0
        }
    }

    /// A new key: its public part (`n`, `e`), and what signs with it.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    pub fn new_key() -> (Vec<u8>, Vec<u8>, impl Fn(&[u8]) -> Vec<u8>) {
        let mut key = null_mut();
        let mut blob = vec![0u8; 1024];
        let mut size = 0;
        // SAFETY: as above. The key lives until the end of the tests.
        unsafe {
            assert_eq!(BCryptGenerateKeyPair(BCRYPT_RSA_ALG_HANDLE, &mut key, 2048, 0), 0);
            assert_eq!(BCryptFinalizeKeyPair(key, 0), 0);
            assert_eq!(BCryptExportKey(key, null_mut(), BCRYPT_RSAPUBLIC_BLOB, blob.as_mut_ptr(), blob.len() as u32, &mut size, 0), 0);
        }
        let e = u32::from_le_bytes(blob[8..12].try_into().unwrap()) as usize;
        let key = key as usize;
        let sign = move |hash: &[u8]| {
            let mut out = vec![0u8; 256];
            let mut size = 0;
            let padding = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: BCRYPT_SHA256_ALGORITHM };
            // SAFETY: as above.
            let status = unsafe {
                BCryptSignHash(key as _, (&raw const padding).cast(), hash.as_ptr(), hash.len() as u32, out.as_mut_ptr(), 256, &mut size, BCRYPT_PAD_PKCS1)
            };
            assert_eq!((status, size), (0, 256));
            out
        };
        (blob[24 + e..size as usize].to_vec(), blob[24..24 + e].to_vec(), sign)
    }
}

/// Not written for the other systems yet: nobody can then sign in, rather than without a check.
#[cfg(not(windows))]
mod rsa {
    pub fn verified(_: &[u8], _: &[u8], _: &[u8], _: &[u8]) -> bool {
        false
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex as Sync};

    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, Request, ResponseTemplate};

    use super::*;
    use crate::llm::{chat, http_client, list_models, Endpoint};
    use crate::model_params::ModelParams;
    use crate::providers::ProviderKind;

    /// What the server played by the tests answers, and what it was asked.
    #[derive(Default)]
    struct Play {
        nonce: String,
        challenge: String,
        subject: String,
        scopes: String,
        expires_in: u64,
        /// Refuses the next renewals with this.
        refuse: Option<&'static str>,
        /// Refuses the code.
        expired: bool,
        /// Signs with another key than the one it publishes.
        forged: bool,
        revoked: Vec<String>,
        /// Cancelled while the code is exchanged.
        stop: CancellationToken,
        stops: bool,
    }

    struct OpenAi {
        server: MockServer,
        play: Arc<Sync<Play>>,
        renewed: Arc<AtomicUsize>,
    }

    fn form(r: &Request) -> std::collections::HashMap<String, String> {
        let url = reqwest::Url::parse(&format!("http://x/?{}", String::from_utf8_lossy(&r.body))).unwrap();
        url.query_pairs().into_owned().collect()
    }

    async fn openai() -> OpenAi {
        // Not one that another test had: the vault is the same for all, and kept by address.
        let server = MockServer::builder().start().await;
        secrets::delete(&reference(&server.uri())).unwrap();
        let play = Arc::new(Sync::new(Play { subject: "me".into(), scopes: SCOPES.into(), expires_in: 3600, ..Default::default() }));
        let renewed = Arc::new(AtomicUsize::new(0));
        let issuer = format!("{}/auth", server.uri());
        let (n, e, sign) = rsa::new_key();
        let (_, _, forge) = rsa::new_key();
        let b64 = |b: &[u8]| BASE64_URL_SAFE_NO_PAD.encode(b);
        let published = json!({ "jwks_uri": format!("{issuer}/keys"), "revocation_endpoint": format!("{issuer}/revoke") });
        Mock::given(path("/auth/.well-known/openid-configuration")).respond_with(ResponseTemplate::new(200).set_body_json(published)).mount(&server).await;
        let keys = json!({ "keys": [{ "kty": "RSA", "kid": "k", "n": b64(&n), "e": b64(&e) }] });
        Mock::given(path("/auth/keys")).respond_with(ResponseTemplate::new(200).set_body_json(keys)).mount(&server).await;
        let (p, count) = (play.clone(), renewed.clone());
        let token = move |r: &Request| {
            let (f, p) = (form(r), p.lock().unwrap());
            assert_eq!((f["client_id"].as_str(), f["resource"].as_str()), ("oaiapp_1", API));
            if f["grant_type"] == "refresh_token" {
                let n = count.fetch_add(1, Ordering::SeqCst) + 1;
                if let Some(why) = p.refuse {
                    return ResponseTemplate::new(if why == "busy" { 503 } else { 400 }).set_body_json(json!({ "error": { "code": why } }));
                }
                // Each one is good once.
                assert_eq!(f["refresh_token"], if n == 1 { "r0".to_owned() } else { format!("r{}", n - 1) });
                return ResponseTemplate::new(200).set_delay(Duration::from_millis(100)).set_body_json(json!({
                    "access_token": format!("a{n}"), "refresh_token": format!("r{n}"), "expires_in": p.expires_in, "scope": p.scopes
                }));
            }
            assert_eq!((f["grant_type"].as_str(), f["code"].as_str()), ("authorization_code", "c"));
            if p.stops {
                p.stop.cancel();
            }
            if p.expired {
                return ResponseTemplate::new(400).set_body_json(json!({ "error": "invalid_grant" }));
            }
            assert_eq!(BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&f["code_verifier"])), p.challenge);
            let claims = json!({
                "iss": issuer, "aud": ["oaiapp_1"], "sub": p.subject, "exp": now() + 3600, "nonce": p.nonce, "email": "someone@example.com"
            });
            let signed = format!("{}.{}", b64(br#"{"alg":"RS256","kid":"k"}"#), b64(claims.to_string().as_bytes()));
            let hash = Sha256::digest(&signed);
            let id = format!("{signed}.{}", b64(&if p.forged { forge(&hash) } else { sign(&hash) }));
            ResponseTemplate::new(200).set_body_json(json!({
                "access_token": "a0", "refresh_token": "r0", "id_token": id, "expires_in": p.expires_in, "scope": p.scopes
            }))
        };
        Mock::given(method("POST")).and(path("/auth/api/accounts/oauth/token")).respond_with(token).mount(&server).await;
        let p = play.clone();
        let revoke = move |r: &Request| {
            p.lock().unwrap().revoked.push(form(r)["token"].clone());
            ResponseTemplate::new(200)
        };
        Mock::given(method("POST")).and(path("/auth/revoke")).respond_with(revoke).mount(&server).await;
        OpenAi { server, play, renewed }
    }

    impl OpenAi {
        fn base(&self) -> String {
            self.server.uri()
        }

        /// The browser: comes back with `answer`. Returns what Kryn asked too.
        async fn sign_in(&self, answer: &'static str) -> (Result<Account>, std::collections::HashMap<String, String>) {
            let asked = Arc::new(Sync::new(Default::default()));
            let stop = self.play.lock().unwrap().stop.clone();
            let (play, seen) = (self.play.clone(), asked.clone());
            let open = move |address: &str| {
                let url = reqwest::Url::parse(address).unwrap();
                assert_eq!(url.path(), "/auth/api/accounts/authorize");
                let q: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
                {
                    let mut p = play.lock().unwrap();
                    (p.nonce, p.challenge) = (q["nonce"].clone(), q["code_challenge"].clone());
                }
                let back = format!("{}?{answer}&state={}", q["redirect_uri"], q["state"]);
                *seen.lock().unwrap() = q;
                tokio::spawn(async move {
                    // Another path, or another attempt, is not the answer.
                    let elsewhere = back.replace("/auth/callback", "/callback");
                    assert_eq!(reqwest::get(elsewhere).await.unwrap().status(), 404);
                    reqwest::get(back).await.unwrap();
                });
                Ok(())
            };
            let r = sign_in(&http_client(), &self.base(), "ok", open, &stop).await;
            let asked = asked.lock().unwrap().clone();
            (r, asked)
        }

        async fn token(&self) -> Result<String> {
            token(&http_client(), &self.base()).await
        }
    }

    const NEW: &str = "code=c&client_id=oaiapp_1";

    #[tokio::test(flavor = "multi_thread")]
    async fn sign_in_then_out() {
        let o = openai().await;
        assert!(o.token().await.unwrap_err().to_string().contains("not signed in"));
        let (r, _) = o.sign_in("error=access_denied").await;
        assert_eq!(r.unwrap_err().to_string(), "The sign-in was refused: access_denied.");
        for incomplete in ["code=c", "code=c&client_id=dynamic_agent_client"] {
            assert!(o.sign_in(incomplete).await.0.unwrap_err().to_string().contains("did not register"));
        }
        assert!(o.sign_in("code=c&client_id=oaiapp_1&iss=https%3A%2F%2Fevil.test").await.0.is_err());

        let (r, first) = o.sign_in(NEW).await;
        let a = r.unwrap();
        assert_eq!(a, Account { signed_in: true, email: Some("someone@example.com".into()), plan: true, first: true });
        assert_eq!((first["client_id"].as_str(), first["agent_name_hint"].as_str(), first["scope"].as_str()), (NEW_CLIENT, "Kryn", SCOPES));
        assert!(first["redirect_uri"].starts_with("http://127.0.0.1:") && first["redirect_uri"].ends_with("/auth/callback"));
        let host = &first["ext_agent_host_id"];
        assert!(host.starts_with("urn:uuid:") && host.len() == 45 && host.as_bytes()[23] == b'4', "{host}");
        assert_eq!(o.token().await.unwrap(), "a0");

        assert!(sign_out(&http_client(), &o.base()).await.unwrap());
        assert_eq!(o.play.lock().unwrap().revoked, ["r0"]);
        assert!(!account(&o.base()).unwrap().signed_in);
        assert!(o.token().await.is_err());

        // Again: same client, same host, and the user is not told twice.
        let (r, again) = o.sign_in("code=c").await;
        assert!(!r.unwrap().first);
        assert_eq!((again["client_id"].as_str(), &again["ext_agent_host_id"]), ("oaiapp_1", host));
        assert_eq!(again["login_hint"], "someone@example.com");
        assert!(!again.contains_key("agent_name_hint"));

        // Another account does not take its place.
        o.play.lock().unwrap().subject = "someone else".into();
        assert!(o.sign_in("code=c").await.0.unwrap_err().to_string().contains("another ChatGPT account"));
        assert!(o.sign_in("code=c&client_id=oaiapp_2").await.0.is_err());
        assert_eq!(o.token().await.unwrap(), "a0");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_identity_that_is_not_signed_by_openai_is_refused() {
        let o = openai().await;
        o.play.lock().unwrap().forged = true;
        assert!(o.sign_in(NEW).await.0.unwrap_err().to_string().contains("could not be verified"));
        assert!(!account(&o.base()).unwrap().signed_in);
        assert_eq!(o.play.lock().unwrap().revoked, ["r0"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn after_a_refused_code_the_next_sign_in_keeps_the_client() {
        let o = openai().await;
        o.play.lock().unwrap().expired = true;
        assert!(o.sign_in(NEW).await.0.unwrap_err().to_string().contains("refused this sign-in"));
        assert!(!account(&o.base()).unwrap().signed_in);
        o.play.lock().unwrap().expired = false;
        let (r, again) = o.sign_in("code=c").await;
        assert!(r.unwrap().signed_in);
        assert_eq!(again["client_id"], "oaiapp_1");
        assert!(!again.contains_key("agent_name_hint"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_sign_in_cancelled_at_the_last_moment_leaves_no_token() {
        let o = openai().await;
        o.play.lock().unwrap().stops = true;
        assert_eq!(o.sign_in(NEW).await.0.unwrap_err().to_string(), "The sign-in was cancelled.");
        assert!(!account(&o.base()).unwrap().signed_in);
        assert_eq!(o.play.lock().unwrap().revoked, ["r0"]);
    }

    #[test]
    fn its_address_is_not_that_of_the_api_keys() {
        assert_ne!(ADDRESS, API);
        assert_eq!((api(ADDRESS), api("http://h")), (API, "http://h"));
        assert_eq!(origin(ADDRESS), origin(API));
        assert_eq!(of_reference(&reference(ADDRESS)), Some(API));
        assert!(!crate::llm::is_local(ADDRESS));
    }

    #[test]
    fn what_an_identity_must_say() {
        let (n, e, sign) = rsa::new_key();
        let b64 = |b: &[u8]| BASE64_URL_SAFE_NO_PAD.encode(b);
        let keys = json!({ "keys": [{ "kty": "RSA", "kid": "k", "n": b64(&n), "e": b64(&e) }] });
        let check = |head: &str, change: &dyn Fn(&mut Value)| {
            let mut c = json!({ "iss": "i", "aud": "c", "sub": "s", "exp": now() + 60, "nonce": "n" });
            change(&mut c);
            let signed = format!("{}.{}", b64(head.as_bytes()), b64(c.to_string().as_bytes()));
            claims(&format!("{signed}.{}", b64(&sign(&Sha256::digest(&signed)))), &keys, "i", "c", "n").is_some()
        };
        let good = r#"{"alg":"RS256","kid":"k"}"#;
        assert!(check(good, &|_| ()));
        assert!(check(good, &|c| c["aud"] = json!(["x", "c"])));
        for (k, v) in [("iss", json!("x")), ("aud", json!(["x"])), ("exp", json!(now() - 600)), ("nonce", json!("x")), ("sub", json!("")), ("sub", Value::Null)] {
            assert!(!check(good, &|c| c[k] = v.clone()), "{k}");
        }
        for head in [r#"{"alg":"none","kid":"k"}"#, r#"{"alg":"HS256","kid":"k"}"#, r#"{"alg":"RS256","kid":"other"}"#] {
            assert!(!check(head, &|_| ()), "{head}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_token_is_renewed_once_even_if_nobody_waits_for_it() {
        let o = openai().await;
        o.play.lock().unwrap().expires_in = 60;
        o.sign_in(NEW).await.0.unwrap();
        o.play.lock().unwrap().expires_in = 3600;
        // Stopped at once: the new tokens are stored all the same.
        let _ = tokio::time::timeout(Duration::from_millis(30), o.token()).await;
        let all = futures_util::future::join_all((0..5).map(|_| o.token())).await;
        assert!(all.into_iter().all(|t| t.unwrap() == "a1"));
        assert_eq!(o.renewed.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_sign_in_that_ended_is_forgotten_but_not_a_failure_of_the_moment() {
        let o = openai().await;
        o.play.lock().unwrap().expires_in = 60;
        o.sign_in(NEW).await.0.unwrap();
        o.play.lock().unwrap().refuse = Some("busy");
        assert!(o.token().await.unwrap_err().to_string().contains("try again"));
        assert!(account(&o.base()).unwrap().signed_in);
        o.play.lock().unwrap().refuse = Some("refresh_token_expired");
        assert!(o.token().await.unwrap_err().to_string().contains("has ended"));
        assert!(!account(&o.base()).unwrap().signed_in);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_the_plan_nothing_is_sent() {
        let o = openai().await;
        o.play.lock().unwrap().scopes = "openid email".into();
        let a = o.sign_in(NEW).await.0.unwrap();
        assert!(a.signed_in && !a.plan && !a.first);
        assert!(o.token().await.unwrap_err().to_string().contains("did not let Kryn"));
        // Then allowed: the page asks again, and the user is told.
        o.play.lock().unwrap().scopes = SCOPES.into();
        let (r, asked) = o.sign_in("code=c").await;
        assert!(r.unwrap().first);
        assert_eq!(asked["prompt"], "consent");
        // Not for what starts by itself.
        assert!(within(true, o.token()).await.is_err());
        assert_eq!(within(false, o.token()).await.unwrap(), "a0");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn models_and_answers_use_the_token() {
        let o = openai().await;
        o.sign_in(NEW).await.0.unwrap();
        let ep = Endpoint { kind: ProviderKind::Chatgpt, base_url: o.base(), api_key: None };
        let list = json!({ "models": [
            { "slug": "gpt-a", "display_name": "GPT A", "visibility": "list", "input_modalities": ["text", "image"], "context_window": 400000 },
            { "slug": "hidden", "display_name": "H", "visibility": "hide" },
            { "slug": "gpt-b", "display_name": "GPT B", "visibility": "list" }
        ]});
        Mock::given(path("/models")).and(header("authorization", "Bearer a0")).respond_with(ResponseTemplate::new(200).set_body_json(list)).mount(&o.server).await;
        let m = list_models(&http_client(), &ep).await.unwrap();
        let seen: Vec<_> = m.iter().map(|m| (m.id.as_str(), m.supports_vision, m.context_length, m.supports_tools)).collect();
        assert_eq!(seen, [("gpt-a", Some(true), Some(400000), Some(true)), ("gpt-b", None, None, Some(true))]);

        let call = json!({ "type": "function_call", "namespace": "kryn", "name": "read_file", "call_id": "c1", "arguments": "{\"path\":\"a\"}" });
        let events = [
            json!({ "type": "response.output_item.done", "item": call }),
            json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 3, "output_tokens": 2 } } }),
        ];
        let sse: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        Mock::given(path("/responses")).and(header("authorization", "Bearer a0"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream")).up_to_n_times(1).mount(&o.server).await;
        let ask = async || {
            let req = chat::ChatRequest {
                model: "gpt-a".into(),
                messages: vec![chat::ChatMessage::System("sys".into()), chat::ChatMessage::User("q".into())],
                params: ModelParams { max_tokens: Some(9), temperature: Some(1.0), top_p: Some(0.5), ..Default::default() },
                tools: vec![json!({ "type": "function", "function": { "name": "read_file", "description": "d", "parameters": { "type": "object" } } })],
            };
            chat::chat_stream(&http_client(), &ep, &req, &CancellationToken::new(), &mut |_| ()).await
        };
        let out = ask().await.unwrap();
        assert_eq!((out.tool_calls[0].name.as_str(), out.usage.prompt_tokens), ("read_file", Some(3)));
        let sent: Value = o.server.received_requests().await.unwrap().iter().find(|r| r.url.path() == "/responses").unwrap().body_json().unwrap();
        assert_eq!((&sent["store"], &sent["stream"], &sent["instructions"]), (&json!(false), &json!(true), &json!("sys")));
        assert_eq!((&sent["tools"][0]["type"], &sent["tools"][0]["name"], &sent["tools"][0]["tools"][0]["name"]), (&json!("namespace"), &json!("kryn"), &json!("read_file")));
        assert!(["temperature", "top_p", "max_output_tokens"].iter().all(|k| sent.get(k).is_none()));

        // A limit is told at once: waiting a moment would change nothing.
        let limit = json!({ "error": { "code": "subscription_sharing_usage_limit_exceeded", "message": "m" } });
        Mock::given(path("/responses")).respond_with(ResponseTemplate::new(429).set_body_json(limit)).mount(&o.server).await;
        let e = ask().await.unwrap_err();
        assert!(matches!(&e, CoreError::Provider(m) if m.starts_with("Usage limit reached")), "{e:?}");
    }

    #[test]
    fn calls_of_another_model_join_the_group() {
        let b = adapt(json!({ "input": [{ "role": "user" }, { "type": "function_call", "name": "a" }, { "type": "function_call", "name": "b", "namespace": "own" }] }));
        assert_eq!(b, json!({ "input": [{ "role": "user" }, { "type": "function_call", "name": "a", "namespace": "kryn" }, { "type": "function_call", "name": "b", "namespace": "own" }] }));
    }
}
