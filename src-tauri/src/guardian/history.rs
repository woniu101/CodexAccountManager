use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::path::Path;

pub struct History {
    catalog: Connection,
    turns: Connection,
    queue: Connection,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Status {
    Running,
    Limited,
    Interrupted,
    Completed,
    Other,
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Turn {
    pub id: String,
    pub status: Status,
}

impl History {
    pub fn open(home: &Path) -> rusqlite::Result<Self> {
        // Reject a newer schema instead of acting on a stale database left by an upgrade.
        let read = |prefix: &str, version: u32| {
            let name = format!("{prefix}_{version}.sqlite");
            if std::fs::read_dir(home)
                .map_err(|_| rusqlite::Error::InvalidPath(home.into()))?
                .flatten()
                .any(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .strip_prefix(&format!("{prefix}_"))
                        .and_then(|s| s.strip_suffix(".sqlite"))
                        .and_then(|s| s.parse::<u32>().ok())
                        .is_some_and(|v| v > version)
                })
            {
                return Err(rusqlite::Error::InvalidPath(home.join(name)));
            }
            Connection::open_with_flags(home.join(name), OpenFlags::SQLITE_OPEN_READ_ONLY)
        };
        Ok(Self {
            catalog: read("state", 5)?,
            turns: read("thread_history", 1)?,
            queue: read("queue", 1)?,
        })
    }

    // Only the visible page needs per-thread turn lookups. Keep search literal
    // (including % and _) and include unavailable watches so they can be disabled.
    pub fn threads(
        &self,
        query: &str,
        watched: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> rusqlite::Result<(usize, Vec<(String, String)>)> {
        let source = if watched.is_some() {
            "SELECT w.value AS id, t.updated_at, coalesce(nullif(t.name,''),substr(t.title,1,100),'已归档或不可用') AS label
             FROM json_each(?1) w LEFT JOIN threads t ON t.id=w.value AND t.archived=0
             AND t.thread_source='user' AND t.originator='Codex Desktop'"
        } else {
            "SELECT id, updated_at, coalesce(nullif(name,''),substr(title,1,100),'') AS label
             FROM threads WHERE archived=0 AND thread_source='user' AND originator='Codex Desktop'
             AND ?1 IS NULL"
        };
        let sql = format!(
            "SELECT id,label FROM ({source}) WHERE ?2='' OR
            instr(lower(label),lower(?2))>0 OR instr(lower(id),lower(?2))>0"
        );
        let total = self.catalog.query_row(
            &format!("SELECT count(*) FROM ({sql})"),
            rusqlite::params![watched, query],
            |r| r.get(0),
        )?;
        let rows = self
            .catalog
            .prepare(&format!(
                "{sql} ORDER BY updated_at DESC, id LIMIT ?3 OFFSET ?4"
            ))?
            .query_map(rusqlite::params![watched, query, limit, offset], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((total, rows))
    }

    pub fn latest(&self, thread: &str) -> rusqlite::Result<Option<Turn>> {
        if !self.catalog.query_row(
            "SELECT EXISTS(SELECT 1 FROM threads WHERE id=? AND archived=0
             AND thread_source='user' AND originator='Codex Desktop')",
            [thread],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(None);
        }
        self.turns
            .query_row(
                "SELECT turn_id,status,error_json FROM thread_turns WHERE thread_id=?
             ORDER BY rollout_ordinal DESC LIMIT 1",
                [thread],
                |r| {
                    let error = r
                        .get::<_, Option<String>>(2)?
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
                    let status = match r.get::<_, String>(1)?.as_str() {
                        "failed"
                            if error.as_ref().and_then(|e| e["codexErrorInfo"].as_str())
                                == Some("usageLimitExceeded") =>
                        {
                            Status::Limited
                        }
                        "inProgress" => Status::Running,
                        "interrupted" => Status::Interrupted,
                        "completed" => Status::Completed,
                        _ => Status::Other,
                    };
                    Ok(Turn {
                        id: r.get(0)?,
                        status,
                    })
                },
            )
            .optional()
    }

    pub fn queued(&self, thread: &str) -> rusqlite::Result<bool> {
        self.queue.query_row(
            "SELECT EXISTS(SELECT 1 FROM queued_items WHERE thread_id=?)",
            [thread],
            |r| r.get(0),
        )
    }

    pub fn queued_marker(&self, thread: &str, marker: &str) -> rusqlite::Result<bool> {
        self.queue.query_row(
            "SELECT EXISTS(SELECT 1 FROM queued_items WHERE thread_id=? AND instr(payload_json,?)>0)",
            [thread, marker],
            |r| r.get(0),
        )
    }

    pub fn delivered(&self, thread: &str, turn: &str, marker: &str) -> rusqlite::Result<bool> {
        self.turns.query_row(
            "SELECT EXISTS(SELECT 1 FROM thread_items WHERE thread_id=? AND turn_id=?
             AND item_type='userMessage' AND instr(item_json,?)>0)",
            [thread, turn, marker],
            |r| r.get(0),
        )
    }
}
