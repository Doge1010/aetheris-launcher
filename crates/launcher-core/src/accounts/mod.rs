use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use uuid::Uuid;

use crate::auth::{AuthenticatedProfile, MicrosoftAuthClient};
use crate::database::Database;
use crate::error::{LauncherError, Result};

/// Account classification; offline accounts are strictly labeled and restricted to local play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountType {
    Microsoft,
    Offline,
}

/// Non-sensitive account metadata stored in SQLite (tokens reside in the OS keyring).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSummary {
    pub id: String,
    pub username: String,
    pub mc_uuid: String,
    pub account_type: AccountType,
    pub is_active: bool,
    pub last_used_at: Option<String>,
}

/// Resolved launch credentials for a specific account.
#[derive(Debug, Clone)]
pub struct LaunchCredentials {
    pub player_name: String,
    pub player_uuid: String,
    pub access_token: String,
    pub user_type: String,
}

/// Lists all registered accounts ordered with the active account first.
pub async fn list_accounts(db: &Database) -> Result<Vec<AccountSummary>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, username, mc_uuid, account_type, is_active, last_used_at
            FROM accounts
            ORDER BY is_active DESC, COALESCE(last_used_at, created_at) DESC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            let kind: String = row.get(3)?;
            let account_type = if kind == "microsoft" {
                AccountType::Microsoft
            } else {
                AccountType::Offline
            };

            Ok(AccountSummary {
                id: row.get(0)?,
                username: row.get(1)?,
                mc_uuid: row.get(2)?,
                account_type,
                is_active: row.get::<_, i64>(4)? != 0,
                last_used_at: row.get(5)?,
            })
        })?;

        let mut accounts = Vec::new();
        for item in rows {
            accounts.push(item?);
        }
        Ok(accounts)
    })
    .await
}

/// Saves or updates an authenticated Microsoft account, storing tokens in the secure vault.
pub async fn upsert_microsoft_account(
    db: &Database,
    auth: &MicrosoftAuthClient,
    profile: AuthenticatedProfile,
) -> Result<AccountSummary> {
    let account_id = format!("ms-{}", profile.mc_uuid);
    auth.vault().save_tokens(&account_id, &profile.tokens)?;

    let id_clone = account_id.clone();
    let username = profile.username.clone();
    let mc_uuid = profile.mc_uuid.clone();

    db.with_conn(move |conn| {
        let tx = conn.unchecked_transaction()?;
        tx.execute("UPDATE accounts SET is_active = 0", [])?;
        tx.execute(
            r#"
            INSERT INTO accounts (id, username, mc_uuid, account_type, is_active, last_used_at)
            VALUES (?1, ?2, ?3, 'microsoft', 1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
            ON CONFLICT(id) DO UPDATE SET
                username = excluded.username,
                mc_uuid = excluded.mc_uuid,
                is_active = 1,
                last_used_at = excluded.last_used_at
            "#,
            params![id_clone, username, mc_uuid],
        )?;
        tx.commit()?;
        Ok(())
    })
    .await?;

    get_account(db, &account_id).await
}

/// Creates a local offline testing account (explicitly marked `offline`, never premium).
pub async fn create_offline_account(db: &Database, username: &str) -> Result<AccountSummary> {
    let trimmed = username.trim();
    if trimmed.is_empty() || trimmed.len() > 16 {
        return Err(LauncherError::Validation(
            "Offline username must be 1–16 characters".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(LauncherError::Validation(
            "Offline username may only contain letters, numbers, and underscores".to_string(),
        ));
    }

    let id = format!("offline-{}", Uuid::new_v4());
    let mc_uuid = offline_uuid(trimmed);
    let id_clone = id.clone();
    let name_clone = trimmed.to_string();

    db.with_conn(move |conn| {
        let tx = conn.unchecked_transaction()?;
        tx.execute("UPDATE accounts SET is_active = 0", [])?;
        tx.execute(
            r#"
            INSERT INTO accounts (id, username, mc_uuid, account_type, is_active, last_used_at)
            VALUES (?1, ?2, ?3, 'offline', 1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
            "#,
            params![id_clone, name_clone, mc_uuid],
        )?;
        tx.commit()?;
        Ok(())
    })
    .await?;

    get_account(db, &id).await
}

/// Marks the specified account as active.
pub async fn set_active_account(db: &Database, account_id: &str) -> Result<AccountSummary> {
    let id = account_id.to_string();
    let updated = db
        .with_conn(move |conn| {
            let tx = conn.unchecked_transaction()?;
            tx.execute("UPDATE accounts SET is_active = 0", [])?;
            let count = tx.execute(
                "UPDATE accounts SET is_active = 1, last_used_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
                params![id],
            )?;
            tx.commit()?;
            Ok(count)
        })
        .await?;

    if updated == 0 {
        return Err(LauncherError::NotFound(format!("Account {account_id}")));
    }
    get_account(db, account_id).await
}

/// Removes an account from SQLite and purges any stored credentials from the keyring vault.
pub async fn remove_account(
    db: &Database,
    auth: &MicrosoftAuthClient,
    account_id: &str,
) -> Result<()> {
    auth.vault().delete_tokens(account_id)?;
    let id = account_id.to_string();
    db.with_conn(move |conn| {
        conn.execute("DELETE FROM accounts WHERE id = ?1", params![id])?;
        Ok(())
    })
    .await
}

/// Resolves launch credentials for the active account (refreshing Microsoft tokens if expired).
pub async fn resolve_active_launch_credentials(
    db: &Database,
    auth: &MicrosoftAuthClient,
    ms_client_id: Option<&str>,
) -> Result<LaunchCredentials> {
    let accounts = list_accounts(db).await?;
    let active = accounts.into_iter().find(|a| a.is_active).ok_or_else(|| {
        LauncherError::Auth(
            "No active account selected. Sign in with Microsoft or add an offline testing profile."
                .to_string(),
        )
    })?;

    if active.account_type == AccountType::Offline {
        return Ok(LaunchCredentials {
            player_name: active.username,
            player_uuid: active.mc_uuid,
            access_token: "0".to_string(),
            user_type: "legacy".to_string(),
        });
    }

    let mut bundle = auth.vault().load_tokens(&active.id)?.ok_or_else(|| {
        LauncherError::Auth(format!(
            "Stored credentials missing for Microsoft account '{}'. Please sign in again.",
            active.username
        ))
    })?;

    if bundle.mc_expires_at <= Utc::now() + chrono::Duration::minutes(5) {
        let client_id = ms_client_id.ok_or_else(|| {
            LauncherError::Auth(
                "Microsoft token expired and Azure Client ID is unavailable for refresh."
                    .to_string(),
            )
        })?;
        let refreshed = auth
            .refresh_session(client_id, &bundle.ms_refresh_token)
            .await?;
        bundle = refreshed.tokens.clone();
        upsert_microsoft_account(db, auth, refreshed).await?;
    }

    Ok(LaunchCredentials {
        player_name: active.username,
        player_uuid: active.mc_uuid,
        access_token: bundle.mc_access_token,
        user_type: "msa".to_string(),
    })
}

async fn get_account(db: &Database, account_id: &str) -> Result<AccountSummary> {
    let accounts = list_accounts(db).await?;
    accounts
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| LauncherError::NotFound(format!("Account {account_id}")))
}

pub fn offline_uuid(username: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(format!("OfflinePlayer:{username}").as_bytes());
    let mut bytes: [u8; 16] = hasher.finalize()[..16].try_into().unwrap_or([0u8; 16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    hex::encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{AuthEndpoints, MemoryTokenVault, StoredTokenBundle, TokenVault};
    use reqwest::Client;
    use std::sync::Arc;
    use tempfile::tempdir;

    #[tokio::test]
    async fn manages_multiple_accounts_switching_and_removal() {
        let tmp = tempdir().unwrap();
        let db = Database::open(tmp.path().join("acc.db")).await.unwrap();
        let vault = Arc::new(MemoryTokenVault::default());
        let auth = MicrosoftAuthClient::new(Client::new(), AuthEndpoints::default(), vault.clone());

        let offline = create_offline_account(&db, "LocalTester").await.unwrap();
        assert_eq!(offline.account_type, AccountType::Offline);
        assert!(offline.is_active);

        let ms = upsert_microsoft_account(
            &db,
            &auth,
            AuthenticatedProfile {
                mc_uuid: "abcd1234abcd1234abcd1234abcd1234".into(),
                username: "PremiumUser".into(),
                tokens: StoredTokenBundle {
                    ms_refresh_token: "rt".into(),
                    mc_access_token: "mc-tok".into(),
                    mc_expires_at: Utc::now() + chrono::Duration::hours(12),
                },
            },
        )
        .await
        .unwrap();
        assert!(ms.is_active);

        let creds = resolve_active_launch_credentials(&db, &auth, None)
            .await
            .unwrap();
        assert_eq!(creds.user_type, "msa");
        assert_eq!(creds.access_token, "mc-tok");

        set_active_account(&db, &offline.id).await.unwrap();
        let creds_off = resolve_active_launch_credentials(&db, &auth, None)
            .await
            .unwrap();
        assert_eq!(creds_off.user_type, "legacy");
        assert_eq!(creds_off.access_token, "0");

        remove_account(&db, &auth, &ms.id).await.unwrap();
        assert!(vault.load_tokens(&ms.id).unwrap().is_none());
    }
}
