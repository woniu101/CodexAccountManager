use super::store::{Store, Watch};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{Emitter, Manager};

// Existing installations persist these notes. Keep the mapping next to their definitions
// so the webview never parses log messages or requests conversation titles for the orb.
pub const LIMITED: &str = "额度耗尽";
pub const RUNNING: &str = "执行中";
pub const COMPLETED: &str = "本轮已完成";
pub const STOPPED: &str = "已停止";
pub const RESUMED: &str = "已恢复执行";
pub const CHECK_SWITCH: &str = "正在复核切号后的任务";
pub const CONFIRMING: &str = "正在确认投递";
pub const WAITING: &str = "等待额度恢复";
pub const RETRY: &str = "续跑后再次限额，稍后复查";
pub const BACKOFF: &str = "多次限额，1 小时后复查";

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Signal {
    pub watched: usize,
    pub waiting: usize,
    pub resuming: usize,
    pub attention: usize,
    pub unavailable: bool,
}

impl Signal {
    pub fn summarize(watches: &[Watch], sending: Option<&str>) -> Self {
        let mut result = Self {
            watched: watches.len(),
            ..Self::default()
        };
        for w in watches {
            match w.note.as_str() {
                _ if sending == Some(w.thread.as_str()) => result.resuming += 1,
                CONFIRMING => result.resuming += 1,
                CHECK_SWITCH if w.switched.is_some() => result.resuming += 1,
                WAITING | RETRY | BACKOFF => result.waiting += 1,
                LIMITED if w.on_quota => result.waiting += 1,
                "" | RUNNING | COMPLETED | STOPPED | RESUMED | CHECK_SWITCH => (),
                // Includes switch-only exhaustion, blocked delivery and inaccessible history.
                _ => result.attention += 1,
            }
        }
        result
    }

    pub fn unavailable() -> Self {
        Self {
            unavailable: true,
            ..Self::default()
        }
    }

    pub fn read(store: &Store, sending: Option<&str>) -> Self {
        store
            .watches()
            .map(|w| Self::summarize(&w, sending))
            .unwrap_or_else(|_| Self::unavailable())
    }

    pub fn publish(self, app: &tauri::AppHandle) {
        let state = app.state::<Mutex<Self>>();
        let mut last = state.lock().unwrap_or_else(|e| e.into_inner());
        if *last != self {
            *last = self;
            drop(last);
            let _ = app.emit("guardian-signal", self);
        }
    }
}
