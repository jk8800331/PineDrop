use std::path::Path;

use anyhow::Result;
use lan_im_proto::{AckStatus, DeviceOs, PeerInfo, TransferStatus, TrustState, UserPresence};
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub msg_id: String,
    pub peer_id: String,
    pub incoming: bool,
    pub text: String,
    pub ts_ms: i64,
    pub status: AckStatus,
    pub reply_to: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredTransfer {
    pub task_id: String,
    pub peer_id: String,
    pub direction: String,
    pub file_name: String,
    pub item_count: usize,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub status: TransferStatus,
    pub saved_path: Option<String>,
    pub updated_at_ms: i64,
}

/// SQLite-backed persistence for trusted peers, chat history, settings, and resumable transfers.
#[derive(Clone)]
pub struct LocalStore {
    pool: SqlitePool,
}

impl LocalStore {
    pub async fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let url = format!("sqlite://{}?mode=rwc", db_path.display());
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect(&url)
            .await?;
        let store = Self { pool };
        store.migrate().await?;
        Ok(store)
    }

    async fn migrate(&self) -> Result<()> {
        sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS trusted_peers (
                endpoint_id TEXT PRIMARY KEY,
                nickname TEXT NOT NULL,
                os TEXT NOT NULL,
                fingerprint TEXT NOT NULL,
                auto_accept_files INTEGER NOT NULL DEFAULT 0,
                paired_at_ms INTEGER NOT NULL,
                last_seen_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS messages (
                msg_id TEXT PRIMARY KEY,
                peer_id TEXT NOT NULL,
                incoming INTEGER NOT NULL,
                text TEXT NOT NULL,
                ts_ms INTEGER NOT NULL,
                status TEXT NOT NULL,
                reply_to TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_messages_peer_ts ON messages(peer_id, ts_ms);
            CREATE TABLE IF NOT EXISTS transfers (
                task_id TEXT PRIMARY KEY,
                peer_id TEXT NOT NULL,
                direction TEXT NOT NULL,
                total_bytes INTEGER NOT NULL,
                bytes_done INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL,
                items_json TEXT NOT NULL,
                target_dir TEXT,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS file_index (
                blake3_hex TEXT PRIMARY KEY,
                file_path TEXT NOT NULL,
                size INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            "#,
        )
        .execute(&self.pool)
        .await?;

        // `ALTER TABLE` cannot be made idempotent with IF NOT EXISTS, so check first. Records
        // cleared from the transfer queue keep their row: chat image previews look up
        // `target_dir` here.
        let cleared_column: Option<(i64,)> =
            sqlx::query_as("SELECT 1 FROM pragma_table_info('transfers') WHERE name = 'cleared'")
                .fetch_optional(&self.pool)
                .await?;
        if cleared_column.is_none() {
            sqlx::query("ALTER TABLE transfers ADD COLUMN cleared INTEGER NOT NULL DEFAULT 0")
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    pub async fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let row: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key = ?1")
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| r.0))
    }

    pub async fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO settings (key, value) VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = excluded.value
            "#,
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn upsert_trusted_peer(&self, peer: &PeerInfo, now_ms: i64) -> Result<()> {
        let os = format!("{:?}", peer.os).to_lowercase();
        sqlx::query(
            r#"
            INSERT INTO trusted_peers (endpoint_id, nickname, os, fingerprint, auto_accept_files, paired_at_ms, last_seen_ms)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
            ON CONFLICT(endpoint_id) DO UPDATE SET
                nickname = excluded.nickname,
                os = excluded.os,
                auto_accept_files = excluded.auto_accept_files,
                last_seen_ms = excluded.last_seen_ms
            "#,
        )
        .bind(&peer.endpoint_id)
        .bind(&peer.nickname)
        .bind(os)
        .bind(&peer.fingerprint)
        .bind(peer.auto_accept_files as i64)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn remove_trusted_peer(&self, endpoint_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM trusted_peers WHERE endpoint_id = ?1")
            .bind(endpoint_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn list_trusted_peers(&self) -> Result<Vec<PeerInfo>> {
        let rows: Vec<(String, String, String, String, i64, i64)> = sqlx::query_as(
            "SELECT endpoint_id, nickname, os, fingerprint, auto_accept_files, last_seen_ms FROM trusted_peers ORDER BY last_seen_ms DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(
                |(endpoint_id, nickname, os, fingerprint, auto_accept, last_seen_ms)| PeerInfo {
                    endpoint_id,
                    nickname,
                    os: match os.as_str() {
                        "windows" => DeviceOs::Windows,
                        "macos" => DeviceOs::MacOs,
                        "linux" => DeviceOs::Linux,
                        _ => DeviceOs::Unknown,
                    },
                    ip_hint: None,
                    online: false,
                    trust_state: TrustState::Trusted,
                    auto_accept_files: auto_accept != 0,
                    last_seen_ms,
                    fingerprint,
                    presence: UserPresence::Online,
                    status_text: String::new(),
                },
            )
            .collect())
    }

    pub async fn save_message(&self, msg: &StoredMessage) -> Result<()> {
        let status = serde_json::to_string(&msg.status)?
            .trim_matches('"')
            .to_string();
        sqlx::query(
            r#"
            INSERT INTO messages (msg_id, peer_id, incoming, text, ts_ms, status, reply_to)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ON CONFLICT(msg_id) DO UPDATE SET status = excluded.status
            "#,
        )
        .bind(&msg.msg_id)
        .bind(&msg.peer_id)
        .bind(msg.incoming as i64)
        .bind(&msg.text)
        .bind(msg.ts_ms)
        .bind(status)
        .bind(&msg.reply_to)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn update_message_status(&self, msg_id: &str, status: AckStatus) -> Result<()> {
        let status_str = serde_json::to_string(&status)?
            .trim_matches('"')
            .to_string();
        sqlx::query("UPDATE messages SET status = ?1 WHERE msg_id = ?2")
            .bind(status_str)
            .bind(msg_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn list_messages(&self, peer_id: &str, limit: i64) -> Result<Vec<StoredMessage>> {
        let mut rows: Vec<(String, String, i64, String, i64, String, Option<String>)> =
            sqlx::query_as(
                r#"
            SELECT msg_id, peer_id, incoming, text, ts_ms, status, reply_to
            FROM messages
            WHERE peer_id = ?1
            ORDER BY ts_ms DESC
            LIMIT ?2
            "#,
            )
            .bind(peer_id)
            .bind(limit)
            .fetch_all(&self.pool)
            .await?;

        rows.reverse();
        Ok(rows_to_messages(rows))
    }

    pub async fn search_messages(
        &self,
        peer_id: &str,
        query: &str,
        limit: i64,
    ) -> Result<Vec<StoredMessage>> {
        let pattern = format!("%{}%", query.trim());
        let rows: Vec<(String, String, i64, String, i64, String, Option<String>)> = sqlx::query_as(
            r#"
            SELECT msg_id, peer_id, incoming, text, ts_ms, status, reply_to
            FROM messages
            WHERE peer_id = ?1 AND text LIKE ?2
            ORDER BY ts_ms DESC
            LIMIT ?3
            "#,
        )
        .bind(peer_id)
        .bind(pattern)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows_to_messages(rows))
    }

    pub async fn clear_messages(&self, peer_id: &str) -> Result<u64> {
        let done = sqlx::query("DELETE FROM messages WHERE peer_id = ?1")
            .bind(peer_id)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected())
    }

    pub async fn upsert_transfer(&self, record: &StoredTransfer) -> Result<()> {
        let status_str = serde_json::to_string(&record.status)?
            .trim_matches('"')
            .to_string();
        let meta_json = serde_json::json!({
            "file_name": record.file_name,
            "item_count": record.item_count,
        })
        .to_string();
        sqlx::query(
            r#"
            INSERT INTO transfers (
                task_id, peer_id, direction, total_bytes, bytes_done, status, items_json, target_dir, updated_at_ms
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(task_id) DO UPDATE SET
                bytes_done = excluded.bytes_done,
                status = excluded.status,
                items_json = excluded.items_json,
                target_dir = COALESCE(excluded.target_dir, transfers.target_dir),
                updated_at_ms = excluded.updated_at_ms
            "#,
        )
        .bind(&record.task_id)
        .bind(&record.peer_id)
        .bind(&record.direction)
        .bind(record.total_bytes as i64)
        .bind(record.bytes_done as i64)
        .bind(status_str)
        .bind(meta_json)
        .bind(&record.saved_path)
        .bind(record.updated_at_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn update_transfer_state(
        &self,
        task_id: &str,
        status: TransferStatus,
        bytes_done: Option<u64>,
        saved_path: Option<&str>,
        now_ms: i64,
    ) -> Result<()> {
        let status_str = serde_json::to_string(&status)?
            .trim_matches('"')
            .to_string();
        sqlx::query(
            r#"
            UPDATE transfers
            SET status = CASE
                    WHEN status IN ('completed', 'rejected', 'cancelled', 'failed')
                         AND ?1 IN ('offered', 'pending', 'transferring', 'paused')
                    THEN status
                    ELSE ?1
                END,
                bytes_done = COALESCE(?2, bytes_done),
                target_dir = COALESCE(?3, target_dir),
                updated_at_ms = ?4
            WHERE task_id = ?5
            "#,
        )
        .bind(status_str)
        .bind(bytes_done.map(|v| v as i64))
        .bind(saved_path)
        .bind(now_ms)
        .bind(task_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Load transfer records. `include_cleared` is for callers that resolve chat attachments,
    /// which must still find records the user removed from the transfer queue.
    pub async fn list_transfers(
        &self,
        peer_id: Option<&str>,
        limit: i64,
        include_cleared: bool,
    ) -> Result<Vec<StoredTransfer>> {
        type TransferRow = (
            String,
            String,
            String,
            i64,
            i64,
            String,
            String,
            Option<String>,
            i64,
        );
        let cleared_filter = if include_cleared {
            ""
        } else {
            "AND cleared = 0"
        };
        let rows: Vec<TransferRow> = if let Some(pid) = peer_id {
            sqlx::query_as(&format!(
                r#"
                SELECT task_id, peer_id, direction, total_bytes, bytes_done, status, items_json, target_dir, updated_at_ms
                FROM transfers
                WHERE peer_id = ?1 {cleared_filter}
                ORDER BY updated_at_ms DESC
                LIMIT ?2
                "#
            ))
            .bind(pid)
            .bind(limit)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query_as(&format!(
                r#"
                SELECT task_id, peer_id, direction, total_bytes, bytes_done, status, items_json, target_dir, updated_at_ms
                FROM transfers
                WHERE 1 = 1 {cleared_filter}
                ORDER BY updated_at_ms DESC
                LIMIT ?1
                "#
            ))
            .bind(limit)
            .fetch_all(&self.pool)
            .await?
        };

        Ok(rows
            .into_iter()
            .map(
                |(
                    task_id,
                    peer_id,
                    direction,
                    total_bytes,
                    bytes_done,
                    status,
                    items_json,
                    saved_path,
                    updated_at_ms,
                )| {
                    let parsed_status = serde_json::from_str(&format!("\"{status}\""))
                        .unwrap_or(TransferStatus::Completed);
                    let meta: serde_json::Value =
                        serde_json::from_str(&items_json).unwrap_or_default();
                    let file_name = meta
                        .get("file_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("文件")
                        .to_string();
                    let item_count =
                        meta.get("item_count").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
                    StoredTransfer {
                        task_id,
                        peer_id,
                        direction,
                        file_name,
                        item_count,
                        bytes_done: bytes_done.max(0) as u64,
                        total_bytes: total_bytes.max(0) as u64,
                        status: parsed_status,
                        saved_path,
                        updated_at_ms,
                    }
                },
            )
            .collect())
    }

    pub async fn clear_transfers(&self, peer_id: &str) -> Result<u64> {
        let done = sqlx::query("DELETE FROM transfers WHERE peer_id = ?1")
            .bind(peer_id)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected())
    }

    /// Hide finished records from the transfer queue without deleting them. Returns how many
    /// rows changed, so a record that is still running (or unknown) is left untouched.
    pub async fn mark_transfers_cleared(&self, task_ids: &[String]) -> Result<u64> {
        let mut changed = 0u64;
        for task_id in task_ids {
            let done = sqlx::query(
                "UPDATE transfers SET cleared = 1
                 WHERE task_id = ?1 AND cleared = 0
                 AND status IN ('completed', 'cancelled', 'rejected')",
            )
            .bind(task_id)
            .execute(&self.pool)
            .await?;
            changed += done.rows_affected();
        }
        Ok(changed)
    }

    pub async fn is_known_transfer_path(&self, path: &str) -> Result<bool> {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT 1 FROM transfers WHERE target_dir = ?1 LIMIT 1")
                .bind(path)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.is_some())
    }

    pub async fn index_file(
        &self,
        blake3_hex: &str,
        file_path: &Path,
        size: u64,
        now_ms: i64,
    ) -> Result<()> {
        sqlx::query(
            r#"
            INSERT INTO file_index (blake3_hex, file_path, size, updated_at_ms)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(blake3_hex) DO UPDATE SET
                file_path = excluded.file_path,
                size = excluded.size,
                updated_at_ms = excluded.updated_at_ms
            "#,
        )
        .bind(blake3_hex)
        .bind(file_path.to_string_lossy().to_string())
        .bind(size as i64)
        .bind(now_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn lookup_indexed_file(
        &self,
        blake3_hex: &str,
        expected_size: u64,
    ) -> Result<Option<std::path::PathBuf>> {
        let row: Option<(String, i64)> =
            sqlx::query_as("SELECT file_path, size FROM file_index WHERE blake3_hex = ?1")
                .bind(blake3_hex)
                .fetch_optional(&self.pool)
                .await?;
        if let Some((path_str, size)) = row {
            let pb = std::path::PathBuf::from(path_str);
            if size as u64 == expected_size && pb.is_file() {
                return Ok(Some(pb));
            }
        }
        Ok(None)
    }
}

fn rows_to_messages(
    rows: Vec<(String, String, i64, String, i64, String, Option<String>)>,
) -> Vec<StoredMessage> {
    rows.into_iter()
        .map(
            |(msg_id, peer_id, incoming, text, ts_ms, status, reply_to)| {
                let parsed_status =
                    serde_json::from_str(&format!("\"{status}\"")).unwrap_or(AckStatus::Sent);
                StoredMessage {
                    msg_id,
                    peer_id,
                    incoming: incoming != 0,
                    text,
                    ts_ms,
                    status: parsed_status,
                    reply_to,
                }
            },
        )
        .collect()
}
