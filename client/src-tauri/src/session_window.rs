//! 远程画面的窗口：主窗口（[`crate::CONSOLE`]）只放首页、固定大小；每连一台电脑开一个这样的窗口，
//! 能调大小、最大化、全屏。一台电脑一个窗口（label 是 `session-<控制码>`），再连同一台只是把它带到前台。
//!
//! 窗口里是同一个界面：初始化脚本里的 `window.__AIRHAND_SESSION__`（控制码、画质、配对码）让它只连这一台
//! （界面的 `client/src/lib/session-window.ts`）。它自己连一条控制台的 WebSocket（见 [`crate::console`]），
//! 连接、断开、重连、要配对码都在这个窗口里；连上之后记进我的设备，主窗口收到 devices-changed 重新读。
//! 开着哪些窗口告诉主窗口（sessions-changed），首页上显示哪台正连着。
//!
//! 关掉主窗口不影响开着的远程画面；控制台的窗口都关掉了才停下控制端服务（见 `on_console_destroyed`）。

use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager};
use tracing::warn;

use airhand_link::Problem;

use crate::{CONSOLE, build_console_window, set_console_service};

/// 远程画面窗口的 label 都以它开头，后面是 6 位控制码
const PREFIX: &str = "session-";

pub fn is_session(label: &str) -> bool {
    code_of(label).is_some()
}

fn code_of(label: &str) -> Option<&str> {
    let code = label.strip_prefix(PREFIX)?;
    valid_code(code).then_some(code)
}

fn valid_code(code: &str) -> bool {
    code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) && !code.starts_with('0')
}

/// 开着的远程画面窗口的控制码
fn open_codes(app: &AppHandle) -> Vec<String> {
    let mut codes: Vec<String> = app
        .webview_windows()
        .keys()
        .filter_map(|l| code_of(l).map(str::to_owned))
        .collect();
    codes.sort();
    codes
}

/// 远程画面的窗口开了或关了：告诉主窗口
pub fn changed(app: &AppHandle) {
    let _ = app.emit_to(CONSOLE, "sessions-changed", open_codes(app));
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenSession {
    code: String,
    /// 画质（界面的 QualitySettings，原样交给那个窗口的界面）
    settings: serde_json::Value,
    pairing: Option<String>,
}

/// 开着的远程画面窗口的控制码
#[tauri::command]
pub fn session_windows(app: AppHandle) -> Vec<String> {
    open_codes(&app)
}

/// 连接一台电脑：开它的窗口（已经开着就带到前台）
#[tauri::command]
pub async fn session_open(app: AppHandle, open: OpenSession) -> Result<(), Problem> {
    if !valid_code(&open.code) {
        return Err(Problem::failed("invalid control code"));
    }
    if open
        .pairing
        .as_ref()
        .is_some_and(|p| !(p.len() == 6 && p.bytes().all(|b| b.is_ascii_digit())))
    {
        return Err(Problem::failed("invalid pairing code"));
    }
    let label = format!("{PREFIX}{}", open.code);
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    // 主窗口开着时控制端服务已经在了；从别处打开（以后可能有）时也要启动它
    set_console_service(&app, true);
    let boot = serde_json::json!({
        "code": open.code,
        "settings": open.settings,
        "pairing": open.pairing,
    })
    .to_string();
    let title = format!("Airhand · {} {}", &open.code[..3], &open.code[3..]);
    // 在异步任务里建（Windows 上在主线程同步创建 WebView2 可能死锁）；命令本身已经是异步的
    let built = build_console_window(&app, &label, title, Some(boot));
    match built {
        Ok(w) => {
            let _ = w.set_focus();
            changed(&app);
            Ok(())
        }
        Err(e) => {
            warn!("can't open the session window: {e}");
            Err(Problem::failed(e.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_session_labels_with_a_code() {
        assert!(is_session("session-482913"));
        assert!(!is_session("session-082913"));
        assert!(!is_session("session-48291"));
        assert!(!is_session("session-48291a"));
        assert!(!is_session("main"));
        assert!(!is_session("popout-482913-a"));
    }
}
