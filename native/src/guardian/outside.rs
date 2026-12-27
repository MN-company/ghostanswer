//! The outside check runs on Vercel and must reach the owner's phone when this server
//! cannot. It asks for the Bark key while Ghost is well, with the identity token Vercel
//! signs for each of its functions, so nobody has to copy the key into a second place.
//! Off unless `GHOSTANSWER_OUTSIDE_PROJECT` and `GHOSTANSWER_OUTSIDE_ISSUER` name the owner's own project.
use anyhow::{Context, ensure};
use axum::{http::{HeaderMap, StatusCode, header}, response::{IntoResponse, Response}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde_json::{Value, json};
use std::{sync::OnceLock, time::{Duration, Instant}};
use tokio::sync::Mutex;

/// Vercel signs as this, or as this followed by the team's name.
const VERCEL: &str = "https://oidc.vercel.com";
const SKEW: i64 = 60;

/// The dashboard's project and its team's issuer. The project id is public and unique
/// across Vercel, unlike its name, so it alone tells the caller apart.
struct Caller { project: String, issuer: String }
impl Caller {
    /// None, and so nobody is answered, when a value is missing or the issuer is not Vercel.
    fn new(project: &str, issuer: &str) -> Option<Self> {
        let (project, issuer) = (project.trim(), issuer.trim());
        let vercel = issuer.strip_prefix(VERCEL).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        (!project.is_empty() && vercel).then(|| Self { project: project.into(), issuer: issuer.into() })
    }
    fn from_env() -> Option<Self> {
        Self::new(&crate::config::renamed("GHOSTANSWER_OUTSIDE_PROJECT")?, &crate::config::renamed("GHOSTANSWER_OUTSIDE_ISSUER")?)
    }
}
struct Token<'a> { signed: &'a str, signature: Vec<u8>, kid: String, issuer: &'a str }

/// Only what this one project's production may present. Nothing here is trusted until
/// the signature is checked: it just keeps strangers from causing any work.
fn read<'a>(raw: &'a str, now: i64, caller: &'a Caller) -> anyhow::Result<Token<'a>> {
    ensure!(raw.len() <= 8192, "too long");
    let (signed, signature) = raw.rsplit_once('.').context("not a token")?;
    let (head, body) = signed.split_once('.').context("not a token")?;
    let part = |s: &str| -> anyhow::Result<Value> { Ok(serde_json::from_slice(&B64.decode(s)?)?) };
    let (head, body) = (part(head)?, part(body)?);
    ensure!(head["alg"] == "RS256", "unexpected algorithm");
    ensure!(body["project_id"] == caller.project.as_str() && body["environment"] == "production", "another caller");
    let issuer = [caller.issuer.as_str(), VERCEL].into_iter().find(|i| body["iss"] == *i).context("another issuer")?;
    ensure!(body["exp"].as_i64().is_some_and(|t| t > now - SKEW) && body["nbf"].as_i64().is_none_or(|t| t < now + SKEW), "expired");
    Ok(Token { signed, signature: B64.decode(signature)?, kid: head["kid"].as_str().context("missing key id")?.into(), issuer })
}
fn verify(t: &Token<'_>, keys: &Value) -> anyhow::Result<()> {
    let key = keys["keys"].as_array().and_then(|k| k.iter().find(|k| k["kid"] == t.kid.as_str() && k["kty"] == "RSA")).context("unknown key")?;
    let number = |f: &str| -> anyhow::Result<Vec<u8>> { Ok(B64.decode(key[f].as_str().context("malformed key")?)?) };
    ring::signature::RsaPublicKeyComponents { n: number("n")?, e: number("e")? }
        .verify(&ring::signature::RSA_PKCS1_2048_8192_SHA256, t.signed.as_bytes(), &t.signature).map_err(|_| anyhow::anyhow!("bad signature"))
}
/// Vercel's public keys, asked for at most once a minute.
async fn keys(issuer: &str, kid: &str) -> anyhow::Result<Value> {
    static SEEN: OnceLock<Mutex<Option<(Instant, String, Value)>>> = OnceLock::new();
    let mut seen = SEEN.get_or_init(Default::default).lock().await;
    if let Some((at, from, v)) = seen.as_ref() {
        let known = from == issuer && v["keys"].as_array().is_some_and(|k| k.iter().any(|k| k["kid"] == kid));
        if (known && at.elapsed() < Duration::from_secs(3600)) || at.elapsed() < Duration::from_secs(60) { return Ok(v.clone()) }
    }
    let v = async {
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(8)).build()?;
        client.get(format!("{issuer}/.well-known/jwks")).send().await?.error_for_status()?.json::<Value>().await
    }.await;
    // A failed request counts too: the next one waits its minute.
    *seen = Some((Instant::now(), issuer.into(), v.as_ref().cloned().unwrap_or(Value::Null)));
    Ok(v?)
}
async fn allowed(raw: &str, caller: Option<Caller>) -> anyhow::Result<()> {
    let caller = caller.context("not configured")?;
    let t = read(raw, chrono::Utc::now().timestamp(), &caller)?;
    verify(&t, &keys(t.issuer, &t.kid).await?)
}
pub(crate) async fn bark_key(headers: HeaderMap) -> Response {
    let raw = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    if allowed(raw, Caller::from_env()).await.is_err() { return StatusCode::UNAUTHORIZED.into_response() }
    match crate::bark::key() {
        Some(k) => ([(header::CACHE_CONTROL, "no-store")], axum::Json(json!({"device_key":k}))).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_800_000_000;
    const ISSUER: &str = "https://oidc.vercel.com/fixture";
    // Made with a throwaway key only for these tests: FIXTURE. The signature covers exactly
    // HEAD and BODY; the token is put together here, so no file holds a complete one.
    const HEAD: &str = r#"{"alg":"RS256","kid":"fixture"}"#;
    const BODY: &str = r#"{"iss":"https://oidc.vercel.com/fixture","project_id":"prj_fixture","environment":"production","exp":1800000600,"nbf":1799999995}"#;
    const KEYS: &str = include_str!("outside_fixture_keys.json");
    const SIGNATURE: &str = include_str!("outside_fixture_signature.txt");
    fn caller() -> Caller { Caller::new("prj_fixture", ISSUER).unwrap() }
    fn forged(body: Value) -> String { format!("{}.{}.{}", B64.encode(json!({"alg":"RS256","kid":"fixture"}).to_string()), B64.encode(body.to_string()), B64.encode("x")) }
    fn claims() -> Value { json!({"iss":ISSUER,"project_id":"prj_fixture","environment":"production","exp":NOW + 600,"nbf":NOW - 5}) }

    #[test]
    fn a_token_signed_by_vercel_passes_and_a_touched_one_does_not() {
        let keys: Value = serde_json::from_str(KEYS).unwrap();
        let caller = caller();
        let signed = format!("{}.{}.{}", B64.encode(HEAD), B64.encode(BODY), SIGNATURE.trim());
        let t = read(&signed, NOW, &caller).unwrap();
        verify(&t, &keys).unwrap();
        assert!(verify(&t, &json!({"keys":[]})).is_err());
        // Right words, no right signature.
        let raw = forged(claims());
        assert!(verify(&read(&raw, NOW, &caller).unwrap(), &keys).is_err());
    }
    #[test]
    fn only_this_project_in_production_and_only_now() {
        let caller = caller();
        assert!(read(&forged(claims()), NOW, &caller).is_ok());
        for (field, value) in [("project_id", json!("prj_other")), ("environment", json!("preview")), ("iss", json!("https://oidc.vercel.com/other")), ("iss", json!("https://example.invalid")), ("exp", json!(NOW - 3600)), ("nbf", json!(NOW + 3600)), ("exp", Value::Null)] {
            let mut c = claims(); c[field] = value;
            assert!(read(&forged(c), NOW, &caller).is_err(), "{field}");
        }
        for raw in ["", "a.b", "a.b.c"] { assert!(read(raw, NOW, &caller).is_err()); }
        let none = format!("{}.{}.", B64.encode(json!({"alg":"none","kid":"fixture"}).to_string()), B64.encode(claims().to_string()));
        assert!(read(&none, NOW, &caller).is_err());
    }
    #[test]
    fn the_shared_issuer_passes_only_for_the_right_project() {
        let mut c = claims(); c["iss"] = json!(VERCEL);
        assert_eq!(read(&forged(c.clone()), NOW, &caller()).unwrap().issuer, VERCEL);
        c["project_id"] = json!("prj_other");
        assert!(read(&forged(c), NOW, &caller()).is_err());
    }
    #[tokio::test]
    async fn without_a_project_and_a_vercel_issuer_it_is_off() {
        for (project, issuer) in [("", ""), ("prj_fixture", ""), ("prj_fixture", " "), ("", ISSUER), (" ", ISSUER), ("prj_fixture", "https://example.invalid"), ("prj_fixture", "https://oidc.vercel.com.example.invalid"), ("prj_fixture", "http://oidc.vercel.com/fixture")] {
            assert!(Caller::new(project, issuer).is_none(), "{project:?} {issuer:?}");
        }
        assert!(Caller::new("prj_fixture", VERCEL).is_some());
        // Refused before the token is read, so before any request to Vercel.
        assert_eq!(allowed(&forged(claims()), None).await.unwrap_err().to_string(), "not configured");
    }
    #[tokio::test]
    async fn a_stranger_gets_nothing() {
        assert_eq!(bark_key(HeaderMap::new()).await.status(), StatusCode::UNAUTHORIZED);
    }
}
