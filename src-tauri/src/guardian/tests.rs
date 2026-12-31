use super::*;
use crate::models::QuotaWindow;
use rusqlite::Connection;
use std::{cell::Cell, path::PathBuf};

const ID: &str = "01234567-1234-1234-1234-123456789012";

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Fixture {
    fn new() -> Self {
        let f = Self(std::env::temp_dir().join(format!("cam-test-{}", Uuid::new_v4())));
        std::fs::create_dir(&f.0).unwrap();
        f.db("state_5")
            .execute_batch(&format!(
                "CREATE TABLE threads(id,name,title,archived,thread_source,originator,updated_at);
            INSERT INTO threads VALUES('{ID}','Example','',0,'user','Codex Desktop',1);
            INSERT INTO threads VALUES('hidden','Other','',0,'guardian_review','Codex Desktop',2);"
            ))
            .unwrap();
        f.db("thread_history_1")
            .execute_batch(
                "CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,rollout_ordinal);
            CREATE TABLE thread_items(thread_id,turn_id,item_type,item_json);",
            )
            .unwrap();
        f.db("queue_1")
            .execute_batch("CREATE TABLE queued_items(thread_id,payload_json);")
            .unwrap();
        f
    }

    fn db(&self, name: &str) -> Connection {
        Connection::open(self.0.join(format!("{name}.sqlite"))).unwrap()
    }
    fn history(&self) -> History {
        History::open(&self.0).unwrap()
    }
    fn store(&self) -> Store {
        Store::init(self.db("guardian")).unwrap()
    }
    fn arm(&self, quota: bool, switch: bool) {
        self.store()
            .0
            .execute(
                "INSERT INTO watches(thread,account,on_quota,on_switch) VALUES(?,'A',?,?)",
                params![ID, quota, switch],
            )
            .unwrap();
    }
    fn turn(&self, id: &str, status: &str, error: &str) {
        self.db("thread_history_1")
            .execute(
                "INSERT INTO thread_turns VALUES(?,?,?,?, (SELECT count(*) FROM thread_turns))",
                params![
                    ID,
                    id,
                    status,
                    serde_json::json!({"codexErrorInfo":error}).to_string()
                ],
            )
            .unwrap();
    }
    fn due(&self) {
        self.store()
            .0
            .execute("UPDATE watches SET due=0", [])
            .unwrap();
    }
    fn cycle(&self, account: ManagedAccount) -> usize {
        let store = self.store();
        let active = account.id.clone();
        let count = Cell::new(0);
        run_cycle(
            &store,
            &self.history(),
            store.watches().unwrap(),
            || Ok(account),
            || Ok(active.clone()),
            |id, marker| {
                assert_eq!(id, ID);
                assert!(marker.starts_with("CAM-"));
                assert!(self.store().last_attempt(ID).unwrap().is_some());
                count.set(count.get() + 1);
                Ok(())
            },
        )
        .unwrap();
        count.get()
    }
}

fn usage(id: &str, short: f64, weekly: f64) -> ManagedAccount {
    let window = |remaining_percent| {
        Some(QuotaWindow {
            remaining_percent,
            ..Default::default()
        })
    };
    ManagedAccount {
        id: id.into(),
        five_hour: window(short),
        weekly: window(weekly),
        ..Default::default()
    }
}

#[test]
fn both_windows_must_be_available_and_reset_time_only_schedules_checks() {
    let mut account = usage("A", 0., 80.);
    account.five_hour.as_mut().unwrap().resets_at = Some(150);
    assert_eq!(quota(&account, 100).unwrap_err().1, 153);
    assert!(quota(&account, 170).is_err());
    assert!(quota(&usage("A", 90., 0.), 100).is_err());
    account.weekly = None;
    assert!(quota(&account, 100).is_err());
}

#[test]
fn early_reset_sends_once_across_restart_and_confirms_marker() {
    let f = Fixture::new();
    assert_eq!(f.history().threads("", None, 0, PAGE_SIZE).unwrap().0, 1);
    f.turn("t", "failed", "usageLimitExceeded");
    assert_eq!(f.cycle(usage("A", 100., 90.)), 0);
    f.arm(true, false);
    assert_eq!(f.cycle(usage("A", 0., 90.)), 0);
    assert_eq!(f.cycle(usage("A", 100., 90.)), 0);
    assert_eq!(Signal::read(&f.store(), None).waiting, 1);
    let in_flight = Signal::read(&f.store(), Some(ID));
    assert_eq!((in_flight.waiting, in_flight.resuming), (0, 1));
    f.due();
    assert_eq!(f.cycle(usage("A", 100., 90.)), 1);
    assert_eq!(Signal::read(&f.store(), None).resuming, 1);
    assert_eq!(f.cycle(usage("A", 100., 90.)), 0);
    let (_, marker, _) = f.store().last_attempt(ID).unwrap().unwrap();
    f.turn("t2", "inProgress", "");
    f.db("thread_history_1")
        .execute(
            "INSERT INTO thread_items VALUES(?,'t2','userMessage',?)",
            [ID, &marker],
        )
        .unwrap();
    assert_eq!(f.cycle(usage("A", 99., 88.)), 0);
    assert_eq!(f.store().watches().unwrap()[0].note, "已恢复执行");
    let s = Signal::read(&f.store(), None);
    assert_eq!(
        (s.watched, s.waiting, s.resuming, s.attention),
        (1, 0, 0, 0)
    );
}

#[test]
fn only_verified_switch_can_resume_the_snapshotted_running_turn() {
    let f = Fixture::new();
    f.arm(false, true);
    f.turn("t", "inProgress", "");
    let mut store = f.store();
    let saved = snapshot(&f.history(), store.watches().unwrap(), "A").unwrap();
    f.db("thread_history_1")
        .execute("UPDATE thread_turns SET status='interrupted'", [])
        .unwrap();
    assert_eq!(f.cycle(usage("B", 80., 90.)), 0);
    record_switch(&mut store, "B", saved).unwrap();
    assert_eq!(Signal::read(&store, None).resuming, 1);
    f.due();
    assert_eq!(f.cycle(usage("B", 80., 90.)), 1);
    assert_eq!(f.cycle(usage("B", 80., 90.)), 0);
}

#[test]
fn switch_only_ignores_quota_until_manual_switch() {
    let f = Fixture::new();
    f.arm(false, true);
    f.turn("t", "failed", "usageLimitExceeded");
    assert_eq!(f.cycle(usage("A", 80., 90.)), 0);
    let mut store = f.store();
    let saved = snapshot(&f.history(), store.watches().unwrap(), "A").unwrap();
    record_switch(&mut store, "B", saved).unwrap();
    assert_eq!(Signal::read(&store, None).resuming, 1);
    f.due();
    assert_eq!(f.cycle(usage("B", 80., 90.)), 1);
}

#[test]
fn quota_only_does_not_follow_new_account() {
    let f = Fixture::new();
    f.arm(true, false);
    f.turn("t", "failed", "usageLimitExceeded");
    record_switch(&mut f.store(), "B", vec![]).unwrap();
    assert_eq!(f.cycle(usage("B", 80., 90.)), 0);
    assert_eq!(f.store().watches().unwrap()[0].account, "A");
}

#[test]
fn stop_completion_unknown_error_queue_and_new_input_block_dispatch() {
    let f = Fixture::new();
    f.arm(true, true);
    for (id, status) in [("t1", "interrupted"), ("t2", "completed"), ("t3", "failed")] {
        f.turn(id, status, "other");
        assert_eq!(f.cycle(usage("A", 80., 90.)), 0);
        assert!(
            snapshot(&f.history(), f.store().watches().unwrap(), "A")
                .unwrap()
                .is_empty()
        );
    }
    f.turn("t4", "failed", "usageLimitExceeded");
    f.db("queue_1")
        .execute("INSERT INTO queued_items(thread_id) VALUES(?)", [ID])
        .unwrap();
    assert_eq!(f.cycle(usage("A", 80., 90.)), 0);
    f.db("queue_1")
        .execute("DELETE FROM queued_items", [])
        .unwrap();
    let store = f.store();
    run_cycle(
        &store,
        &f.history(),
        store.watches().unwrap(),
        || {
            f.turn("t5", "inProgress", "");
            Ok(usage("A", 80., 90.))
        },
        || Ok("A".into()),
        |_, _| panic!("superseded"),
    )
    .unwrap();
}

#[test]
fn uncertain_delivery_and_disabled_guard_never_resend() {
    let f = Fixture::new();
    f.arm(true, true);
    f.turn("t", "failed", "usageLimitExceeded");
    let store = f.store();
    run_cycle(
        &store,
        &f.history(),
        store.watches().unwrap(),
        || Ok(usage("A", 80., 90.)),
        || Ok("A".into()),
        |_, _| Err("timeout".into()),
    )
    .unwrap();
    assert_eq!(f.cycle(usage("A", 80., 90.)), 0);
    assert_eq!(Signal::read(&store, None).attention, 1);
    let w = store.watches().unwrap().remove(0);
    store.0.execute("DELETE FROM watches", []).unwrap();
    assert!(!store.claim(&w, "other", "marker", now()).unwrap());
}

#[test]
fn incompatible_schema_fails_closed() {
    let f = Fixture::new();
    drop(f.db("thread_history_2"));
    assert!(History::open(&f.0).is_err());
}

#[test]
fn paged_catalog_filters_titles_ids_and_retains_missing_watches() {
    let f = Fixture::new();
    f.arm(true, false);
    let mut db = f.db("state_5");
    let tx = db.transaction().unwrap();
    for i in 0..1000 {
        tx.execute(
            "INSERT INTO threads VALUES(?,?, '',0,'user','Codex Desktop',?)",
            params![Uuid::new_v4().to_string(), format!("历史_{i}"), i + 5],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    let h = f.history();
    let page = |q: &str, only, index| {
        list_page(Some(&h), f.store().watches().unwrap(), q, only, index).unwrap()
    };
    let first = page("", false, 0);
    assert_eq!(first.total, 1001);
    assert_eq!(first.rows.len(), 12);
    assert_eq!(first.rows[0].title, "历史_999");
    assert_eq!(page("", false, 1).rows[0].title, "历史_987");
    assert_eq!(page("历史_99", false, 0).total, 11);
    assert_eq!(page("%", false, 0).total, 0);
    assert_eq!(page(ID, false, 0).total, 1);
    assert_eq!(page("EXAMPLE", true, 0).rows[0].id, ID);
    assert_eq!(page("", true, 0).total, 1);
    db.execute("UPDATE threads SET archived=1 WHERE id=?", [ID])
        .unwrap();
    assert_eq!(page("", true, 0).rows[0].title, "已归档或不可用");
}

#[test]
fn events_are_bounded_and_do_not_log_private_data() {
    let f = Fixture::new();
    f.arm(true, true);
    let store = f.store();
    store
        .0
        .execute_batch(
            "WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<510)
        INSERT INTO events(thread,detail) SELECT 'task',x FROM n",
        )
        .unwrap();
    assert_eq!(
        store
            .0
            .query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        500
    );
    store.0.execute("DELETE FROM watches", []).unwrap();
    assert_eq!(
        store
            .0
            .query_row(
                "SELECT detail FROM events ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "已关闭守护"
    );
}

#[test]
#[ignore = "Read-only compatibility check for a local Codex Desktop installation"]
fn installed_desktop_read_only() {
    let h = history().unwrap();
    let (_, threads) = h.threads("", None, 0, 12).unwrap();
    assert!(!threads.is_empty());
    let mut count = 0;
    for (id, _) in threads {
        if let Some(t) = h.latest(&id).unwrap() {
            h.queued(&id).unwrap();
            h.queued_marker(&id, "CAM-integration-test-only").unwrap();
            h.delivered(&id, &t.id, "CAM-integration-test-only")
                .unwrap();
            count += 1;
        }
    }
    assert!(count > 0);
}

#[test]
fn signal_includes_every_page_and_counts_each_thread_once() {
    let f = Fixture::new();
    let store = f.store();
    assert_eq!(Signal::read(&store, None).watched, 0);
    for (i, note) in [
        signal::RUNNING,
        signal::RESUMED,
        signal::STOPPED,
        signal::COMPLETED,
        signal::WAITING,
        signal::RETRY,
        signal::BACKOFF,
        signal::CONFIRMING,
        signal::CHECK_SWITCH,
        "",
        "",
        "",
        "",
        "投递异常，请检查原会话",
        "已排队，若未启动请打开原会话",
        "账号不匹配，请重新开启守护",
    ]
    .iter()
    .enumerate()
    {
        store
            .0
            .execute(
                "INSERT INTO watches(thread,account,on_quota,on_switch,note) VALUES(?,'A',1,1,?)",
                params![i.to_string(), note],
            )
            .unwrap();
    }
    let s = Signal::read(&store, None);
    assert_eq!(
        (s.watched, s.waiting, s.resuming, s.attention),
        (16, 3, 1, 3)
    );
}

#[test]
fn inaccessible_watches_and_switch_only_limits_require_attention() {
    let f = Fixture::new();
    f.arm(false, true);
    f.turn("t", "failed", "usageLimitExceeded");
    assert_eq!(f.cycle(usage("A", 0., 80.)), 0);
    assert_eq!(Signal::read(&f.store(), None).attention, 1);
    f.db("state_5")
        .execute("UPDATE threads SET archived=1", [])
        .unwrap();
    assert_eq!(f.cycle(usage("A", 100., 80.)), 0);
    let s = Signal::read(&f.store(), None);
    assert_eq!((s.attention, s.resuming, s.waiting), (1, 0, 0));
}
