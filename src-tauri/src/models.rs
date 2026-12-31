use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub limit_id: String,
    pub used_percent: f64,
    pub remaining_percent: f64,
    pub window_duration_mins: u64,
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ManagedAccount {
    pub id: String,
    pub email: String,
    pub alias: Option<String>,
    pub plan_type: Option<String>,
    pub is_active: bool,
    pub credential_state: String,
    pub five_hour: Option<QuotaWindow>,
    pub weekly: Option<QuotaWindow>,
    pub extra_limits: Vec<QuotaWindow>,
    pub last_updated_at: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DashboardState {
    pub accounts: Vec<ManagedAccount>,
    pub codex_running: bool,
    pub refreshed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "status"
)]
pub enum LoginProgress {
    Idle,
    Waiting {
        user_code: Option<String>,
        verification_url: Option<String>,
        seconds_left: u64,
    },
    Duplicate {
        account: Box<ManagedAccount>,
    },
    Completed {
        account: Box<ManagedAccount>,
    },
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowPlacement {
    pub horizontal: String,
    pub vertical: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UserSettings {
    pub refresh_interval_minutes: Option<u64>,
    pub launch_at_login: bool,
    pub remember_position: bool,
    pub browser: String,
    pub private_login: bool,
    pub privacy: bool,
    pub sort_mode: String,
    pub account_order: Vec<String>,
    pub hover_ms: u64,
    pub collapse_ms: u64,
    pub pin_panel: bool,
    pub orb_size: u32,
    pub opacity: u32,
    pub low_quota: u32,
    pub guardian_halo: bool,
    pub orb_breathing: String,
    pub guardian_paused: bool,
    pub continuation: String,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            refresh_interval_minutes: Some(5),
            launch_at_login: false,
            remember_position: true,
            browser: "edge".into(),
            private_login: true,
            privacy: false,
            sort_mode: "manual".into(),
            account_order: vec![],
            hover_ms: 180,
            collapse_ms: 800,
            pin_panel: false,
            orb_size: 72,
            opacity: 100,
            low_quota: 10,
            guardian_halo: true,
            orb_breathing: "system".into(),
            guardian_paused: false,
            continuation: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LoginProgress, UserSettings};

    #[test]
    fn login_progress_never_exposes_browser_oauth_url() {
        let value = serde_json::to_value(LoginProgress::Waiting {
            user_code: None,
            verification_url: None,
            seconds_left: 300,
        })
        .expect("serialize login progress");
        assert_eq!(value["status"], "waiting");
        assert_eq!(value["secondsLeft"], 300);
        assert!(value.get("authUrl").is_none());
        assert!(value.get("auth_url").is_none());
    }

    #[test]
    fn refresh_settings_accept_legacy_custom_and_manual_values() {
        let legacy: UserSettings = serde_json::from_value(serde_json::json!({
            "refreshIntervalMinutes": 10,
            "launchAtLogin": false,
            "rememberPosition": true
        }))
        .expect("legacy settings");
        assert!(legacy.guardian_halo);
        assert_eq!(legacy.orb_breathing, "system");
        assert_eq!(legacy.refresh_interval_minutes, Some(10));

        let manual: UserSettings = serde_json::from_value(serde_json::json!({
            "refreshIntervalMinutes": null,
            "launchAtLogin": false,
            "rememberPosition": true
        }))
        .expect("manual settings");
        assert_eq!(manual.refresh_interval_minutes, None);

        let missing: UserSettings = serde_json::from_value(serde_json::json!({
            "launchAtLogin": false,
            "rememberPosition": true
        }))
        .expect("default settings");
        assert_eq!(missing.refresh_interval_minutes, Some(5));
    }
}
