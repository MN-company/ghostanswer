//! ChatGPT on the web, connected straight to Ghost's MCP: no tunnel and no service of its own.
//! ChatGPT accepts only OAuth here, so Ghost is its own small authorization server for one
//! client and one owner. The yes is given in the dashboard, inside the owner's session, never
//! on a second password page. Only digests are kept, and a new password closes everything.
//! What ChatGPT expects: https://developers.openai.com/plugins/build/auth
use crate::{App, plugins, store::Store};
use anyhow::{Context, Result, ensure};
use axum::{Json, Router, body::Bytes, extract::{DefaultBodyLimit, RawQuery, State}, http::{HeaderValue, StatusCode, header}, response::{IntoResponse, Response}, routing::{get, post}};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::{Arc, Mutex}};
use subtle::ConstantTimeEq;

/// `{since, epoch, tokens: [{digest, kind, until}]}`: one link at a time.
const SETTING: &str = "chatgpt";
const CODE_SECS: i64 = 300;
const ACCESS_SECS: i64 = 3600;
/// Counted from the last use: after three silent months ChatGPT asks again.
const REFRESH_SECS: i64 = 90 * 24 * 3600;
/// A used refresh token still works this long: the answer may get lost, or two requests may meet.
const LATE_SECS: i64 = 120;

struct Code { digest: String, client: String, redirect: String, challenge: String, until: i64 }
static CODE: Mutex<Option<Code>> = Mutex::new(None);
static TOKENS: Mutex<()> = Mutex::new(());

fn now() -> i64 { chrono::Utc::now().timestamp() }
fn digest(s: &str) -> String { format!("{:x}", Sha256::digest(s.as_bytes())) }
fn secret() -> String { URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>()) }
fn same(a: &str, b: &str) -> bool { bool::from(a.as_bytes().ct_eq(b.as_bytes())) }
/// The dashboard's address answers for Ghost too, and stays the same if the server moves.
fn base() -> Option<String> { Some(crate::bark::root().trim_end_matches('/').to_owned()).filter(|b| b.starts_with("https://")) }
pub fn address() -> Option<String> { base().map(|b| format!("{b}/mcp")) }
/// Sent with every refusal: it tells ChatGPT where to ask for access.
pub fn challenge() -> Option<HeaderValue> {
    HeaderValue::from_str(&format!("Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"", base()?)).ok()
}
pub fn may_act(st: &Store) -> bool { plugins::setting(st, "chatgpt", "act") == "full" }

// ---- the request ----

/// A parameter given twice is refused: two readers could each believe a different one.
fn fields(raw: &str) -> Result<HashMap<String, String>> {
    ensure!(raw.len() <= 8192, "too long");
    let mut out = HashMap::new();
    for (k, v) in reqwest::Url::parse(&format!("https://form.invalid/?{raw}"))?.query_pairs() { ensure!(out.insert(k.into_owned(), v.into_owned()).is_none(), "repeated parameter"); }
    Ok(out)
}
fn between<'a>(v: &'a str, start: &str, end: &str) -> Option<&'a str> {
    v.strip_prefix(start)?.strip_suffix(end).filter(|id| !id.is_empty() && id.len() <= 200 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}
/// The addresses OpenAI publishes for ChatGPT: a code can go nowhere else.
fn is_chatgpt(client: &str) -> bool { client == "https://chatgpt.com/oauth/client.json" || between(client, "https://chatgpt.com/oauth/", "/client.json").is_some() }
fn goes_to_chatgpt(redirect: &str) -> bool { redirect == "https://chatgpt.com/connector_platform_oauth_redirect" || between(redirect, "https://chatgpt.com/connector/oauth/", "").is_some() }

#[derive(Debug)]
struct Ask { client: String, redirect: String, challenge: String, state: Option<String> }
fn ask(raw: &str, address: &str) -> Result<Ask> {
    let mut q = fields(raw)?;
    ensure!(q.get("response_type").is_some_and(|v| v == "code") && q.get("code_challenge_method").is_some_and(|v| v == "S256"), "unsupported request");
    ensure!(q.get("resource").is_none_or(|v| v == address), "another resource");
    let mut take = |k: &str| q.remove(k).with_context(|| format!("{k} missing"));
    let a = Ask { client: take("client_id")?, redirect: take("redirect_uri")?, challenge: take("code_challenge")?, state: take("state").ok() };
    ensure!(is_chatgpt(&a.client) && goes_to_chatgpt(&a.redirect), "not ChatGPT");
    ensure!(a.challenge.len() == 43 && URL_SAFE_NO_PAD.decode(&a.challenge).is_ok(), "invalid challenge");
    Ok(a)
}
/// Only checks and hands over to the dashboard, which knows the owner.
async fn authorize(RawQuery(q): RawQuery) -> Response {
    let q = q.unwrap_or_default();
    let to = address().context("no address").and_then(|a| ask(&q, &a)).and_then(|_| Ok(HeaderValue::from_str(&format!("{}#chatgpt={q}", crate::bark::root()))?));
    match to {
        Ok(to) => (StatusCode::FOUND, [(header::LOCATION, to), (header::CACHE_CONTROL, HeaderValue::from_static("no-store"))]).into_response(),
        Err(_) => (StatusCode::BAD_REQUEST, "Questa richiesta non arriva da ChatGPT oppure è incompleta. Riprova da ChatGPT.").into_response(),
    }
}
/// The owner's answer, from the dashboard. Returns where the browser goes next.
pub fn answer(st: &Store, a: &Value) -> Result<Value> {
    let (base, address) = base().zip(address()).context("dashboard address missing")?;
    let asked = ask(a["request"].as_str().context("request missing")?, &address)?;
    let allow = a["allow"].as_bool().context("answer missing")?;
    ensure!(crate::dashboard::owner_epoch(st)?.is_some(), "owner account required");
    let mut to = reqwest::Url::parse(&asked.redirect)?;
    if allow {
        let code = secret();
        to.query_pairs_mut().append_pair("code", &code);
        *CODE.lock().map_err(|_| anyhow::anyhow!("code unavailable"))? = Some(Code { digest: digest(&code), client: asked.client, redirect: asked.redirect, challenge: asked.challenge, until: now() + CODE_SECS });
    } else { to.query_pairs_mut().append_pair("error", "access_denied"); }
    if let Some(s) = &asked.state { to.query_pairs_mut().append_pair("state", s); }
    to.query_pairs_mut().append_pair("iss", &base);
    Ok(json!({"to":to.as_str()}))
}

// ---- the tokens ----

fn redeem(q: &HashMap<String, String>, at: i64) -> Option<()> {
    let given = digest(q.get("code")?);
    let mut slot = CODE.lock().ok()?;
    if !slot.as_ref().is_some_and(|c| same(&c.digest, &given)) { return None }
    // From here the code is spent, whatever else is wrong.
    let c = slot.take()?;
    let verifier = q.get("code_verifier").filter(|v| (43..=128).contains(&v.len()))?;
    (at < c.until && q.get("client_id") == Some(&c.client) && q.get("redirect_uri") == Some(&c.redirect)
        && same(&URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())), &c.challenge)).then_some(())
}
fn live(saved: &Value, epoch: &str, at: i64) -> Vec<Value> {
    if saved["epoch"] != epoch { return vec![] }
    saved["tokens"].as_array().into_iter().flatten().filter(|t| t["until"].as_i64().is_some_and(|u| u > at)).cloned().collect()
}
fn holds(t: &Value, kind: &str, given: &str) -> bool { t["kind"] == kind && t["digest"].as_str().is_some_and(|d| same(d, given)) }
/// `None` is a refusal; an error is Ghost's own trouble and ChatGPT may try again.
fn exchange(st: &Store, raw: &[u8], address: &str, at: i64) -> Result<Option<Value>> {
    let Ok(q) = std::str::from_utf8(raw).map_err(anyhow::Error::from).and_then(fields) else { return Ok(None) };
    if q.get("resource").is_some_and(|r| r != address) || !q.get("client_id").is_some_and(|c| is_chatgpt(c)) { return Ok(None) }
    let Some(epoch) = crate::dashboard::owner_epoch(st)? else { return Ok(None) };
    let _one = TOKENS.lock().map_err(|_| anyhow::anyhow!("tokens unavailable"))?;
    let saved = st.dash_setting(SETTING)?;
    let (since, mut tokens) = match q.get("grant_type").map(String::as_str) {
        // A new link takes the place of the one before.
        Some("authorization_code") => { if redeem(&q, at).is_none() { return Ok(None) } (json!(at), vec![]) }
        Some("refresh_token") => {
            let given = digest(q.get("refresh_token").map_or("", String::as_str));
            let mut tokens = live(&saved, &epoch, at);
            let Some(used) = tokens.iter_mut().find(|t| holds(t, "refresh", &given)) else { return Ok(None) };
            used["until"] = json!(used["until"].as_i64().unwrap_or(0).min(at + LATE_SECS));
            (saved["since"].clone(), tokens)
        }
        _ => return Ok(None),
    };
    let (access, refresh) = (secret(), secret());
    tokens.push(json!({"digest":digest(&access),"kind":"access","until":at + ACCESS_SECS}));
    tokens.push(json!({"digest":digest(&refresh),"kind":"refresh","until":at + REFRESH_SECS}));
    st.dash_save(SETTING, &json!({"since":since,"epoch":epoch,"tokens":tokens}))?;
    Ok(Some(json!({"access_token":access,"token_type":"Bearer","expires_in":ACCESS_SECS,"refresh_token":refresh})))
}
async fn token(State(s): State<Arc<App>>, body: Bytes) -> Response {
    let done = tokio::task::spawn_blocking(move || exchange(&s.store, &body, &address().context("no address")?, now())).await;
    let (status, v) = match done {
        Ok(Ok(Some(v))) => (StatusCode::OK, v),
        Ok(Ok(None)) => (StatusCode::BAD_REQUEST, json!({"error":"invalid_grant"})),
        _ => (StatusCode::SERVICE_UNAVAILABLE, json!({"error":"temporarily_unavailable"})),
    };
    (status, [(header::CACHE_CONTROL, "no-store")], Json(v)).into_response()
}
fn linked(st: &Store, at: i64) -> Result<(Value, Vec<Value>)> {
    let saved = st.dash_setting(SETTING)?;
    if saved.is_null() { return Ok((saved, vec![])) }
    let tokens = crate::dashboard::owner_epoch(st)?.map_or_else(Vec::new, |e| live(&saved, &e, at));
    Ok((saved["since"].clone(), tokens))
}
/// Whether this token opens the MCP now.
pub fn opens(st: &Store, token: &str) -> bool { let given = digest(token); linked(st, now()).is_ok_and(|(_, t)| t.iter().any(|t| holds(t, "access", &given))) }
pub fn status(st: &Store) -> Result<Value> {
    let (since, tokens) = linked(st, now())?;
    let on = tokens.iter().any(|t| t["kind"] == "refresh");
    Ok(json!({"linked":on,"since":if on { json!(since.as_i64().and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|t| t.to_rfc3339())) } else { Value::Null },"address":address()}))
}
pub fn forget(st: &Store, a: &Value) -> Result<Value> {
    ensure!(a["confirmed"] == true, "confirmation required");
    let _one = TOKENS.lock().map_err(|_| anyhow::anyhow!("tokens unavailable"))?;
    *CODE.lock().map_err(|_| anyhow::anyhow!("code unavailable"))? = None;
    st.dash_save(SETTING, &Value::Null)?;
    status(st)
}

// ---- how ChatGPT finds all this ----

async fn resource() -> Response {
    let Some((base, address)) = base().zip(address()) else { return StatusCode::NOT_FOUND.into_response() };
    Json(json!({"resource":address,"resource_name":"GhostAnswer","authorization_servers":[base],"bearer_methods_supported":["header"]})).into_response()
}
async fn server() -> Response {
    let Some(b) = base() else { return StatusCode::NOT_FOUND.into_response() };
    Json(json!({"issuer":b,"authorization_endpoint":format!("{b}/oauth/chatgpt"),"token_endpoint":format!("{b}/oauth/chatgpt/token"),
        "authorization_response_iss_parameter_supported":true,"client_id_metadata_document_supported":true,
        "response_types_supported":["code"],"grant_types_supported":["authorization_code","refresh_token"],
        "token_endpoint_auth_methods_supported":["none"],"code_challenge_methods_supported":["S256"]})).into_response()
}
pub fn routes(s: Arc<App>) -> Router {
    Router::new().route("/.well-known/oauth-protected-resource", get(resource)).route("/.well-known/oauth-protected-resource/mcp", get(resource))
        .route("/.well-known/oauth-authorization-server", get(server))
        .route("/oauth/chatgpt", get(authorize)).route("/oauth/chatgpt/token", post(token))
        .layer(DefaultBodyLimit::max(8192)).with_state(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    const ADDRESS: &str = "https://ghost.example.test/mcp";
    const VERIFIER: &str = "fixture-verifier-fixture-verifier-fixture-verifier";
    const CLIENT: &str = "https://chatgpt.com/oauth/client.json";
    const BACK: &str = "https://chatgpt.com/connector_platform_oauth_redirect";
    fn request(change: &[(&str, &str)]) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()));
        let mut q = vec![("response_type", "code"), ("client_id", CLIENT), ("redirect_uri", BACK), ("code_challenge", &challenge), ("code_challenge_method", "S256"), ("resource", ADDRESS), ("state", "a b&c")];
        for (k, v) in change { q.retain(|(x, _)| x != k); if !v.is_empty() { q.push((k, v)) } }
        reqwest::Url::parse_with_params("https://x.test/", q).unwrap().query().unwrap().to_owned()
    }
    #[test]
    fn only_chatgpt_may_ask_and_only_its_own_address_gets_the_code() {
        assert_eq!(ask(&request(&[]), ADDRESS).unwrap().state.as_deref(), Some("a b&c"));
        assert!(ask(&request(&[("client_id", "https://chatgpt.com/oauth/abc-1/client.json"), ("redirect_uri", "https://chatgpt.com/connector/oauth/abc-1"), ("resource", ""), ("state", "")]), ADDRESS).is_ok());
        for bad in [("client_id", "https://chatgpt.com.evil.test/oauth/client.json"), ("client_id", "https://chatgpt.com/oauth/../x/client.json"), ("client_id", ""),
            ("redirect_uri", "https://evil.test/"), ("redirect_uri", "https://chatgpt.com/connector/oauth/a/b"), ("redirect_uri", "https://chatgpt.com/connector/oauth/a?next=x"), ("redirect_uri", "https://chatgpt.com/connector/oauth/"),
            ("response_type", "token"), ("code_challenge_method", "plain"), ("code_challenge_method", ""), ("code_challenge", "short"), ("resource", "https://other.test/mcp")] {
            assert!(ask(&request(&[bad]), ADDRESS).is_err(), "{bad:?}");
        }
        assert!(ask(&format!("{}&redirect_uri=https://evil.test/", request(&[])), ADDRESS).is_err());
    }
    #[test]
    fn tokens_turn_over_and_end_with_the_password() {
        let st = Store::open(std::path::Path::new(":memory:")).unwrap();
        let form = |q: &[(&str, &str)]| reqwest::Url::parse_with_params("https://x.test/", q).unwrap().query().unwrap().as_bytes().to_vec();
        let first = |code: &str, verifier: &str| form(&[("grant_type", "authorization_code"), ("client_id", CLIENT), ("redirect_uri", BACK), ("code", code), ("code_verifier", verifier), ("resource", ADDRESS)]);
        let again = |t: &str| form(&[("grant_type", "refresh_token"), ("client_id", CLIENT), ("refresh_token", t)]);
        let grant = |at: i64| { *CODE.lock().unwrap() = Some(Code { digest: digest("the-code"), client: CLIENT.into(), redirect: BACK.into(), challenge: URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes())), until: at + CODE_SECS }) };
        let t0 = now();
        grant(t0);
        assert!(exchange(&st, &first("the-code", VERIFIER), ADDRESS, t0).unwrap().is_none(), "no owner, no link");
        crate::dashboard::fixture_owner(&st, "1234");
        assert!(exchange(&st, &first("another", VERIFIER), ADDRESS, t0).unwrap().is_none());
        // A wrong verifier spends the code.
        assert!(exchange(&st, &first("the-code", &"x".repeat(50)), ADDRESS, t0).unwrap().is_none());
        assert!(exchange(&st, &first("the-code", VERIFIER), ADDRESS, t0).unwrap().is_none());
        grant(t0 - CODE_SECS);
        assert!(exchange(&st, &first("the-code", VERIFIER), ADDRESS, t0).unwrap().is_none(), "too late");
        grant(t0);
        let a = exchange(&st, &first("the-code", VERIFIER), ADDRESS, t0).unwrap().unwrap();
        assert!(exchange(&st, &first("the-code", VERIFIER), ADDRESS, t0).unwrap().is_none(), "used twice");
        let text = |v: &Value, k: &str| v[k].as_str().unwrap().to_owned();
        assert!(opens(&st, &text(&a, "access_token")) && !opens(&st, &text(&a, "refresh_token")) && !opens(&st, ""));
        assert!(!st.dash_setting(SETTING).unwrap().to_string().contains(&text(&a, "access_token")));
        // The turn-over: the old one is good for a moment, then only the new one is.
        let refresh = text(&a, "refresh_token");
        assert!(exchange(&st, &again(&text(&a, "access_token")), ADDRESS, t0).unwrap().is_none());
        let b = exchange(&st, &again(&refresh), ADDRESS, t0 + 10).unwrap().unwrap();
        assert!(exchange(&st, &again(&refresh), ADDRESS, t0 + 20).unwrap().is_some());
        assert!(exchange(&st, &again(&refresh), ADDRESS, t0 + 10 + LATE_SECS).unwrap().is_none());
        assert!(exchange(&st, &again(&text(&b, "refresh_token")), ADDRESS, t0 + 10 + REFRESH_SECS).unwrap().is_none());
        assert!(live(&st.dash_setting(SETTING).unwrap(), &crate::dashboard::owner_epoch(&st).unwrap().unwrap(), t0 + 20 + ACCESS_SECS).iter().all(|t| t["kind"] == "refresh"));
        assert_eq!(status(&st).unwrap()["linked"], true);
        crate::dashboard::fixture_owner(&st, "5678");
        assert!(!opens(&st, &text(&b, "access_token")) && status(&st).unwrap()["linked"] == false);
        assert!(exchange(&st, &again(&text(&b, "refresh_token")), ADDRESS, t0 + 30).unwrap().is_none());
    }
}
