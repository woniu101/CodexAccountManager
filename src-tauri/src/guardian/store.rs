use crate::vault;
use rusqlite::{Connection, OptionalExtension, params};

pub struct Store(pub Connection);

pub struct Watch {
    pub thread: String,
    pub account: String,
    pub on_quota: bool,
    pub on_switch: bool,
    pub switched: Option<String>,
    pub due: i64,
    pub note: String,
}

impl Store {
    pub fn open() -> Result<Self, String> {
        let dir = vault::app_data_dir()?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Self::init(Connection::open(dir.join("guardian.sqlite")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    }

    pub fn init(db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS watches(
                thread TEXT PRIMARY KEY, account TEXT NOT NULL, switched TEXT, on_quota INTEGER NOT NULL, on_switch INTEGER NOT NULL,
                due INTEGER NOT NULL DEFAULT 0, note TEXT NOT NULL DEFAULT '');
            CREATE TABLE IF NOT EXISTS attempts(
                thread TEXT NOT NULL, turn TEXT NOT NULL, marker TEXT NOT NULL, sent INTEGER NOT NULL,
                PRIMARY KEY(thread,turn));
            CREATE TABLE IF NOT EXISTS events(id INTEGER PRIMARY KEY,thread TEXT NOT NULL,
                at INTEGER NOT NULL DEFAULT (unixepoch()),detail TEXT NOT NULL);
            CREATE TRIGGER IF NOT EXISTS watch_new AFTER INSERT ON watches BEGIN
                INSERT INTO events(thread,detail) VALUES(new.thread,'已开启守护'); END;
            CREATE TRIGGER IF NOT EXISTS watch_off AFTER DELETE ON watches BEGIN
                INSERT INTO events(thread,detail) VALUES(old.thread,'已关闭守护'); END;
            CREATE TRIGGER IF NOT EXISTS watch_update AFTER UPDATE ON watches
                WHEN new.note<>old.note AND new.note<>'' BEGIN
                INSERT INTO events(thread,detail) VALUES(new.thread,new.note); END;
            CREATE TRIGGER IF NOT EXISTS watch_send AFTER INSERT ON attempts BEGIN
                INSERT INTO events(thread,detail) VALUES(new.thread,'尝试投递续跑消息'); END;
            CREATE TRIGGER IF NOT EXISTS event_limit AFTER INSERT ON events BEGIN
                DELETE FROM events WHERE id<=new.id-500; END;")?;
        Ok(Self(db))
    }

    pub fn watches(&self) -> rusqlite::Result<Vec<Watch>> {
        self.0
            .prepare("SELECT thread,account,switched,due,note,on_quota,on_switch FROM watches")?
            .query_map([], |r| {
                Ok(Watch {
                    thread: r.get(0)?,
                    account: r.get(1)?,
                    switched: r.get(2)?,
                    due: r.get(3)?,
                    note: r.get(4)?,
                    on_quota: r.get(5)?,
                    on_switch: r.get(6)?,
                })
            })?
            .collect()
    }

    pub fn note(&self, w: &Watch, note: &str, due: i64) -> rusqlite::Result<()> {
        if w.note != note || w.due != due {
            self.0.execute(
                "UPDATE watches SET note=?,due=? WHERE thread=? AND account=?",
                params![note, due, w.thread, w.account],
            )?;
        }
        Ok(())
    }

    pub fn last_attempt(&self, thread: &str) -> rusqlite::Result<Option<(String, String, i64)>> {
        self.0
            .query_row(
                "SELECT turn,marker,sent FROM attempts WHERE thread=? ORDER BY rowid DESC LIMIT 1",
                [thread],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
    }

    // Commit the claim BEFORE spawning Codex. A crash leaves an uncertain delivery, never a retry.
    pub fn claim(&self, w: &Watch, turn: &str, marker: &str, now: i64) -> rusqlite::Result<bool> {
        Ok(self.0.execute("INSERT OR IGNORE INTO attempts(thread,turn,marker,sent)
            SELECT thread,?,?,? FROM watches WHERE thread=? AND account=? AND switched IS ? AND on_quota=? AND on_switch=?",
            params![turn,marker,now,w.thread,w.account,w.switched,w.on_quota,w.on_switch])?==1)
    }
}
