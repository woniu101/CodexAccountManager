use crate::{AppState, PendingLogin, models::LoginProgress};
use serde_json::Value;
use std::{path::PathBuf, process::Command, time::Duration};
use tauri_plugin_opener::OpenerExt;

pub struct Authorization {
    pub url: String,
    pub code: Option<String>,
    pub id: String,
}

impl Authorization {
    pub fn parse(result: &Value, device: bool) -> Result<Self, String> {
        let field = |key: &str| {
            result
                .get(key)
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .map(String::from)
                .ok_or_else(|| format!("登录响应缺少 {key}，请检查 Codex 版本"))
        };
        let url = field(if device { "verificationUrl" } else { "authUrl" })?;
        let parsed = tauri::Url::parse(&url).map_err(|_| "授权地址无效")?;
        if parsed.scheme() != "https"
            || !matches!(
                parsed.host_str(),
                Some(
                    "auth.openai.com" | "chatgpt.com" | "auth.chatgpt.com" | "platform.openai.com"
                )
            )
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.port().is_some()
        {
            return Err("授权地址不属于受支持的官方登录站点".into());
        }
        Ok(Self {
            url,
            code: if device {
                Some(field("userCode")?)
            } else {
                None
            },
            id: field("loginId")?,
        })
    }
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(if self.code.is_some() { 900 } else { 300 })
    }
}

impl PendingLogin {
    pub fn progress(&self) -> LoginProgress {
        LoginProgress::Waiting {
            user_code: self.auth.code.clone(),
            verification_url: self.auth.code.as_ref().map(|_| self.auth.url.clone()),
            seconds_left: self
                .auth
                .timeout()
                .saturating_sub(self.started_at.elapsed())
                .as_secs(),
        }
    }
}

fn browser_command(browser: &str, private: bool, url: &str) -> Result<Command, String> {
    let (path, flag) = match browser {
        "chrome" => (r"Google\Chrome\Application\chrome.exe", "--incognito"),
        "edge" => (r"Microsoft\Edge\Application\msedge.exe", "--inprivate"),
        _ => return Err("请选择 Chrome 或 Edge".into()),
    };
    let executable = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join(path))
        .find(|p| p.is_absolute() && p.is_file())
        .ok_or("未找到所选浏览器，请换用其他浏览器")?;
    let mut cmd = Command::new(executable);
    if private {
        cmd.arg(flag);
    }
    cmd.arg(url);
    Ok(cmd)
}

// Never accept an arbitrary URL or executable path from the renderer.
#[tauri::command]
pub fn open_authorization(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    browser: String,
    private: bool,
) -> Result<(), String> {
    let url = {
        let lock = state.pending_login.lock().map_err(|_| "登录状态锁已损坏")?;
        let pending = lock.as_ref().ok_or("授权已结束，请重新发起")?;
        if pending.started_at.elapsed() >= pending.auth.timeout()
            || pending.completed_account.is_some()
        {
            return Err("授权已结束，请重试".into());
        }
        pending.auth.url.clone()
    };
    if browser == "default" && !private {
        return app
            .opener()
            .open_url(url, None::<&str>)
            .map_err(|_| "无法打开默认浏览器，请改选 Chrome 或 Edge".into());
    }
    let mut child = browser_command(&browser, private, &url)?
        .spawn()
        .map_err(|_| "浏览器启动失败，请更换浏览器")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn device_and_browser_use_separate_responses() {
        let device = json!({"loginId":"x","verificationUrl":"https://auth.openai.com/codex/device","userCode":"TEST"});
        assert_eq!(
            Authorization::parse(&device, true).unwrap().code.as_deref(),
            Some("TEST")
        );
        assert!(Authorization::parse(&device, false).is_err());
        let browser =
            json!({"loginId":"x","authUrl":"https://auth.openai.com/oauth/authorize?a=b&c=d"});
        assert!(
            Authorization::parse(&browser, false)
                .unwrap()
                .code
                .is_none()
        );
        for bad in [
            "http://chatgpt.com",
            "https://auth.openai.com.invalid",
            "file:///etc/test",
            "https://chatgpt.com@invalid.test",
        ] {
            assert!(Authorization::parse(&json!({"loginId":"x","authUrl":bad}), false).is_err());
        }
        assert!(browser_command("custom", true, "https://chatgpt.com").is_err());
    }
}
