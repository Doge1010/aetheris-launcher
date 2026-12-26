use std::time::{Duration, Instant};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use uuid::Uuid;

use crate::database::Database;
use crate::error::{LauncherError, Result};

/// Saved Minecraft multiplayer server entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedServer {
    pub id: String,
    pub name: String,
    pub address: String,
    pub description: String,
    pub icon: Option<String>,
    pub instance_id: Option<String>,
    pub last_played_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveServerRequest {
    pub id: Option<String>,
    pub name: String,
    pub address: String,
    pub description: String,
    pub icon: Option<String>,
    pub instance_id: Option<String>,
}

/// Live status response obtained via Minecraft Server List Ping (SLP).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerPingStatus {
    pub online: bool,
    pub latency_ms: Option<u64>,
    pub players_online: Option<u32>,
    pub players_max: Option<u32>,
    pub version_name: Option<String>,
    pub motd: Option<String>,
    pub favicon: Option<String>,
    pub error: Option<String>,
}

/// Lists saved multiplayer servers from SQLite.
pub async fn list_servers(db: &Database) -> Result<Vec<SavedServer>> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, address, description, icon, instance_id, last_played_at
            FROM servers
            ORDER BY COALESCE(last_played_at, name) DESC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(SavedServer {
                id: row.get(0)?,
                name: row.get(1)?,
                address: row.get(2)?,
                description: row.get(3)?,
                icon: row.get(4)?,
                instance_id: row.get(5)?,
                last_played_at: row.get(6)?,
            })
        })?;

        let mut servers = Vec::new();
        for item in rows {
            servers.push(item?);
        }
        Ok(servers)
    })
    .await
}

pub async fn upsert_server(db: &Database, req: SaveServerRequest) -> Result<SavedServer> {
    if req.name.trim().is_empty() || req.address.trim().is_empty() {
        return Err(LauncherError::Validation(
            "Server name and IP address are required".to_string(),
        ));
    }

    let id = req.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let server = SavedServer {
        id: id.clone(),
        name: req.name.trim().to_string(),
        address: req.address.trim().to_string(),
        description: req.description.trim().to_string(),
        icon: req.icon,
        instance_id: req.instance_id.filter(|s| !s.trim().is_empty()),
        last_played_at: None,
    };

    let row = server.clone();
    db.with_conn(move |conn| {
        conn.execute(
            r#"
            INSERT INTO servers (id, name, address, description, icon, instance_id)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                address = excluded.address,
                description = excluded.description,
                icon = excluded.icon,
                instance_id = excluded.instance_id
            "#,
            params![
                row.id,
                row.name,
                row.address,
                row.description,
                row.icon,
                row.instance_id,
            ],
        )?;
        Ok(())
    })
    .await?;

    Ok(server)
}

pub async fn delete_server(db: &Database, id: &str) -> Result<()> {
    let id_owned = id.to_string();
    db.with_conn(move |conn| {
        conn.execute("DELETE FROM servers WHERE id = ?1", params![id_owned])?;
        Ok(())
    })
    .await
}

pub async fn mark_server_played(db: &Database, id: &str) -> Result<()> {
    let id_owned = id.to_string();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE servers SET last_played_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
            params![id_owned],
        )?;
        Ok(())
    })
    .await
}

/// Queries a Minecraft Java server using the modern Server List Ping (SLP) TCP protocol.
pub async fn ping_server(address: &str) -> ServerPingStatus {
    match ping_server_inner(address).await {
        Ok(status) => status,
        Err(err) => ServerPingStatus {
            online: false,
            latency_ms: None,
            players_online: None,
            players_max: None,
            version_name: None,
            motd: None,
            favicon: None,
            error: Some(err.to_string()),
        },
    }
}

pub fn parse_server_host_port(address: &str) -> Result<(String, u16)> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err(LauncherError::Validation("Empty server address".into()));
    }
    if let Some((host, port_str)) = trimmed.rsplit_once(':') {
        if !host.contains(']') && !host.contains(':') {
            let port = port_str.parse::<u16>().map_err(|_| {
                LauncherError::Validation(format!("Invalid server port in '{address}'"))
            })?;
            return Ok((host.to_string(), port));
        }
    }
    Ok((trimmed.to_string(), 25565))
}

async fn ping_server_inner(address: &str) -> Result<ServerPingStatus> {
    let (host, port) = parse_server_host_port(address)?;
    let timeout = Duration::from_secs(5);

    let mut stream = tokio::time::timeout(timeout, TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| LauncherError::Process(format!("Timed out connecting to {address}")))??;

    // 1. Handshake packet (ID 0x00)
    let mut handshake = Vec::new();
    write_varint(&mut handshake, 0x00);
    write_varint(&mut handshake, 767);
    write_mc_string(&mut handshake, &host);
    handshake.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut handshake, 1); // Status state
    write_framed_packet(&mut stream, &handshake).await?;

    // 2. Status Request packet (ID 0x00, empty payload)
    write_framed_packet(&mut stream, &[0x00]).await?;

    // 3. Status Response
    let resp_payload = tokio::time::timeout(timeout, read_framed_packet(&mut stream))
        .await
        .map_err(|_| LauncherError::Process("Timed out waiting for server status".into()))??;

    let mut cursor = resp_payload.as_slice();
    let packet_id = read_varint_slice(&mut cursor)?;
    if packet_id != 0x00 {
        return Err(LauncherError::Process(format!(
            "Unexpected SLP packet ID: {packet_id}"
        )));
    }
    let json_str = read_mc_string_slice(&mut cursor)?;
    let json_val: serde_json::Value = serde_json::from_str(&json_str)?;

    // 4. Ping packet (ID 0x01 + i64 timestamp) for latency measurement
    let ping_start = Instant::now();
    let mut ping_pkt = vec![0x01];
    ping_pkt.extend_from_slice(&123456789i64.to_be_bytes());
    let latency_ms = if write_framed_packet(&mut stream, &ping_pkt).await.is_ok()
        && tokio::time::timeout(Duration::from_secs(2), read_framed_packet(&mut stream))
            .await
            .is_ok()
    {
        Some(ping_start.elapsed().as_millis() as u64)
    } else {
        None
    };

    let version_name = json_val
        .get("version")
        .and_then(|v| v.get("name"))
        .and_then(|s| s.as_str())
        .map(str::to_string);
    let players_online = json_val
        .get("players")
        .and_then(|p| p.get("online"))
        .and_then(|n| n.as_u64())
        .map(|n| n as u32);
    let players_max = json_val
        .get("players")
        .and_then(|p| p.get("max"))
        .and_then(|n| n.as_u64())
        .map(|n| n as u32);
    let favicon = json_val
        .get("favicon")
        .and_then(|f| f.as_str())
        .map(str::to_string);
    let motd = json_val.get("description").map(extract_motd_text);

    Ok(ServerPingStatus {
        online: true,
        latency_ms,
        players_online,
        players_max,
        version_name,
        motd,
        favicon,
        error: None,
    })
}

fn extract_motd_text(val: &serde_json::Value) -> String {
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    let mut out = String::new();
    if let Some(text) = val.get("text").and_then(|t| t.as_str()) {
        out.push_str(text);
    }
    if let Some(extra) = val.get("extra").and_then(|e| e.as_array()) {
        for part in extra {
            out.push_str(&extract_motd_text(part));
        }
    }
    out
}

pub fn write_varint(buf: &mut Vec<u8>, mut value: i32) {
    loop {
        let mut temp = (value & 0x7f) as u8;
        value = ((value as u32) >> 7) as i32;
        if value != 0 {
            temp |= 0x80;
        }
        buf.push(temp);
        if value == 0 {
            break;
        }
    }
}

pub fn write_mc_string(buf: &mut Vec<u8>, s: &str) {
    write_varint(buf, s.len() as i32);
    buf.extend_from_slice(s.as_bytes());
}

async fn write_framed_packet(stream: &mut TcpStream, payload: &[u8]) -> Result<()> {
    let mut frame = Vec::with_capacity(payload.len() + 5);
    write_varint(&mut frame, payload.len() as i32);
    frame.extend_from_slice(payload);
    stream.write_all(&frame).await?;
    Ok(())
}

async fn read_varint_async(stream: &mut TcpStream) -> Result<i32> {
    let mut num_read = 0;
    let mut result = 0i32;
    loop {
        let read = stream.read_u8().await?;
        let val = (read & 0x7f) as i32;
        result |= val << (7 * num_read);
        num_read += 1;
        if num_read > 5 {
            return Err(LauncherError::Process("VarInt too big".into()));
        }
        if (read & 0x80) == 0 {
            break;
        }
    }
    Ok(result)
}

async fn read_framed_packet(stream: &mut TcpStream) -> Result<Vec<u8>> {
    let len = read_varint_async(stream).await?;
    if !(1..=2_097_152).contains(&len) {
        return Err(LauncherError::Process(format!(
            "Invalid SLP packet length: {len}"
        )));
    }
    let mut buf = vec![0u8; len as usize];
    stream.read_exact(&mut buf).await?;
    Ok(buf)
}

fn read_varint_slice(slice: &mut &[u8]) -> Result<i32> {
    let mut num_read = 0;
    let mut result = 0i32;
    loop {
        if slice.is_empty() {
            return Err(LauncherError::Process(
                "Unexpected EOF reading VarInt".into(),
            ));
        }
        let read = slice[0];
        *slice = &slice[1..];
        let val = (read & 0x7f) as i32;
        result |= val << (7 * num_read);
        num_read += 1;
        if num_read > 5 {
            return Err(LauncherError::Process("VarInt too big".into()));
        }
        if (read & 0x80) == 0 {
            break;
        }
    }
    Ok(result)
}

fn read_mc_string_slice(slice: &mut &[u8]) -> Result<String> {
    let len = read_varint_slice(slice)? as usize;
    if slice.len() < len {
        return Err(LauncherError::Process("Truncated SLP string".into()));
    }
    let text = String::from_utf8_lossy(&slice[..len]).into_owned();
    *slice = &slice[len..];
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn cruds_servers_and_pings_slp_server() {
        let tmp = tempdir().unwrap();
        let db = Database::open(tmp.path().join("srv.db")).await.unwrap();

        let saved = upsert_server(
            &db,
            SaveServerRequest {
                id: None,
                name: "Test SMP".into(),
                address: "127.0.0.1:25565".into(),
                description: "Local".into(),
                icon: None,
                instance_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(list_servers(&db).await.unwrap().len(), 1);
        delete_server(&db, &saved.id).await.unwrap();
        assert!(list_servers(&db).await.unwrap().is_empty());

        // Mock Minecraft SLP server
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let _hs = read_framed_packet(&mut sock).await.unwrap();
            let _req = read_framed_packet(&mut sock).await.unwrap();

            let json = r#"{"version":{"name":"1.21.4","protocol":769},"players":{"max":100,"online":12},"description":{"text":"Welcome to Aetheris"}}"#;
            let mut payload = Vec::new();
            write_varint(&mut payload, 0x00);
            write_mc_string(&mut payload, json);
            write_framed_packet(&mut sock, &payload).await.unwrap();

            if let Ok(ping) = read_framed_packet(&mut sock).await {
                let _ = write_framed_packet(&mut sock, &ping).await;
            }
        });

        let status = ping_server(&format!("127.0.0.1:{port}")).await;
        assert!(status.online);
        assert_eq!(status.version_name.as_deref(), Some("1.21.4"));
        assert_eq!(status.players_online, Some(12));
        assert_eq!(status.players_max, Some(100));
        assert_eq!(status.motd.as_deref(), Some("Welcome to Aetheris"));
        assert!(status.latency_ms.is_some());
    }
}
