//! Google Drive sign-in. The user saves their own OAuth client once (kept in the OS keychain), then adds any number of
//! Google accounts through the browser: loopback redirect + PKCE, one refresh token per account.
use crate::core::{self, Conn};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use opendal::Operator;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const SCOPE: &str = "https://www.googleapis.com/auth/drive openid email"; // full Drive scope: `drive.file` cannot see existing files
const WAIT: Duration = Duration::from_secs(180);

/// The OAuth client created by the user in Google Cloud Console (type "Desktop app").
#[derive(Serialize, Deserialize, Clone)]
pub struct GoogleApp {
    pub client_id: String,
    pub client_secret: String,
}

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new("ztorage", "google-app").map_err(|e| e.to_string())
}

pub fn load_app() -> Option<GoogleApp> {
    serde_json::from_str(&entry().ok()?.get_password().ok()?).ok()
}

fn save_app(a: &GoogleApp) -> Result<(), String> {
    entry()?.set_password(&serde_json::to_string(a).unwrap()).map_err(|e| e.to_string())
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn random_token() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// Signs in through the browser, then saves the connection (and the app credentials, once they are known to work).
pub async fn connect(name: String, app: GoogleApp) -> Result<(Conn, Operator), String> {
    let (email, refresh_token) = sign_in(&app).await?;
    let opts = HashMap::from([
        ("client_id".to_string(), app.client_id.clone()),
        ("client_secret".to_string(), app.client_secret.clone()),
        ("refresh_token".to_string(), refresh_token),
    ]);
    let name = if name.is_empty() { email } else { name };
    let res = core::add_connection(name, "gdrive".into(), "gdrive".into(), opts).await?;
    save_app(&app)?;
    Ok(res)
}

async fn sign_in(app: &GoogleApp) -> Result<(String, String), String> {
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr().map_err(|e| e.to_string())?.port());
    let (verifier, state) = (random_token(), random_token());
    let url = reqwest::Url::parse_with_params(
        AUTH_URL,
        [
            ("client_id", app.client_id.as_str()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("access_type", "offline"),
            ("prompt", "consent select_account"), // consent: always get a refresh token; select_account: pick which account
            ("state", &state),
            ("code_challenge", &challenge(&verifier)),
            ("code_challenge_method", "S256"),
        ],
    )
    .map_err(|e| e.to_string())?;
    open::that(url.as_str()).map_err(|e| format!("Could not open the browser: {e}"))?;
    let code = tokio::time::timeout(WAIT, wait_for_code(&listener, &state)).await.map_err(|_| "Sign-in timed out. Try again.")??;

    let http = reqwest::Client::new();
    let tok: serde_json::Value = http
        .post(TOKEN_URL)
        .form(&[
            ("code", code.as_str()),
            ("client_id", &app.client_id),
            ("client_secret", &app.client_secret),
            ("redirect_uri", &redirect),
            ("grant_type", "authorization_code"),
            ("code_verifier", &verifier),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let field = |k: &str| tok[k].as_str().map(str::to_string);
    let (Some(access), Some(refresh)) = (field("access_token"), field("refresh_token")) else {
        return Err(format!(
            "Google refused the sign-in: {}",
            field("error_description").or(field("error")).unwrap_or_else(|| "no refresh token returned".into())
        ));
    };
    let info: serde_json::Value =
        http.get(USERINFO_URL).bearer_auth(access).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    Ok((info["email"].as_str().unwrap_or("Google Drive").to_string(), refresh))
}

/// Serves the browser redirect and returns the authorization code. Requests without a code (favicon, probes) are ignored.
async fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut s, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 8192];
        let n = s.read(&mut buf).await.map_err(|e| e.to_string())?;
        let head = String::from_utf8_lossy(&buf[..n]);
        let target = head.split_whitespace().nth(1).unwrap_or("/");
        let q: HashMap<String, String> =
            reqwest::Url::parse(&format!("http://localhost{target}")).map(|u| u.query_pairs().into_owned().collect()).unwrap_or_default();
        let (title, result) = match (q.get("code"), q.get("error")) {
            (Some(c), _) if q.get("state").map(String::as_str) == Some(state) => {
                ("Signed in. You can close this tab and return to Ztorage.", Some(Ok(c.clone())))
            }
            (Some(_), _) => ("Sign-in rejected: state mismatch.", Some(Err("Sign-in rejected (state mismatch).".to_string()))),
            (None, Some(e)) => ("Sign-in cancelled.", Some(Err(format!("Google sign-in failed: {e}")))),
            _ => ("", None),
        };
        let body =
            format!("<!doctype html><meta charset=utf-8><title>Ztorage</title><body style=\"font:16px system-ui;margin:3rem\">{title}");
        let _ = s
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
        let _ = s.shutdown().await;
        if let Some(r) = result {
            return r;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_vector() {
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[tokio::test]
    async fn redirect_returns_code_and_checks_state() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let hit = move |path: &'static str| async move {
            let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            c.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).await.unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).await.unwrap();
        };
        let ok = tokio::spawn(async move {
            hit("/favicon.ico").await; // ignored
            hit("/?code=abc&state=s1").await;
        });
        assert_eq!(wait_for_code(&l, "s1").await.unwrap(), "abc");
        ok.await.unwrap();
        let bad = tokio::spawn(hit("/?code=abc&state=other"));
        assert!(wait_for_code(&l, "s1").await.is_err());
        bad.await.unwrap();
        let denied = tokio::spawn(hit("/?error=access_denied"));
        assert!(wait_for_code(&l, "s1").await.unwrap_err().contains("access_denied"));
        denied.await.unwrap();
    }
}
