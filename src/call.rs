use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallApp {
    FaceTime,
    Zalo,
    WeChat,
    Telegram,
    Discord,
    Messenger,
    WhatsApp,
    Other,
}

impl CallApp {
    pub fn display_name(self) -> &'static str {
        match self {
            CallApp::FaceTime => "FaceTime",
            CallApp::Zalo => "Zalo",
            CallApp::WeChat => "WeChat",
            CallApp::Telegram => "Telegram",
            CallApp::Discord => "Discord",
            CallApp::Messenger => "Messenger",
            CallApp::WhatsApp => "WhatsApp",
            CallApp::Other => "Call",
        }
    }

    pub fn process_name(self) -> &'static str {
        match self {
            CallApp::FaceTime => "FaceTime",
            CallApp::Zalo => "Zalo",
            CallApp::WeChat => "WeChat",
            CallApp::Telegram => "Telegram",
            CallApp::Discord => "Discord",
            CallApp::Messenger => "Messenger",
            CallApp::WhatsApp => "WhatsApp",
            CallApp::Other => "",
        }
    }

    /// Signature brand RGB (0.0..=1.0) for the caller avatar ring & subtle badge accent.
    pub fn brand_rgb(self) -> (f64, f64, f64) {
        match self {
            CallApp::FaceTime => (0.188, 0.820, 0.345), // Apple Green #30D158
            CallApp::Zalo => (0.0, 0.408, 1.0),         // Zalo Blue #0068FF
            CallApp::WeChat => (0.027, 0.757, 0.376),   // WeChat Green #07C160
            CallApp::Telegram => (0.165, 0.671, 0.933), // Telegram Sky #2AABEE
            CallApp::Discord => (0.345, 0.396, 0.949),  // Discord Blurple #5865F2
            CallApp::Messenger => (0.0, 0.518, 1.0),    // Messenger Blue #0084FF
            CallApp::WhatsApp => (0.145, 0.827, 0.400), // WhatsApp Green #25D366
            CallApp::Other => (0.188, 0.820, 0.345),
        }
    }

    fn from_tag(tag: &str) -> Self {
        let lower = tag.to_ascii_lowercase();
        if lower.contains("zalo") {
            CallApp::Zalo
        } else if lower.contains("wechat") || lower.contains("weixin") {
            CallApp::WeChat
        } else if lower.contains("telegram") {
            CallApp::Telegram
        } else if lower.contains("discord") {
            CallApp::Discord
        } else if lower.contains("messenger") || lower.contains("facebook") {
            CallApp::Messenger
        } else if lower.contains("whatsapp") {
            CallApp::WhatsApp
        } else if lower.contains("facetime") {
            CallApp::FaceTime
        } else {
            CallApp::Other
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPhase {
    Idle,
    Ringing,
    Active,
}

#[derive(Debug, Clone)]
pub struct CallState {
    pub phase: CallPhase,
    pub app: CallApp,
    pub caller_name: String,
    pub subtitle: String,
    pub is_muted: bool,
    pub is_simulated: bool,
    pub started_at: Option<Instant>,
    pub ring_started_at: Option<Instant>,
}

impl Default for CallState {
    fn default() -> Self {
        Self {
            phase: CallPhase::Idle,
            app: CallApp::FaceTime,
            caller_name: String::new(),
            subtitle: String::new(),
            is_muted: false,
            is_simulated: false,
            started_at: None,
            ring_started_at: None,
        }
    }
}

impl CallState {
    pub fn duration_formatted(&self) -> String {
        let secs = self.started_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
        let m = secs / 60;
        let s = secs % 60;
        format!("{m:02}:{s:02}")
    }

    pub fn initials(&self) -> String {
        let parts: Vec<&str> = self.caller_name.split_whitespace().collect();
        match parts.as_slice() {
            [] => "?".to_string(),
            [only] => only.chars().take(2).collect::<String>().to_uppercase(),
            [first, .., last] => {
                let a = first.chars().next().unwrap_or('?');
                let b = last.chars().next().unwrap_or(' ');
                format!("{a}{b}").to_uppercase()
            }
        }
    }
}

pub struct CallManager {
    state: Arc<Mutex<CallState>>,
}

impl CallManager {
    pub fn new() -> Arc<Self> {
        let mgr = Arc::new(Self {
            state: Arc::new(Mutex::new(CallState::default())),
        });

        // Background watcher for Zalo, WeChat, Telegram, Discord, WhatsApp, Messenger, FaceTime
        let st = Arc::clone(&mgr.state);
        thread::spawn(move || loop {
            if crate::island::is_system_asleep() {
                thread::sleep(Duration::from_secs(2));
                continue;
            }
            let is_sim = st.lock().map(|g| g.is_simulated).unwrap_or(false);
            if !is_sim {
                if let Some((app, caller, sub)) = detect_incoming_call() {
                    if let Ok(mut g) = st.lock() {
                        if g.phase == CallPhase::Idle {
                            g.phase = CallPhase::Ringing;
                            g.app = app;
                            g.caller_name = caller;
                            g.subtitle = sub;
                            g.is_muted = false;
                            g.is_simulated = false;
                            g.ring_started_at = Some(Instant::now());
                            g.started_at = None;
                        }
                    }
                } else if let Ok(mut g) = st.lock() {
                    if !g.is_simulated && g.phase == CallPhase::Ringing {
                        if g.ring_started_at
                            .map(|t| t.elapsed() > Duration::from_secs(3))
                            .unwrap_or(true)
                        {
                            *g = CallState::default();
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(1200));
        });

        mgr
    }

    pub fn snapshot(&self) -> CallState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn accept(&self) {
        let (app, is_sim) = {
            let Ok(mut g) = self.state.lock() else { return };
            if g.phase != CallPhase::Ringing {
                return;
            }
            g.phase = CallPhase::Active;
            g.started_at = Some(Instant::now());
            (g.app, g.is_simulated)
        };
        play_sound("/System/Library/Sounds/Pop.aiff");
        if !is_sim {
            perform_call_action(app, true);
        }
    }

    pub fn decline_or_end(&self) {
        let (app, is_sim) = {
            let Ok(mut g) = self.state.lock() else { return };
            let a = g.app;
            let s = g.is_simulated;
            *g = CallState::default();
            (a, s)
        };
        play_sound("/System/Library/Sounds/Tink.aiff");
        if !is_sim {
            perform_call_action(app, false);
        }
    }

    pub fn toggle_mute(&self) {
        if let Ok(mut g) = self.state.lock() {
            if g.phase == CallPhase::Active {
                g.is_muted = !g.is_muted;
            }
        }
    }
}

/// Detects incoming calls from Zalo, WeChat, Telegram, Discord, WhatsApp, Messenger, FaceTime, and Browsers.
fn detect_incoming_call() -> Option<(CallApp, String, String)> {
    // 1. Check macOS NotificationCenter banners & running social app call windows in one fast AppleScript
    let script = r#"
set callKeywords to {"incoming call", "cuộc gọi đến", "đang gọi", "is calling", "voice call", "video call", "zalo call", "telegram call", "语音通话", "视频通话", "facetime"}

tell application "System Events"
    -- A. Inspect NotificationCenter alerts (catches FaceTime, Zalo, WeChat, Telegram, Discord, WhatsApp, Messenger)
    if exists process "NotificationCenter" then
        tell process "NotificationCenter"
            repeat with w in windows
                try
                    set wName to (name of w as string)
                    set lowName to do shell script "printf %s " & quoted form of wName & " | tr '[:upper:]' '[:lower:]'"
                    repeat with kw in callKeywords
                        if lowName contains (kw as string) then
                            return "NOTIF|||" & wName
                        end if
                    end repeat
                end try
            end repeat
        end tell
    end if

    -- B. Inspect running social/calling desktop app windows
    set targetApps to {"Zalo", "WeChat", "Telegram", "Discord", "WhatsApp", "Messenger", "FaceTime"}
    repeat with appName in targetApps
        if exists process (appName as string) then
            tell process (appName as string)
                repeat with w in windows
                    try
                        set wTitle to (name of w as string)
                        if wTitle is not "" then
                            set lowTitle to do shell script "printf %s " & quoted form of wTitle & " | tr '[:upper:]' '[:lower:]'"
                            repeat with kw in callKeywords
                                if lowTitle contains (kw as string) then
                                    return (appName as string) & "|||" & wTitle
                                end if
                            end repeat
                        end if
                    end try
                end repeat
            end tell
        end if
    end repeat
end tell
return ""
"#;

    if let Some(raw) = run_osascript(script) {
        if let Some((tag, title)) = raw.split_once("|||") {
            let app = if tag == "NOTIF" {
                CallApp::from_tag(title)
            } else {
                CallApp::from_tag(tag)
            };
            let caller = clean_caller_name(title, app);
            let sub = format!("{} · Cuộc gọi đến", app.display_name());
            return Some((app, caller, sub));
        }
    }

    // 2. Check Browser tabs (Chrome / Brave / Safari) for Messenger / Facebook / Google Meet calls
    for browser in ["Google Chrome", "Brave Browser", "Safari"] {
        if !is_running(browser) {
            continue;
        }
        let bscript = if browser == "Safari" {
            r#"
tell application "Safari"
    if (count of windows) is 0 then return ""
    repeat with w in windows
        repeat with tb in tabs of w
            set u to URL of tb
            if u contains "messenger.com" or u contains "facebook.com" then
                set t to name of tb
                if t contains "calling" or t contains "đang gọi" or t contains "Cuộc gọi" then
                    return t
                end if
            end if
        end repeat
    end repeat
    return ""
end tell
"#
            .to_string()
        } else {
            format!(
                r#"
tell application "{browser}"
    if (count of windows) is 0 then return ""
    repeat with w in windows
        repeat with tb in tabs of w
            set u to URL of tb
            if u contains "messenger.com" or u contains "facebook.com" then
                set t to title of tb
                if t contains "calling" or t contains "đang gọi" or t contains "Cuộc gọi" then
                    return t
                end if
            end if
        end repeat
    end repeat
    return ""
end tell
"#
            )
        };

        if let Some(title) = run_osascript(&bscript) {
            let caller = clean_caller_name(&title, CallApp::Messenger);
            return Some((
                CallApp::Messenger,
                caller,
                format!("Messenger · {browser}"),
            ));
        }
    }

    None
}

fn clean_caller_name(raw: &str, app: CallApp) -> String {
    let mut s = raw.trim().to_string();
    for noise in [
        " - Incoming Call",
        "Incoming Call",
        "Cuộc gọi đến",
        "đang gọi cho bạn",
        "đang gọi",
        "is calling you",
        "is calling",
        "Voice Call",
        "Video Call",
        "Zalo Call",
        "Telegram Call",
        " | Messenger",
        " - Messenger",
        " - Zalo",
        " - WeChat",
        " - Discord",
    ] {
        s = s.replace(noise, "");
    }
    let cleaned = s.trim_matches(|c: char| c.is_whitespace() || c == '-' || c == '|' || c == ':');
    if cleaned.is_empty() {
        app.display_name().to_string()
    } else {
        cleaned.to_string()
    }
}

/// Attempts to accept or decline the call in macOS NotificationCenter or the app's call window.
fn perform_call_action(app: CallApp, accept: bool) {
    let proc_name = app.process_name().to_string();
    thread::spawn(move || {
        let btn_names = if accept {
            r#"{"Accept", "Answer", "Nghe", "Trả lời", "Chấp nhận", "Join", "接听"}"#
        } else {
            r#"{"Decline", "Reject", "End", "Từ chối", "Kết thúc", "Hang Up", "拒绝", "挂断"}"#
        };

        let script = format!(
            r#"
set btnLabels to {btn_names}
tell application "System Events"
    -- Try NotificationCenter first
    if exists process "NotificationCenter" then
        tell process "NotificationCenter"
            repeat with w in windows
                repeat with lbl in btnLabels
                    try
                        click button (lbl as string) of w
                        return
                    end try
                end repeat
            end repeat
        end tell
    end if

    -- Then try the calling app's window directly
    if "{proc_name}" is not "" and (exists process "{proc_name}") then
        tell process "{proc_name}"
            if {accept} then set frontmost to true
            repeat with w in windows
                repeat with lbl in btnLabels
                    try
                        click button (lbl as string) of w
                        return
                    end try
                end repeat
            end repeat
        end tell
    end if
end tell
"#
        );
        let _ = run_osascript(&script);
    });
}

fn is_running(name: &str) -> bool {
    Command::new("pgrep")
        .args(["-xq", name])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn run_osascript(script: &str) -> Option<String> {
    let out = Command::new("osascript").args(["-e", script]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn play_sound(path: &'static str) {
    thread::spawn(move || {
        let _ = Command::new("afplay").arg(path).status();
    });
}
