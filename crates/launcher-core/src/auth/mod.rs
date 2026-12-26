use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::error::{LauncherError, Result};

const SERVICE_NAME: &str = "dev.aetheris.launcher";

/// Public native-app client ID used for Microsoft sign-in when the user has not
/// configured their own (the public ID Prism Launcher ships with). It is a
/// public identifier, not a secret. Override it in Settings or with
/// `AETHERIS_MS_CLIENT_ID`.
pub const DEFAULT_MS_CLIENT_ID: &str = "c36a9fb6-4f2a-41ff-90bd-ae7cc92031eb";

/// Configurable Microsoft / Xbox / Minecraft service endpoints (overridable for tests).
#[derive(Debug, Clone)]
pub struct AuthEndpoints {
    pub ms_authorize: String,
    pub ms_token: String,
    pub xbl_auth: String,
    pub xsts_auth: String,
    pub mc_login_xbox: String,
    pub mc_entitlements: String,
    pub mc_profile: String,
}

impl Default for AuthEndpoints {
    fn default() -> Self {
        Self {
            ms_authorize: "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize"
                .to_string(),
            ms_token: "https://login.microsoftonline.com/consumers/oauth2/v2.0/token".to_string(),
            xbl_auth: "https://user.auth.xboxlive.com/user/authenticate".to_string(),
            xsts_auth: "https://xsts.auth.xboxlive.com/xsts/authorize".to_string(),
            mc_login_xbox: "https://api.minecraftservices.com/authentication/login_with_xbox"
                .to_string(),
            mc_entitlements: "https://api.minecraftservices.com/entitlements/mcstore".to_string(),
            mc_profile: "https://api.minecraftservices.com/minecraft/profile".to_string(),
        }
    }
}

/// Sensitive OAuth & Minecraft session tokens stored exclusively in the secure vault.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredTokenBundle {
    pub ms_refresh_token: String,
    pub mc_access_token: String,
    pub mc_expires_at: DateTime<Utc>,
}

/// Result of completing full Microsoft -> XBL -> XSTS -> Minecraft authentication.
#[derive(Debug, Clone)]
pub struct AuthenticatedProfile {
    pub mc_uuid: String,
    pub username: String,
    pub tokens: StoredTokenBundle,
}

/// Secure token storage abstraction backed by OS keyring in production.
pub trait TokenVault: Send + Sync {
    fn save_tokens(&self, account_id: &str, bundle: &StoredTokenBundle) -> Result<()>;
    fn load_tokens(&self, account_id: &str) -> Result<Option<StoredTokenBundle>>;
    fn delete_tokens(&self, account_id: &str) -> Result<()>;
}

/// Production token vault using the OS keyring (Secret Service / Credential Manager / Keychain).
#[derive(Default)]
pub struct KeyringTokenVault;

impl TokenVault for KeyringTokenVault {
    fn save_tokens(&self, account_id: &str, bundle: &StoredTokenBundle) -> Result<()> {
        let entry = keyring::Entry::new(SERVICE_NAME, account_id)
            .map_err(|e| LauncherError::Auth(format!("Keyring init failed: {e}")))?;
        let serialized = serde_json::to_string(bundle)?;
        entry
            .set_password(&serialized)
            .map_err(|e| LauncherError::Auth(format!("Failed storing credentials in keyring: {e}")))
    }

    fn load_tokens(&self, account_id: &str) -> Result<Option<StoredTokenBundle>> {
        let entry = keyring::Entry::new(SERVICE_NAME, account_id)
            .map_err(|e| LauncherError::Auth(format!("Keyring init failed: {e}")))?;
        match entry.get_password() {
            Ok(raw) => Ok(Some(serde_json::from_str(&raw)?)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(LauncherError::Auth(format!(
                "Failed loading credentials from keyring: {e}"
            ))),
        }
    }

    fn delete_tokens(&self, account_id: &str) -> Result<()> {
        let entry = keyring::Entry::new(SERVICE_NAME, account_id)
            .map_err(|e| LauncherError::Auth(format!("Keyring init failed: {e}")))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(LauncherError::Auth(format!(
                "Failed deleting credentials from keyring: {e}"
            ))),
        }
    }
}

/// In-memory token vault for isolated tests.
#[derive(Default)]
pub struct MemoryTokenVault {
    store: Mutex<HashMap<String, StoredTokenBundle>>,
}

impl TokenVault for MemoryTokenVault {
    fn save_tokens(&self, account_id: &str, bundle: &StoredTokenBundle) -> Result<()> {
        self.store
            .lock()
            .unwrap()
            .insert(account_id.to_string(), bundle.clone());
        Ok(())
    }

    fn load_tokens(&self, account_id: &str) -> Result<Option<StoredTokenBundle>> {
        Ok(self.store.lock().unwrap().get(account_id).cloned())
    }

    fn delete_tokens(&self, account_id: &str) -> Result<()> {
        self.store.lock().unwrap().remove(account_id);
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct MsTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MsTokenErrorResponse {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct XboxAuthResponse {
    token: String,
    display_claims: XboxDisplayClaims,
}

#[derive(Debug, Deserialize)]
struct XboxDisplayClaims {
    xui: Vec<XboxXuiClaim>,
}

#[derive(Debug, Deserialize)]
struct XboxXuiClaim {
    uhs: String,
}

#[derive(Debug, Deserialize)]
struct XstsErrorResponse {
    #[serde(rename = "XErr")]
    xerr: Option<u64>,
    #[serde(rename = "Message")]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct McLoginResponse {
    access_token: String,
    expires_in: i64,
}

#[derive(Debug, Deserialize)]
struct McEntitlementsResponse {
    #[serde(default)]
    items: Vec<McEntitlementItem>,
}

#[derive(Debug, Deserialize)]
struct McEntitlementItem {
    name: String,
}

#[derive(Debug, Deserialize)]
struct McProfileResponse {
    id: String,
    name: String,
}

/// Prepared PKCE browser authorization session awaiting loopback callback.
pub struct PkceAuthSession {
    pub auth_url: String,
    listener: TcpListener,
    redirect_uri: String,
    code_verifier: String,
    expected_state: String,
}

/// Executes Microsoft OAuth 2.0, Xbox Live, XSTS, and Minecraft authentication flows.
#[derive(Clone)]
pub struct MicrosoftAuthClient {
    http: Client,
    endpoints: AuthEndpoints,
    vault: Arc<dyn TokenVault>,
}

impl MicrosoftAuthClient {
    pub fn new(http: Client, endpoints: AuthEndpoints, vault: Arc<dyn TokenVault>) -> Self {
        Self {
            http,
            endpoints,
            vault,
        }
    }

    pub fn vault(&self) -> &dyn TokenVault {
        self.vault.as_ref()
    }

    /// Starts an Authorization Code + PKCE loopback listener and returns the URL to open.
    pub async fn begin_pkce_login(&self, client_id: &str) -> Result<PkceAuthSession> {
        let client_id = validate_client_id(client_id)?;
        // Microsoft only ignores the ephemeral port when matching `localhost`
        // loopback redirect URIs. The built-in public client app registers
        // `http://localhost` with no path (its device-code registration), so
        // the loopback redirect uses the bare root path; user-supplied Azure
        // apps can register the same `http://localhost` redirect URI under
        // "Mobile and desktop applications". The listener itself still binds
        // to the IPv4 loopback address and accepts a callback on any path.
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let redirect_uri = format!("http://localhost:{port}");

        let code_verifier = generate_pkce_verifier();
        let code_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));
        let expected_state = Uuid::new_v4().to_string();

        let mut url = Url::parse(&self.endpoints.ms_authorize)
            .map_err(|e| LauncherError::Auth(format!("Invalid authorize endpoint: {e}")))?;
        url.query_pairs_mut()
            .append_pair("client_id", client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("scope", "XboxLive.signin offline_access")
            .append_pair("state", &expected_state)
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "select_account");

        Ok(PkceAuthSession {
            auth_url: url.to_string(),
            listener,
            redirect_uri,
            code_verifier,
            expected_state,
        })
    }

    /// Waits for the browser redirect on the loopback socket and exchanges tokens to Minecraft profile.
    pub async fn finish_pkce_login(
        &self,
        client_id: &str,
        session: PkceAuthSession,
        cancel: CancellationToken,
    ) -> Result<AuthenticatedProfile> {
        let client_id = validate_client_id(client_id)?;
        let code =
            wait_for_loopback_code(session.listener, &session.expected_state, cancel).await?;

        let form = [
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", session.redirect_uri.as_str()),
            ("code_verifier", session.code_verifier.as_str()),
            ("scope", "XboxLive.signin offline_access"),
        ];

        let resp = self
            .http
            .post(&self.endpoints.ms_token)
            .form(&form)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(ms_endpoint_error("Microsoft token exchange failed", resp).await);
        }
        let ms_tokens: MsTokenResponse = resp.json().await?;

        self.exchange_ms_token_for_minecraft(
            &ms_tokens.access_token,
            ms_tokens.refresh_token.unwrap_or_default(),
        )
        .await
    }

    /// Refreshes a stored Microsoft refresh token and returns updated Minecraft credentials.
    pub async fn refresh_session(
        &self,
        client_id: &str,
        refresh_token: &str,
    ) -> Result<AuthenticatedProfile> {
        let client_id = validate_client_id(client_id)?;
        let resp = self
            .http
            .post(&self.endpoints.ms_token)
            .form(&[
                ("client_id", client_id),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
                ("scope", "XboxLive.signin offline_access"),
            ])
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(ms_endpoint_error("Microsoft token refresh failed", resp).await);
        }
        let ms_tokens: MsTokenResponse = resp.json().await?;

        self.exchange_ms_token_for_minecraft(
            &ms_tokens.access_token,
            ms_tokens
                .refresh_token
                .unwrap_or_else(|| refresh_token.to_string()),
        )
        .await
    }

    /// Executes XBL -> XSTS -> Minecraft Services login, verifies ownership, and fetches profile.
    pub async fn exchange_ms_token_for_minecraft(
        &self,
        ms_access_token: &str,
        ms_refresh_token: String,
    ) -> Result<AuthenticatedProfile> {
        // 1. Xbox Live User Authentication
        let xbl_payload = serde_json::json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={ms_access_token}"),
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        });

        let xbl_resp: XboxAuthResponse = self
            .http
            .post(&self.endpoints.xbl_auth)
            .json(&xbl_payload)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| LauncherError::Auth(format!("Xbox Live authentication failed: {e}")))?
            .json()
            .await?;

        let uhs = xbl_resp
            .display_claims
            .xui
            .first()
            .map(|c| c.uhs.clone())
            .ok_or_else(|| LauncherError::Auth("Missing Xbox user hash (uhs)".to_string()))?;

        // 2. XSTS Token Authorization
        let xsts_payload = serde_json::json!({
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbl_resp.token]
            },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        });

        let xsts_raw = self
            .http
            .post(&self.endpoints.xsts_auth)
            .json(&xsts_payload)
            .send()
            .await?;

        if !xsts_raw.status().is_success() {
            let err_info: XstsErrorResponse = xsts_raw.json().await.unwrap_or(XstsErrorResponse {
                xerr: None,
                message: None,
            });
            return Err(LauncherError::Auth(describe_xsts_error(
                err_info.xerr,
                err_info.message.as_deref(),
            )));
        }

        let xsts_resp: XboxAuthResponse = xsts_raw.json().await?;
        let xsts_uhs = xsts_resp
            .display_claims
            .xui
            .first()
            .map(|c| c.uhs.clone())
            .unwrap_or(uhs);

        // 3. Minecraft Services login_with_xbox
        let mc_login_payload = serde_json::json!({
            "identityToken": format!("XBL3.0 x={xsts_uhs};{}", xsts_resp.token)
        });
        let mc_login_raw = self
            .http
            .post(&self.endpoints.mc_login_xbox)
            .json(&mc_login_payload)
            .send()
            .await?;

        if !mc_login_raw.status().is_success() {
            let status = mc_login_raw.status();
            let text = mc_login_raw.text().await.unwrap_or_default();
            return Err(LauncherError::Auth(format!(
                "Minecraft login_with_xbox rejected ({status}): {text}"
            )));
        }
        let mc_login: McLoginResponse = mc_login_raw.json().await?;

        // 4. Verify Minecraft Java Edition Ownership / Entitlements
        let entitlements: McEntitlementsResponse = self
            .http
            .get(&self.endpoints.mc_entitlements)
            .bearer_auth(&mc_login.access_token)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| LauncherError::Auth(format!("Entitlements check failed: {e}")))?
            .json()
            .await?;

        let owns_mc = entitlements
            .items
            .iter()
            .any(|item| item.name == "game_minecraft" || item.name == "product_minecraft");
        if !owns_mc {
            return Err(LauncherError::Auth(
                "This Microsoft account does not own Minecraft: Java Edition".to_string(),
            ));
        }

        // 5. Retrieve Minecraft Profile (UUID + Username)
        let profile: McProfileResponse = self
            .http
            .get(&self.endpoints.mc_profile)
            .bearer_auth(&mc_login.access_token)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| LauncherError::Auth(format!("Minecraft profile fetch failed: {e}")))?
            .json()
            .await?;

        let expires_at = Utc::now() + ChronoDuration::seconds(mc_login.expires_in.max(60));
        Ok(AuthenticatedProfile {
            mc_uuid: profile.id,
            username: profile.name,
            tokens: StoredTokenBundle {
                ms_refresh_token,
                mc_access_token: mc_login.access_token,
                mc_expires_at: expires_at,
            },
        })
    }
}

/// Builds a readable error for a rejected Microsoft identity platform request,
/// preferring the OAuth `error_description` (it carries the `AADSTS...` code and
/// message, e.g. a redirect URI mismatch or a disabled public-client flow).
async fn ms_endpoint_error(context: &str, resp: reqwest::Response) -> LauncherError {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    format_ms_endpoint_error(context, status, &body)
}

fn format_ms_endpoint_error(
    context: &str,
    status: reqwest::StatusCode,
    body: &str,
) -> LauncherError {
    if let Ok(parsed) = serde_json::from_str::<MsTokenErrorResponse>(body) {
        let description = parsed.error_description.unwrap_or_default();
        let description = description.trim();
        if !description.is_empty() {
            return LauncherError::Auth(format!("{context} (HTTP {status}): {description}"));
        }
        return LauncherError::Auth(format!("{context} (HTTP {status}): {}", parsed.error));
    }
    let snippet: String = body.trim().chars().take(300).collect();
    if snippet.is_empty() {
        LauncherError::Auth(format!("{context} (HTTP {status})"))
    } else {
        LauncherError::Auth(format!("{context} (HTTP {status}): {snippet}"))
    }
}

fn validate_client_id(client_id: &str) -> Result<&str> {
    let trimmed = client_id.trim();
    if trimmed.is_empty() {
        return Err(LauncherError::Validation(
            "Microsoft Azure OAuth Client ID is not configured. Set it in Settings or AETHERIS_MS_CLIENT_ID.".to_string(),
        ));
    }
    if !is_client_id_guid(trimmed) {
        return Err(LauncherError::Validation(
            "Microsoft Azure Client ID is not valid. Paste the Application (client) ID GUID from your Entra app registration (xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx).".to_string(),
        ));
    }
    Ok(trimmed)
}

/// Entra ID application (client) IDs are always GUIDs.
fn is_client_id_guid(value: &str) -> bool {
    const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
    let parts: Vec<&str> = value.split('-').collect();
    parts.len() == GROUPS.len()
        && parts
            .iter()
            .zip(GROUPS)
            .all(|(part, len)| part.len() == len && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn generate_pkce_verifier() -> String {
    let u1 = Uuid::new_v4();
    let u2 = Uuid::new_v4();
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(u1.as_bytes());
    bytes[16..].copy_from_slice(u2.as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}

async fn wait_for_loopback_code(
    listener: TcpListener,
    expected_state: &str,
    cancel: CancellationToken,
) -> Result<String> {
    let (mut socket, _) = tokio::select! {
        _ = cancel.cancelled() => return Err(LauncherError::Cancelled),
        accepted = listener.accept() => accepted?,
    };

    let mut buf = [0u8; 4096];
    let n = socket.read(&mut buf).await?;
    let req = String::from_utf8_lossy(&buf[..n]);
    let request_line = req.lines().next().unwrap_or_default();
    let path_and_query = request_line.split_whitespace().nth(1).unwrap_or("/");

    let parsed = Url::parse(&format!("http://127.0.0.1{path_and_query}"))
        .map_err(|e| LauncherError::Auth(format!("Malformed OAuth callback URL: {e}")))?;

    let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

    if let Some(err) = params.get("error") {
        let desc = params.get("error_description").cloned().unwrap_or_default();
        let html = format!(
            "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html><body><h2>Sign-in Failed</h2><p>{err}: {desc}</p></body></html>"
        );
        let _ = socket.write_all(html.as_bytes()).await;
        return Err(LauncherError::Auth(format!(
            "Microsoft OAuth error: {err} {desc}"
        )));
    }

    let state = params.get("state").map(String::as_str).unwrap_or_default();
    if state != expected_state {
        return Err(LauncherError::Auth(
            "OAuth state mismatch (CSRF check failed)".to_string(),
        ));
    }

    let code = params.get("code").cloned().ok_or_else(|| {
        LauncherError::Auth("OAuth callback did not contain an authorization code".to_string())
    })?;

    let html = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html><body style=\"font-family:sans-serif;background:#0a0c10;color:#f4f4f5;padding:40px;text-align:center\"><h2>Aetheris Launcher</h2><p>Microsoft sign-in complete. You can close this window and return to the launcher.</p></body></html>";
    let _ = socket.write_all(html.as_bytes()).await;
    Ok(code)
}

fn describe_xsts_error(xerr: Option<u64>, message: Option<&str>) -> String {
    match xerr {
        Some(2148916233) => {
            "This Microsoft account does not have an Xbox profile. Sign in to xbox.com once to create one."
                .to_string()
        }
        Some(2148916235) => "Xbox Live is not available in this account's country/region.".to_string(),
        Some(2148916236) | Some(2148916237) => {
            "This Microsoft account requires adult age verification on Xbox Live.".to_string()
        }
        Some(2148916238) => {
            "This is a child Microsoft account and must be added to a Family by an adult."
                .to_string()
        }
        Some(code) => format!(
            "XSTS authorization failed (code {code}): {}",
            message.unwrap_or("Unknown error")
        ),
        None => format!(
            "XSTS authorization failed: {}",
            message.unwrap_or("Unknown error")
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn spawn_mock_auth_server(owns_game: bool, xsts_error: Option<u64>) -> AuthEndpoints {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let line = req.lines().next().unwrap_or_default();
                    let path = line.split_whitespace().nth(1).unwrap_or("/");

                    let (status, body) = match path {
                        "/token" => (
                            "200 OK",
                            r#"{"access_token":"ms-access-123","refresh_token":"ms-refresh-456"}"#
                                .to_string(),
                        ),
                        "/xbl" => (
                            "200 OK",
                            r#"{"Token":"xbl-tok","DisplayClaims":{"xui":[{"uhs":"userhash1"}]}}"#
                                .to_string(),
                        ),
                        "/xsts" => {
                            if let Some(code) = xsts_error {
                                (
                                    "401 Unauthorized",
                                    format!(r#"{{"XErr":{code},"Message":"Blocked"}}"#),
                                )
                            } else {
                                (
                                    "200 OK",
                                    r#"{"Token":"xsts-tok","DisplayClaims":{"xui":[{"uhs":"userhash1"}]}}"#
                                        .to_string(),
                                )
                            }
                        }
                        "/mc/login" => (
                            "200 OK",
                            r#"{"access_token":"mc-jwt-999","expires_in":86400}"#.to_string(),
                        ),
                        "/mc/entitlements" => {
                            if owns_game {
                                (
                                    "200 OK",
                                    r#"{"items":[{"name":"product_minecraft"},{"name":"game_minecraft"}]}"#
                                        .to_string(),
                                )
                            } else {
                                ("200 OK", r#"{"items":[]}"#.to_string())
                            }
                        }
                        "/mc/profile" => (
                            "200 OK",
                            r#"{"id":"1234567890abcdef1234567890abcdef","name":"CraftPlayer"}"#
                                .to_string(),
                        ),
                        _ => ("404 Not Found", "{}".to_string()),
                    };

                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                });
            }
        });

        let base = format!("http://{addr}");
        AuthEndpoints {
            ms_authorize: format!("{base}/authorize"),
            ms_token: format!("{base}/token"),
            xbl_auth: format!("{base}/xbl"),
            xsts_auth: format!("{base}/xsts"),
            mc_login_xbox: format!("{base}/mc/login"),
            mc_entitlements: format!("{base}/mc/entitlements"),
            mc_profile: format!("{base}/mc/profile"),
        }
    }

    #[tokio::test]
    async fn completes_full_xbl_xsts_entitlements_and_profile_pipeline() {
        let endpoints = spawn_mock_auth_server(true, None).await;
        let vault = Arc::new(MemoryTokenVault::default());
        let client = MicrosoftAuthClient::new(Client::new(), endpoints, vault);

        let profile = client
            .exchange_ms_token_for_minecraft("ms-access", "ms-refresh".into())
            .await
            .unwrap();

        assert_eq!(profile.username, "CraftPlayer");
        assert_eq!(profile.mc_uuid, "1234567890abcdef1234567890abcdef");
        assert_eq!(profile.tokens.mc_access_token, "mc-jwt-999");
        assert_eq!(profile.tokens.ms_refresh_token, "ms-refresh");
    }

    #[tokio::test]
    async fn rejects_account_without_minecraft_ownership() {
        let endpoints = spawn_mock_auth_server(false, None).await;
        let vault = Arc::new(MemoryTokenVault::default());
        let client = MicrosoftAuthClient::new(Client::new(), endpoints, vault);

        let err = client
            .exchange_ms_token_for_minecraft("ms-access", "ms-refresh".into())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("does not own Minecraft"));
    }

    #[tokio::test]
    async fn maps_xsts_child_account_error_cleanly() {
        let endpoints = spawn_mock_auth_server(true, Some(2148916238)).await;
        let vault = Arc::new(MemoryTokenVault::default());
        let client = MicrosoftAuthClient::new(Client::new(), endpoints, vault);

        let err = client
            .exchange_ms_token_for_minecraft("ms-access", "ms-refresh".into())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("child Microsoft account"));
    }

    #[test]
    fn default_ms_client_id_is_a_valid_guid() {
        assert_eq!(
            validate_client_id(DEFAULT_MS_CLIENT_ID).unwrap(),
            DEFAULT_MS_CLIENT_ID
        );
        assert!(is_client_id_guid(DEFAULT_MS_CLIENT_ID));
    }

    #[test]
    fn validates_client_id_as_guid() {
        let guid = "123e4567-e89b-12d3-a456-426614174000";
        assert_eq!(validate_client_id(&format!("  {guid}  ")).unwrap(), guid);
        let missing = validate_client_id("   ").unwrap_err().to_string();
        assert!(missing.contains("not configured"));
        let malformed = validate_client_id("not-a-guid").unwrap_err().to_string();
        assert!(malformed.contains("not valid"));
        assert!(is_client_id_guid("123E4567-E89B-12D3-A456-426614174000"));
        assert!(!is_client_id_guid("123e4567e89b12d3a456426614174000"));
    }

    #[test]
    fn surfaces_microsoft_error_description_from_oauth_failures() {
        let body = r#"{"error":"invalid_client","error_description":"AADSTS7000218: The request body must contain the following parameter: 'client_assertion' or 'client_secret'."}"#;
        let err = format_ms_endpoint_error(
            "Microsoft token exchange failed",
            reqwest::StatusCode::BAD_REQUEST,
            body,
        )
        .to_string();
        assert!(err.contains("HTTP 400 Bad Request"));
        assert!(err.contains("AADSTS7000218"));

        let no_description = r#"{"error":"invalid_request"}"#;
        let err = format_ms_endpoint_error(
            "Microsoft sign-in request failed",
            reqwest::StatusCode::BAD_REQUEST,
            no_description,
        )
        .to_string();
        assert!(err.contains("invalid_request"));

        let html = "<html>gateway error</html>";
        let err = format_ms_endpoint_error(
            "Microsoft token refresh failed",
            reqwest::StatusCode::BAD_GATEWAY,
            html,
        )
        .to_string();
        assert!(err.contains("gateway error"));
    }

    #[tokio::test]
    async fn pkce_login_uses_localhost_loopback_redirect_uri() {
        let vault = Arc::new(MemoryTokenVault::default());
        let client = MicrosoftAuthClient::new(Client::new(), AuthEndpoints::default(), vault);
        let guid = "123e4567-e89b-12d3-a456-426614174000";
        let session = client.begin_pkce_login(guid).await.unwrap();
        let auth_url = Url::parse(&session.auth_url).unwrap();
        let redirect: Vec<(String, String)> = auth_url
            .query_pairs()
            .filter(|(k, _)| k == "redirect_uri")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(redirect.len(), 1);
        let redirect_uri = &redirect[0].1;
        let after_host = redirect_uri
            .strip_prefix("http://localhost:")
            .unwrap_or_else(|| panic!("unexpected redirect URI: {redirect_uri}"));
        assert!(
            !after_host.is_empty() && after_host.chars().all(|c| c.is_ascii_digit()),
            "unexpected redirect URI: {redirect_uri}"
        );
        let client_ids: Vec<String> = auth_url
            .query_pairs()
            .filter(|(k, _)| k == "client_id")
            .map(|(_, v)| v.into_owned())
            .collect();
        assert_eq!(client_ids, vec![guid.to_string()]);
    }
}
