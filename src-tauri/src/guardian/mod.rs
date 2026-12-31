mod history;
mod signal;
mod store;
#[cfg(test)]
mod tests;

use crate::{AppState, app_server, models::ManagedAccount, process_manager, vault};
use history::{History, Status, Turn};
use rusqlite::params;
use serde::Serialize;
use signal::Signal;
use std::sync::Mutex;
use std::{
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use store::{Store, Watch};
use tauri::Manager;
use uuid::Uuid;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn history() -> Result<History, String> {
    History::open(&app_server::current_codex_home()?)
        .map_err(|_| "无法读取 Codex 会话库，请检查桌面版及数据库版本".into())
}
fn current() -> Result<String, String> {
    app_server::read_account_id(&app_server::current_codex_home()?)
        .ok_or_else(|| "无法确认当前账号，请先登录".into())
}
fn db_error(e: rusqlite::Error) -> String {
    format!("守护数据读取失败：{e}")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    id: String,
    title: String,
    on_quota: bool,
    on_switch: bool,
    note: String,
    due: i64,
}

fn summary(status: &Status) -> &'static str {
    match status {
        Status::Limited => signal::LIMITED,
        Status::Interrupted => signal::STOPPED,
        Status::Running => signal::RUNNING,
        Status::Completed => signal::COMPLETED,
        Status::Other => "其他异常，请手动检查",
    }
}

const PAGE_SIZE: usize = 12;

#[derive(Serialize)]
pub struct Event {
    thread: String,
    at: i64,
    detail: String,
}
#[tauri::command]
pub async fn guardian_events() -> Result<Vec<Event>, String> {
    let store = Store::open()?;
    let mut stmt = store
        .0
        .prepare("SELECT thread,at,detail FROM events ORDER BY id DESC LIMIT 500")
        .map_err(db_error)?;
    stmt.query_map([], |row| {
        Ok(Event {
            thread: row.get(0)?,
            at: row.get(1)?,
            detail: row.get(2)?,
        })
    })
    .map_err(db_error)?
    .collect::<rusqlite::Result<Vec<_>>>()
    .map_err(db_error)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskPage {
    rows: Vec<Row>,
    total: usize,
    watched: usize,
    page_size: usize,
}

#[tauri::command]
pub async fn guardian_list(
    query: String,
    only_watched: bool,
    page: u32,
) -> Result<TaskPage, String> {
    let watches = Store::open()?.watches().map_err(db_error)?;
    let h = history();
    if watches.is_empty()
        && let Err(e) = &h
    {
        return Err(e.clone());
    }
    list_page(h.as_ref().ok(), watches, query.trim(), only_watched, page)
}

fn list_page(
    h: Option<&History>,
    watches: Vec<Watch>,
    query: &str,
    only_watched: bool,
    page: u32,
) -> Result<TaskPage, String> {
    let watches: std::collections::HashMap<_, _> =
        watches.iter().map(|w| (w.thread.as_str(), w)).collect();
    let offset = page as usize * PAGE_SIZE;
    let (total, items) = if let Some(h) = h {
        let filter =
            only_watched.then(|| serde_json::json!(watches.keys().collect::<Vec<_>>()).to_string());
        h.threads(query, filter.as_deref(), offset, PAGE_SIZE)
            .map_err(db_error)?
    } else {
        let mut ids: Vec<_> = watches.keys().filter(|id| id.contains(query)).collect();
        ids.sort_unstable();
        (
            ids.len(),
            ids.into_iter()
                .skip(offset)
                .take(PAGE_SIZE)
                .map(|id| (id.to_string(), "无法读取会话库".into()))
                .collect(),
        )
    };
    let mut rows = Vec::with_capacity(items.len());
    for (id, title) in items {
        let watch = watches.get(id.as_str());
        let turn = h
            .map(|h| h.latest(&id))
            .transpose()
            .map_err(db_error)?
            .flatten();
        let note = match turn {
            None if h.is_none() => "守护暂停，请检查 Codex 版本".into(),
            None => "暂无轮次或会话不可用".into(),
            Some(t) => watch
                .filter(|w| !w.note.is_empty())
                .map(|w| w.note.clone())
                .unwrap_or_else(|| summary(&t.status).to_string()),
        };
        rows.push(Row {
            id,
            title,
            on_quota: watch.is_some_and(|w| w.on_quota),
            on_switch: watch.is_some_and(|w| w.on_switch),
            note,
            due: watch.map_or(0, |w| w.due),
        });
    }
    Ok(TaskPage {
        rows,
        total,
        watched: watches.len(),
        page_size: PAGE_SIZE,
    })
}

#[tauri::command]
pub fn guardian_signal(state: tauri::State<'_, Mutex<Signal>>) -> Signal {
    *state.lock().unwrap_or_else(|e| e.into_inner())
}

#[tauri::command]
pub async fn guardian_set(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    on_quota: bool,
    on_switch: bool,
) -> Result<(), String> {
    let _lock = state
        .operation_lock
        .try_lock()
        .map_err(|_| "正在查询额度或切换账号，请稍后重试")?;
    let store = Store::open()?;
    // Disabling a trigger must work even when the thread is archived or Codex is unavailable.
    if let Some(old) = store
        .watches()
        .map_err(db_error)?
        .iter()
        .find(|w| w.thread == id)
        && (on_quota || on_switch)
        && (!on_quota || old.on_quota)
        && (!on_switch || old.on_switch)
    {
        store.0.execute("UPDATE watches SET on_quota=?, on_switch=?, switched=CASE WHEN ? THEN switched END,
            note='',due=0 WHERE thread=?",params![on_quota,on_switch,on_switch,id]).map_err(db_error)?;
        Signal::read(&store, None).publish(&app);
        return Ok(());
    }
    if on_quota || on_switch {
        if Uuid::parse_str(&id).is_err() || history()?.latest(&id).map_err(db_error)?.is_none() {
            return Err("没有可守护的桌面会话".into());
        }
        store
            .0
            .execute(
                "INSERT INTO watches(thread,account,on_quota,on_switch) VALUES(?,?,?,?)
            ON CONFLICT(thread) DO UPDATE SET account=excluded.account,on_quota=excluded.on_quota,
            on_switch=excluded.on_switch,due=0,note='',switched=CASE
                WHEN excluded.on_switch AND account=excluded.account THEN switched END",
                params![id, current()?, on_quota, on_switch],
            )
            .map_err(db_error)?;
    } else {
        store
            .0
            .execute("DELETE FROM watches WHERE thread=?", [id])
            .map_err(db_error)?;
    }
    Signal::read(&store, None).publish(&app);
    Ok(())
}

// Captured under the same operation lock as the switch. Failed switches never arm a recovery.
pub fn before_switch() -> Result<Vec<(String, String)>, String> {
    let watches = Store::open()?.watches().map_err(db_error)?;
    if !watches.iter().any(|w| w.on_switch)
        || crate::settings::load_user_settings()?.guardian_paused
    {
        return Ok(vec![]);
    }
    let h = history()?;
    let account = current()?;
    snapshot(&h, watches, &account)
}

fn snapshot(
    h: &History,
    watches: Vec<Watch>,
    account: &str,
) -> Result<Vec<(String, String)>, String> {
    let mut running = vec![];
    for w in watches {
        if w.on_switch
            && w.account == account
            && let Some(t) = h.latest(&w.thread).map_err(db_error)?
            && (matches!(t.status, Status::Running | Status::Limited)
                || (t.status == Status::Interrupted && w.switched.as_ref() == Some(&t.id)))
            && !h.queued(&w.thread).map_err(db_error)?
        {
            running.push((w.thread, t.id));
        }
    }
    Ok(running)
}

pub fn after_switch(
    app: &tauri::AppHandle,
    account: &str,
    running: Vec<(String, String)>,
) -> Result<(), String> {
    let mut store = Store::open()?;
    record_switch(&mut store, account, running)?;
    Signal::read(&store, None).publish(app);
    Ok(())
}

fn record_switch(
    store: &mut Store,
    account: &str,
    running: Vec<(String, String)>,
) -> Result<(), String> {
    let tx = store.0.transaction().map_err(db_error)?;
    tx.execute(
        "UPDATE watches SET account=?,switched=NULL,due=0,note=? WHERE on_switch=1",
        [account, signal::CHECK_SWITCH],
    )
    .map_err(db_error)?;
    for (id, turn) in running {
        tx.execute(
            "UPDATE watches SET switched=?,due=? WHERE thread=? AND on_switch=1",
            params![turn, now() + 10, id],
        )
        .map_err(db_error)?;
    }
    tx.commit().map_err(db_error)
}

fn eligible(w: &Watch, t: &Turn) -> bool {
    (w.on_quota && t.status == Status::Limited)
        || (w.on_switch
            && w.switched.as_deref() == Some(&t.id)
            && matches!(
                t.status,
                Status::Interrupted | Status::Running | Status::Limited
            ))
}

fn quota(account: &ManagedAccount, time: i64) -> Result<(), (&'static str, i64)> {
    let (Some(short), Some(week)) = (&account.five_hour, &account.weekly) else {
        return Err(("额度信息不完整", time + 120));
    };
    let mut blocked = false;
    let mut next = time + 120;
    for win in [short, week] {
        if win.remaining_percent <= 0.0 {
            blocked = true;
            if let Some(reset) = win.resets_at.filter(|r| *r > time) {
                next = next.min(reset + 3);
            }
        }
    }
    if blocked {
        Err((signal::WAITING, next))
    } else {
        Ok(())
    }
}

fn send(id: &str, marker: &str) -> Result<(), String> {
    let settings = crate::settings::load_user_settings()?;
    let prompt = if settings.continuation.is_empty() {
        format!(
            "上轮因额度限制或手动切换账号中断。请先核对原任务、现有文件和执行进度，继续未完成的工作，避免重复操作。若已完成请报告结果。\n[{marker}]"
        )
    } else {
        format!("{}\n[{marker}]", settings.continuation)
    };
    queue_message(&app_server::current_codex_home()?, id, &prompt)
}

fn queue_message(home: &std::path::Path, id: &str, prompt: &str) -> Result<(), String> {
    let mut child = Command::new(app_server::find_codex_executable()?)
        .args(["queue", "--thread", id, "--message", prompt, "--resume"])
        .env("CODEX_HOME", home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        if let Some(exit) = child.try_wait().map_err(|e| e.to_string())? {
            return if exit.success() {
                Ok(())
            } else {
                Err("队列命令失败".into())
            };
        }
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("队列超时".into());
        }
        thread::sleep(Duration::from_millis(150));
    }
}

fn inspect(store: &Store, h: &History, w: &Watch, time: i64) -> rusqlite::Result<Option<Turn>> {
    let Some(t) = h.latest(&w.thread)? else {
        store.note(w, "会话不可用，请检查原会话", 0)?;
        return Ok(None);
    };
    let last = store.last_attempt(&w.thread)?;
    if let Some((turn, marker, sent)) = &last
        && turn == &t.id
    {
        let note = if h.queued_marker(&w.thread, marker)? {
            "已排队，若未启动请打开原会话"
        } else if w.note.starts_with("投递异常") {
            "投递异常，请检查原会话"
        } else if time - *sent < 45 {
            signal::CONFIRMING
        } else {
            "投递未确认，请检查原会话，不会重复发送"
        };
        store.note(w, note, 0)?;
        return Ok(None);
    }
    let resumed = if let Some((_, marker, _)) = &last {
        h.delivered(&w.thread, &t.id, marker)?
    } else {
        false
    };
    if w.switched.is_some() && w.switched.as_ref() != Some(&t.id) {
        store.0.execute(
            "UPDATE watches SET switched=NULL,due=0 WHERE thread=? AND switched=?",
            params![w.thread, w.switched],
        )?;
        return Ok(None);
    }
    if !eligible(w, &t) {
        let note = if resumed && t.status == Status::Running {
            signal::RESUMED
        } else {
            summary(&t.status)
        };
        store.note(w, note, 0)?;
        return Ok(None);
    }
    if h.queued(&w.thread)? {
        store.note(w, "已有消息排队，暂停续跑", 0)?;
        return Ok(None);
    }
    if w.due > time {
        return Ok(None);
    }
    // Bound repeated quota failures even if the usage API reports stale positive values.
    if resumed
        && let Some((_, _, sent)) = last
        && time - sent < 300
        && w.switched.is_none()
    {
        store.note(w, signal::RETRY, sent + 300)?;
        return Ok(None);
    }
    if resumed && w.switched.is_none() {
        let recent: i64 = store.0.query_row(
            "SELECT count(*) FROM attempts WHERE thread=? AND sent>?",
            params![w.thread, time - 3600],
            |r| r.get(0),
        )?;
        if recent >= 3 {
            store.note(w, signal::BACKOFF, time + 3600)?;
            return Ok(None);
        }
    }
    Ok(Some(t))
}

fn check(app: &tauri::AppHandle) -> Result<Signal, String> {
    let store = Store::open()?;
    let watches = store.watches().map_err(db_error)?;
    if watches.is_empty() || crate::settings::load_user_settings()?.guardian_paused {
        return Ok(Signal::summarize(&watches, None));
    }
    let h = history()?;
    run_cycle(
        &store,
        &h,
        watches,
        || {
            if !process_manager::is_codex_running() {
                Err("等待 Codex Desktop 启动")
            } else {
                app_server::current_codex_home()
                    .and_then(app_server::query_home)
                    .map_err(|_| "额度查询失败")
            }
        },
        current,
        |id, marker| {
            Signal::read(&store, Some(id)).publish(app);
            send(id, marker)
        },
    )?;
    Ok(Signal::read(&store, None))
}

fn run_cycle(
    store: &Store,
    h: &History,
    watches: Vec<Watch>,
    read_quota: impl FnOnce() -> Result<ManagedAccount, &'static str>,
    active: impl Fn() -> Result<String, String>,
    deliver: impl Fn(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    let mut pending = vec![];
    for w in watches {
        match inspect(store, h, &w, now()) {
            Ok(Some(t)) => pending.push((w, t)),
            Ok(None) => (),
            Err(_) => store
                .note(&w, "会话读取失败，等待复查", 0)
                .map_err(db_error)?,
        }
    }
    if pending.is_empty() {
        return Ok(());
    }
    let live = read_quota();
    for (w, t) in pending {
        let time = now();
        let ready = match &live {
            Err(reason) => Err((*reason, time + 60)),
            Ok(a) if a.id != w.account || active().ok().as_ref() != Some(&w.account) => {
                Err(("账号不匹配，请重新开启守护", time + 120))
            }
            Ok(a) => quota(a, time),
        };
        if let Err((signal::WAITING, _)) = ready
            && !w.on_quota
        {
            store
                .0
                .execute(
                    "UPDATE watches SET switched=NULL,due=0,note='新账号额度不足' WHERE thread=?",
                    [&w.thread],
                )
                .map_err(db_error)?;
            continue;
        }
        if let Err((note, next)) = ready {
            store.note(&w, note, next).map_err(db_error)?;
            continue;
        }
        // Revalidate after the network call. Never act on a superseded turn or queued input.
        if h.latest(&w.thread).map_err(db_error)?.as_ref() != Some(&t)
            || h.queued(&w.thread).map_err(db_error)?
            || Uuid::parse_str(&w.thread).is_err()
        {
            continue;
        }
        let marker = format!("CAM-{}", Uuid::new_v4());
        if store.claim(&w, &t.id, &marker, time).map_err(db_error)? {
            let note = if deliver(&w.thread, &marker).is_ok() {
                signal::CONFIRMING
            } else {
                "投递异常，请检查原会话"
            };
            store.note(&w, note, 0).map_err(db_error)?;
        }
    }
    Ok(())
}

pub fn start(app: tauri::AppHandle) {
    let initial = Store::open()
        .map(|s| Signal::read(&s, None))
        .unwrap_or_else(|_| Signal::unavailable());
    app.manage(Mutex::new(initial));
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_secs(5));
            let state = app.state::<AppState>();
            if let Ok(_guard) = state.operation_lock.try_lock()
                && !vault::has_switch_journal()
            {
                check(&app)
                    .unwrap_or_else(|e| {
                        eprintln!("任务守护暂停：{e}");
                        Signal::unavailable()
                    })
                    .publish(&app);
            }
        }
    });
}
