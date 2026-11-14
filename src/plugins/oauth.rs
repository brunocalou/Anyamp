//! OAuth 2 with PKCE, for providers the user signs in to. The desktops open
//! the consent page in the browser and catch the redirect on a loopback port
//! (`http://127.0.0.1:43821/callback`); the web leaves for the consent page
//! and finishes when the provider sends the user back to the app's address.
//! Tokens are one secret per plugin ([`crate::secrets`]).

use base64::Engine as _;
use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::Digest;

use super::http;
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_imports))]
use crate::persist;
use crate::secrets;

/// The loopback port of the desktops' redirect.
#[cfg(not(target_arch = "wasm32"))]
pub const PORT: u16 = 43821;

/// What a provider's OAuth needs.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub plugin: String,
    pub authorize_url: String,
    pub token_url: String,
    pub client_id: String,
    pub scopes: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_at_ms: u64,
}

/// A sign-in under way on the web, kept across the page's reload.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pending {
    config: Config,
    verifier: String,
    state: String,
    redirect: String,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const PENDING: &str = "anyamp.oauth.pending";

fn now_ms() -> u64 {
    nsh_core::time::unix_ms() as u64
}

fn random_url_safe(bytes: usize) -> String {
    let mut buf = vec![0_u8; bytes];
    let _ = getrandom::getrandom(&mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

fn challenge(verifier: &str) -> String {
    let digest = sha2::Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

/// Where the provider sends the user back: the loopback on the desktops,
/// the app's own page on the web.
pub fn redirect_uri() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        crate::web::origin()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        format!("http://127.0.0.1:{PORT}/callback")
    }
}

fn authorize_url(config: &Config, redirect: &str, state: &str, verifier: &str) -> String {
    format!(
        "{}?{}",
        config.authorize_url,
        http::form(&[
            ("client_id", &config.client_id),
            ("response_type", "code"),
            ("redirect_uri", redirect),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge(verifier)),
            ("state", state),
            ("scope", &config.scopes),
        ])
    )
}

fn secret(plugin: &str) -> String {
    format!("{plugin}.oauth")
}

async fn save(plugin: &str, value: &serde_json::Value, previous_refresh: Option<String>) -> Result<(), String> {
    let access_token = http::str_at(value, "/access_token");
    if access_token.is_empty() {
        return Err("the provider gave no access token".into());
    }
    let expires_in = value.get("expires_in").and_then(serde_json::Value::as_u64).unwrap_or(3600);
    let refresh = value
        .get("refresh_token")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .or(previous_refresh);
    let tokens = Tokens {
        access_token,
        refresh_token: refresh,
        expires_at_ms: now_ms() + expires_in.saturating_sub(60) * 1000,
    };
    let raw = serde_json::to_string(&tokens).map_err(|e| e.to_string())?;
    secrets::set(&secret(plugin), &raw).await
}

async fn exchange(config: &Config, code: &str, verifier: &str, redirect: &str) -> Result<(), String> {
    let body = http::form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect),
        ("client_id", &config.client_id),
        ("code_verifier", verifier),
    ]);
    let request = HttpRequest::post(&config.token_url, body)
        .header("Content-Type", "application/x-www-form-urlencoded");
    let value = http::json(request).await?;
    save(&config.plugin, &value, None).await
}

/// Signs in: the consent page, then the tokens.
pub async fn sign_in(config: Config) -> Result<(), String> {
    if config.client_id.trim().is_empty() {
        return Err(t!("plugins.need_client_id"));
    }
    let verifier = random_url_safe(48);
    let state = random_url_safe(16);
    let redirect = redirect_uri();
    let url = authorize_url(&config, &redirect, &state, &verifier);
    #[cfg(target_arch = "wasm32")]
    {
        persist::save(PENDING, &Pending { config, verifier, state, redirect });
        crate::web::go(&url);
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let listening = blocking(|| std::net::TcpListener::bind(("127.0.0.1", PORT)))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("port {PORT}: {e}"))?;
        if !open_url(url).await {
            return Err(t!("plugins.browser_failed"));
        }
        let expected = state.clone();
        let code = blocking(move || loopback::wait(listening, &expected))
            .await
            .map_err(|e| e.to_string())??;
        exchange(&config, &code, &verifier, &redirect).await
    }
}

/// On the web, finishes a sign-in the provider sent the user back from.
pub async fn finish_redirect() {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(pending) = persist::load::<Pending>(PENDING) else { return };
        let href = crate::web::href();
        let query = href.split_once('?').map(|(_, q)| q).unwrap_or_default();
        let params: std::collections::HashMap<String, String> = query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| (k.to_owned(), urlencoding::decode(v).map(|s| s.into_owned()).unwrap_or_default()))
            .collect();
        persist::remove(PENDING);
        crate::web::replace_url(&pending.redirect);
        if params.get("state") != Some(&pending.state) {
            return;
        }
        let Some(code) = params.get("code") else {
            crate::ui::toast::error(t!("plugins.sign_in_cancelled"));
            return;
        };
        let plugin = pending.config.plugin.clone();
        match exchange(&pending.config, code, &pending.verifier, &pending.redirect).await {
            Ok(()) => {
                super::set_signed_in(&plugin, true, None);
                crate::ui::toast::success(t!("plugins.signed_in"));
            }
            Err(e) => crate::ui::toast::error(e),
        }
    }
}

/// Whether plugin `plugin` has tokens.
pub async fn has_token(plugin: &str) -> bool {
    secrets::get(&secret(plugin)).await.is_some()
}

/// A valid access token, refreshed when it expired.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub async fn access_token(config: &Config) -> Result<String, String> {
    let raw = secrets::get(&secret(&config.plugin)).await.ok_or_else(|| t!("plugins.not_signed_in"))?;
    let tokens: Tokens = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    if tokens.expires_at_ms > now_ms() {
        return Ok(tokens.access_token);
    }
    let refresh = tokens.refresh_token.clone().ok_or_else(|| t!("plugins.not_signed_in"))?;
    let body = http::form(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", &refresh),
        ("client_id", &config.client_id),
    ]);
    let request = HttpRequest::post(&config.token_url, body)
        .header("Content-Type", "application/x-www-form-urlencoded");
    let value = http::json(request).await?;
    save(&config.plugin, &value, Some(refresh)).await?;
    Ok(http::str_at(&value, "/access_token"))
}

/// Forgets plugin `plugin`'s tokens.
pub async fn forget(plugin: &str) {
    let _ = secrets::delete(&secret(plugin)).await;
    super::set_signed_in(plugin, false, None);
}

#[cfg(not(target_arch = "wasm32"))]
mod loopback {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };

    const PAGE: &str = "<!doctype html><meta charset=utf-8><title>Anyamp</title>\
        <body style=\"font:16px -apple-system,system-ui,sans-serif;background:#0a0a0f;color:#f4f2fa;\
        display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center\">\
        <div style=\"font-size:44px\">♪</div><h2>Anyamp</h2><p>You can close this tab and go back to the app.</p>\
        <p style=\"opacity:.7\">Pode fechar esta aba e voltar ao app.</p></div>";

    /// The `code` the provider redirects with, within five minutes.
    pub fn wait(listener: TcpListener, state: &str) -> Result<String, String> {
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_secs(300);
        while Instant::now() < deadline {
            let (stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(e) => return Err(e.to_string()),
            };
            let _ = stream.set_nonblocking(false);
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).map_err(|e| e.to_string())?;
            let target = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
            let Some((path, query)) = target.split_once('?') else {
                let _ = (&stream).write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                continue;
            };
            if path != "/callback" {
                continue;
            }
            let param = |name: &str| {
                query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| {
                    urlencoding::decode(v).map(|s| s.into_owned()).unwrap_or_default()
                })
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                PAGE.len()
            );
            let _ = (&stream).write_all(response.as_bytes());
            if param("state").as_deref() != Some(state) {
                return Err("the sign-in's state did not match".into());
            }
            if let Some(error) = param("error") {
                return Err(error);
            }
            return param("code").ok_or_else(|| "no code in the redirect".to_owned());
        }
        Err("the sign-in timed out".into())
    }
}
