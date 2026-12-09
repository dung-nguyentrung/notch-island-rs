use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaSource {
    None,
    Spotify,
    AppleMusic,
    Browser(&'static str),
    Demo,
}

impl MediaSource {
    pub fn label(&self) -> &'static str {
        match self {
            MediaSource::None => "",
            MediaSource::Spotify => "Spotify",
            MediaSource::AppleMusic => "Apple Music",
            MediaSource::Browser(name) => name,
            MediaSource::Demo => "Demo Mode",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NowPlaying {
    pub source: MediaSource,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub duration: f64,
    pub position: f64,
    pub playback_rate: f64,
    pub artwork_url: Option<String>,
    pub artwork_bytes: Option<Vec<u8>>,
    pub last_updated: Instant,
}

impl Default for NowPlaying {
    fn default() -> Self {
        Self {
            source: MediaSource::None,
            title: String::new(),
            artist: String::new(),
            is_playing: false,
            duration: 0.0,
            position: 0.0,
            playback_rate: 1.0,
            artwork_url: None,
            artwork_bytes: None,
            last_updated: Instant::now(),
        }
    }
}

impl NowPlaying {
    pub fn has_track(&self) -> bool {
        self.source != MediaSource::None && !self.title.is_empty()
    }

    /// Returns interpolated playback position for smooth progress bar movement.
    pub fn current_position(&self) -> f64 {
        if !self.is_playing || self.duration <= 0.0 {
            return self.position.clamp(0.0, self.duration.max(0.0));
        }
        let elapsed = self.last_updated.elapsed().as_secs_f64() * self.playback_rate.max(0.25);
        (self.position + elapsed).clamp(0.0, self.duration)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    SeekBy(f64),
    SeekTo(f64),
}

struct DemoTrack {
    title: &'static str,
    artist: &'static str,
    duration: f64,
}

const DEMO_TRACKS: &[DemoTrack] = &[
    DemoTrack {
        title: "Midnight City (Rust Remix)",
        artist: "M83 · Dynamic Island",
        duration: 243.0,
    },
    DemoTrack {
        title: "Blinding Lights",
        artist: "The Weeknd · After Hours",
        duration: 200.0,
    },
    DemoTrack {
        title: "Lofi Coding Beats",
        artist: "macOS Notch Radio",
        duration: 185.0,
    },
];

pub struct MediaManager {
    state: Arc<Mutex<NowPlaying>>,
    demo_mode: Arc<AtomicBool>,
    demo_index: Arc<Mutex<usize>>,
    demo_playing: Arc<AtomicBool>,
    demo_pos: Arc<Mutex<f64>>,
    demo_rate: Arc<Mutex<f64>>,
    demo_last_tick: Arc<Mutex<Instant>>,
}

impl MediaManager {
    pub fn new() -> Arc<Self> {
        let manager = Arc::new(Self {
            state: Arc::new(Mutex::new(NowPlaying::default())),
            demo_mode: Arc::new(AtomicBool::new(false)),
            demo_index: Arc::new(Mutex::new(0)),
            demo_playing: Arc::new(AtomicBool::new(true)),
            demo_pos: Arc::new(Mutex::new(42.0)),
            demo_rate: Arc::new(Mutex::new(1.0)),
            demo_last_tick: Arc::new(Mutex::new(Instant::now())),
        });

        let bg = Arc::clone(&manager);
        thread::spawn(move || {
            let mut cached_art_url: Option<String> = None;
            let mut cached_art_bytes: Option<Vec<u8>> = None;

            loop {
                if crate::island::is_system_asleep() {
                    thread::sleep(Duration::from_secs(2));
                    continue;
                }
                // Always poll real media; if a real track starts playing (YouTube, Spotify, Apple Music),
                // automatically exit Preview/Demo Mode and switch to the real track!
                let real_info = poll_system_media(&mut cached_art_url, &mut cached_art_bytes);
                let info = if real_info.has_track() {
                    if bg.demo_mode.load(Ordering::Relaxed) {
                        bg.demo_mode.store(false, Ordering::Relaxed);
                    }
                    real_info
                } else if bg.demo_mode.load(Ordering::Relaxed) {
                    bg.build_demo_state()
                } else {
                    real_info
                };

                if let Ok(mut guard) = bg.state.lock() {
                    *guard = info;
                }

                thread::sleep(Duration::from_millis(1200));
            }
        });

        manager
    }

    pub fn snapshot(&self) -> NowPlaying {
        if self.demo_mode.load(Ordering::Relaxed) {
            return self.build_demo_state();
        }
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn toggle_demo_mode(&self) -> bool {
        let next = !self.demo_mode.load(Ordering::Relaxed);
        self.demo_mode.store(next, Ordering::Relaxed);
        if next {
            self.demo_playing.store(true, Ordering::Relaxed);
            if let Ok(mut tick) = self.demo_last_tick.lock() {
                *tick = Instant::now();
            }
        }
        next
    }

    fn build_demo_state(&self) -> NowPlaying {
        let idx = self.demo_index.lock().map(|g| *g).unwrap_or(0) % DEMO_TRACKS.len();
        let track = &DEMO_TRACKS[idx];
        let playing = self.demo_playing.load(Ordering::Relaxed);

        let rate = self.demo_rate.lock().map(|g| *g).unwrap_or(1.0);
        let mut pos = self.demo_pos.lock().map(|g| *g).unwrap_or(0.0);
        if playing {
            if let Ok(mut tick) = self.demo_last_tick.lock() {
                let dt = tick.elapsed().as_secs_f64() * rate;
                *tick = Instant::now();
                pos += dt;
                if pos >= track.duration {
                    pos = 0.0;
                }
            }
            if let Ok(mut p) = self.demo_pos.lock() {
                *p = pos;
            }
        }

        NowPlaying {
            source: MediaSource::Demo,
            title: track.title.to_string(),
            artist: track.artist.to_string(),
            is_playing: playing,
            duration: track.duration,
            position: pos,
            playback_rate: rate,
            artwork_url: None,
            artwork_bytes: None,
            last_updated: Instant::now(),
        }
    }

    pub fn send_command(&self, cmd: MediaCommand) {
        if self.demo_mode.load(Ordering::Relaxed) {
            match cmd {
                MediaCommand::PlayPause => {
                    let was_playing = self.demo_playing.load(Ordering::Relaxed);
                    self.demo_playing.store(!was_playing, Ordering::Relaxed);
                    if let Ok(mut tick) = self.demo_last_tick.lock() {
                        *tick = Instant::now();
                    }
                }
                MediaCommand::Next => {
                    if let Ok(mut idx) = self.demo_index.lock() {
                        *idx = (*idx + 1) % DEMO_TRACKS.len();
                    }
                    if let Ok(mut p) = self.demo_pos.lock() {
                        *p = 0.0;
                    }
                    if let Ok(mut tick) = self.demo_last_tick.lock() {
                        *tick = Instant::now();
                    }
                }
                MediaCommand::Previous => {
                    if let Ok(mut idx) = self.demo_index.lock() {
                        *idx = (*idx + DEMO_TRACKS.len() - 1) % DEMO_TRACKS.len();
                    }
                    if let Ok(mut p) = self.demo_pos.lock() {
                        *p = 0.0;
                    }
                    if let Ok(mut tick) = self.demo_last_tick.lock() {
                        *tick = Instant::now();
                    }
                }
                MediaCommand::SeekBy(delta) => {
                    let idx = self.demo_index.lock().map(|g| *g).unwrap_or(0) % DEMO_TRACKS.len();
                    let dur = DEMO_TRACKS[idx].duration;
                    if let Ok(mut p) = self.demo_pos.lock() {
                        *p = (*p + delta).clamp(0.0, dur);
                    }
                    if let Ok(mut tick) = self.demo_last_tick.lock() {
                        *tick = Instant::now();
                    }
                }
                MediaCommand::SeekTo(target) => {
                    let idx = self.demo_index.lock().map(|g| *g).unwrap_or(0) % DEMO_TRACKS.len();
                    let dur = DEMO_TRACKS[idx].duration;
                    if let Ok(mut p) = self.demo_pos.lock() {
                        *p = target.clamp(0.0, dur);
                    }
                    if let Ok(mut tick) = self.demo_last_tick.lock() {
                        *tick = Instant::now();
                    }
                }
            }
            return;
        }

        let source = {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            let src = guard.source.clone();
            match cmd {
                MediaCommand::PlayPause => {
                    guard.position = guard.current_position();
                    guard.is_playing = !guard.is_playing;
                    guard.last_updated = Instant::now();
                }
                MediaCommand::SeekBy(delta) => {
                    let cur = guard.current_position();
                    let max_d = if guard.duration > 0.0 { guard.duration } else { 1e9 };
                    guard.position = (cur + delta).clamp(0.0, max_d);
                    guard.last_updated = Instant::now();
                }
                MediaCommand::SeekTo(target) => {
                    let max_d = if guard.duration > 0.0 { guard.duration } else { 1e9 };
                    guard.position = target.clamp(0.0, max_d);
                    guard.last_updated = Instant::now();
                }
                _ => {}
            }
            src
        };

        thread::spawn(move || match source {
            MediaSource::Spotify => match cmd {
                MediaCommand::PlayPause => {
                    let _ = run_osascript("tell application \"Spotify\" to playpause");
                }
                MediaCommand::Next => {
                    let _ = run_osascript("tell application \"Spotify\" to next track");
                }
                MediaCommand::Previous => {
                    let _ = run_osascript("tell application \"Spotify\" to previous track");
                }
                MediaCommand::SeekBy(d) => {
                    let _ = run_osascript(&format!(
                        "tell application \"Spotify\" to set player position to ((player position) + ({d}))"
                    ));
                }
                MediaCommand::SeekTo(t) => {
                    let _ = run_osascript(&format!(
                        "tell application \"Spotify\" to set player position to {t}"
                    ));
                }
            },
            MediaSource::AppleMusic => match cmd {
                MediaCommand::PlayPause => {
                    let _ = run_osascript("tell application \"Music\" to playpause");
                }
                MediaCommand::Next => {
                    let _ = run_osascript("tell application \"Music\" to next track");
                }
                MediaCommand::Previous => {
                    let _ = run_osascript("tell application \"Music\" to previous track");
                }
                MediaCommand::SeekBy(d) => {
                    let _ = run_osascript(&format!(
                        "tell application \"Music\" to set player position to ((player position) + ({d}))"
                    ));
                }
                MediaCommand::SeekTo(t) => {
                    let _ = run_osascript(&format!(
                        "tell application \"Music\" to set player position to {t}"
                    ));
                }
            },
            MediaSource::Browser(label) => {
                let app_name = match label {
                    "Chrome" => "Google Chrome",
                    "Brave" => "Brave Browser",
                    "Safari" => "Safari",
                    _ => "Google Chrome",
                };
                match cmd {
                    MediaCommand::SeekBy(d) => {
                        let js = format!(
                            "(() => {{ const v = document.querySelector('video,audio'); if (v) v.currentTime = Math.max(0, Math.min(v.duration || 1e9, v.currentTime + ({d}))); }})()"
                        );
                        let _ = run_browser_media_js(app_name, &js);
                    }
                    MediaCommand::SeekTo(t) => {
                        let js = format!(
                            "(() => {{ const v = document.querySelector('video,audio'); if (v) v.currentTime = Math.max(0, Math.min(v.duration || 1e9, {t})); }})()"
                        );
                        let _ = run_browser_media_js(app_name, &js);
                    }
                    MediaCommand::PlayPause => {
                        let js = "(() => { const v = document.querySelector('video,audio'); if (v) { if (v.paused) v.play(); else v.pause(); return 'ok'; } return ''; })()";
                        if run_browser_media_js(app_name, js).is_none() {
                            send_hid_media_key(cmd);
                        }
                    }
                    MediaCommand::Next | MediaCommand::Previous => {
                        send_hid_media_key(cmd);
                    }
                }
            }
            MediaSource::None => {
                if matches!(cmd, MediaCommand::PlayPause | MediaCommand::Next | MediaCommand::Previous) {
                    send_hid_media_key(cmd);
                }
            }
            MediaSource::Demo => {}
        });
    }
}

fn is_process_running(name: &str) -> bool {
    Command::new("pgrep")
        .args(["-xq", name])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn run_osascript(script: &str) -> Option<String> {
    let output = Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn poll_system_media(
    cached_art_url: &mut Option<String>,
    cached_art_bytes: &mut Option<Vec<u8>>,
) -> NowPlaying {
    // 1. Spotify
    if is_process_running("Spotify") {
        if let Some(mut info) = query_spotify() {
            attach_artwork(&mut info, cached_art_url, cached_art_bytes);
            return info;
        }
    }

    // 2. Apple Music
    if is_process_running("Music") {
        if let Some(mut info) = query_apple_music() {
            attach_artwork(&mut info, cached_art_url, cached_art_bytes);
            return info;
        }
    }

    // 3. Browser media tabs (Chrome / Brave / Safari)
    for (proc_name, app_name, label) in [
        ("Google Chrome", "Google Chrome", "Chrome"),
        ("Brave Browser", "Brave Browser", "Brave"),
        ("Safari", "Safari", "Safari"),
    ] {
        if is_process_running(proc_name) {
            if let Some(mut info) = query_browser(app_name, label) {
                attach_artwork(&mut info, cached_art_url, cached_art_bytes);
                return info;
            }
        }
    }

    NowPlaying::default()
}

fn query_spotify() -> Option<NowPlaying> {
    let script = r#"
tell application "Spotify"
    if player state is stopped then return ""
    set s to (player state as string)
    set t to name of current track
    set a to artist of current track
    set d to (duration of current track) / 1000
    set p to player position
    set art to artwork url of current track
    return s & "|||" & t & "|||" & a & "|||" & d & "|||" & p & "|||" & art
end tell
"#;
    let raw = run_osascript(script)?;
    let parts: Vec<&str> = raw.split("|||").collect();
    if parts.len() < 6 {
        return None;
    }
    Some(NowPlaying {
        source: MediaSource::Spotify,
        is_playing: parts[0].eq_ignore_ascii_case("playing"),
        title: parts[1].trim().to_string(),
        artist: parts[2].trim().to_string(),
        duration: parts[3].trim().replace(',', ".").parse().unwrap_or(0.0),
        position: parts[4].trim().replace(',', ".").parse().unwrap_or(0.0),
        playback_rate: 1.0,
        artwork_url: non_empty(parts[5]),
        artwork_bytes: None,
        last_updated: Instant::now(),
    })
}

fn query_apple_music() -> Option<NowPlaying> {
    let script = r#"
tell application "Music"
    if player state is stopped then return ""
    set s to (player state as string)
    set t to name of current track
    set a to artist of current track
    set d to duration of current track
    set p to player position
    return s & "|||" & t & "|||" & a & "|||" & d & "|||" & p
end tell
"#;
    let raw = run_osascript(script)?;
    let parts: Vec<&str> = raw.split("|||").collect();
    if parts.len() < 5 {
        return None;
    }
    Some(NowPlaying {
        source: MediaSource::AppleMusic,
        is_playing: parts[0].eq_ignore_ascii_case("playing"),
        title: parts[1].trim().to_string(),
        artist: parts[2].trim().to_string(),
        duration: parts[3].trim().replace(',', ".").parse().unwrap_or(0.0),
        position: parts[4].trim().replace(',', ".").parse().unwrap_or(0.0),
        playback_rate: 1.0,
        artwork_url: None,
        artwork_bytes: None,
        last_updated: Instant::now(),
    })
}

fn run_browser_media_js(app_name: &str, js: &str) -> Option<String> {
    let script = if app_name == "Safari" {
        format!(
            r#"
tell application "Safari"
    if (count of windows) is 0 then return ""
    repeat with w in windows
        repeat with tb in tabs of w
            set u to URL of tb
            if u contains "youtube.com/watch" or u contains "music.youtube.com" or u contains "open.spotify.com" or u contains "soundcloud.com" then
                return do JavaScript "{js}" in tb
            end if
        end repeat
    end repeat
    return ""
end tell
"#
        )
    } else {
        format!(
            r#"
tell application "{app_name}"
    if (count of windows) is 0 then return ""
    repeat with w in windows
        repeat with tb in tabs of w
            set u to URL of tb
            if u contains "youtube.com/watch" or u contains "music.youtube.com" or u contains "open.spotify.com" or u contains "soundcloud.com" then
                return execute tb javascript "{js}"
            end if
        end repeat
    end repeat
    return ""
end tell
"#
        )
    };
    run_osascript(&script)
}

fn query_browser(app_name: &str, label: &'static str) -> Option<NowPlaying> {
    let js = r#"(() => { const v = document.querySelector('video,audio'); if (!v) return ''; const st = v.paused ? 'paused' : 'playing'; const cur = isFinite(v.currentTime) ? v.currentTime : 0; const dur = isFinite(v.duration) ? v.duration : 0; const rt = isFinite(v.playbackRate) ? v.playbackRate : 1; return st + '|' + cur + '|' + dur + '|' + rt; })()"#;

    let script = if app_name == "Safari" {
        format!(
            r#"
tell application "Safari"
    if (count of windows) is 0 then return ""
    repeat with w in windows
        repeat with tb in tabs of w
            set u to URL of tb
            if u contains "youtube.com/watch" or u contains "music.youtube.com" or u contains "open.spotify.com" or u contains "soundcloud.com" then
                set mediaInfo to ""
                try
                    set mediaInfo to do JavaScript "{js}" in tb
                end try
                return (name of tb) & "|||" & u & "|||" & mediaInfo
            end if
        end repeat
    end repeat
    return ""
end tell
"#
        )
    } else {
        format!(
            r#"
tell application "{app_name}"
    if (count of windows) is 0 then return ""
    repeat with w in windows
        repeat with tb in tabs of w
            set u to URL of tb
            if u contains "youtube.com/watch" or u contains "music.youtube.com" or u contains "open.spotify.com" or u contains "soundcloud.com" then
                set mediaInfo to ""
                try
                    set mediaInfo to execute tb javascript "{js}"
                end try
                return (title of tb) & "|||" & u & "|||" & mediaInfo
            end if
        end repeat
    end repeat
    return ""
end tell
"#
        )
    };

    let raw = run_osascript(&script)?;
    let parts: Vec<&str> = raw.split("|||").collect();
    if parts.len() < 2 {
        return None;
    }

    let raw_title = parts[0].trim();
    let url = parts[1].trim();
    if raw_title.is_empty() {
        return None;
    }

    let mut is_playing = true;
    let mut position = 0.0_f64;
    let mut duration = 0.0_f64;
    let mut playback_rate = 1.0_f64;

    if let Some(media_str) = parts.get(2) {
        let mparts: Vec<&str> = media_str.trim().split('|').collect();
        if mparts.len() >= 3 {
            is_playing = mparts[0].eq_ignore_ascii_case("playing");
            position = mparts[1].replace(',', ".").parse::<f64>().unwrap_or(0.0);
            duration = mparts[2].replace(',', ".").parse::<f64>().unwrap_or(0.0);
            if let Some(rs) = mparts.get(3) {
                playback_rate = rs.replace(',', ".").parse::<f64>().unwrap_or(1.0);
            }
            if !position.is_finite() || position < 0.0 {
                position = 0.0;
            }
            if !duration.is_finite() || duration < 0.0 {
                duration = 0.0;
            }
            if !playback_rate.is_finite() || playback_rate < 0.25 || playback_rate > 4.0 {
                playback_rate = 1.0;
            }
        }
    }

    let (title, artist) = clean_browser_title(raw_title, label);
    let artwork_url = extract_youtube_thumb(url);

    Some(NowPlaying {
        source: MediaSource::Browser(label),
        title,
        artist,
        is_playing,
        duration,
        position,
        playback_rate,
        artwork_url,
        artwork_bytes: None,
        last_updated: Instant::now(),
    })
}

fn clean_browser_title(raw: &str, browser: &str) -> (String, String) {
    let mut cleaned = raw.trim().to_string();
    // Remove leading notification counts like "(3) "
    if cleaned.starts_with('(') {
        if let Some(end) = cleaned.find(") ") {
            if cleaned[1..end].chars().all(|c| c.is_ascii_digit()) {
                cleaned = cleaned[end + 2..].to_string();
            }
        }
    }

    for (suffix, site) in [
        (" - YouTube Music", "YouTube Music"),
        (" - YouTube", "YouTube"),
        (" | Spotify", "Spotify Web"),
        (" on SoundCloud", "SoundCloud"),
    ] {
        if let Some(stripped) = cleaned.strip_suffix(suffix) {
            return (stripped.trim().to_string(), format!("{site} · {browser}"));
        }
    }

    (cleaned, browser.to_string())
}

fn extract_youtube_thumb(url: &str) -> Option<String> {
    let idx = url.find("v=")?;
    let rest = &url[idx + 2..];
    let vid: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if vid.len() >= 8 {
        Some(format!("https://i.ytimg.com/vi/{vid}/mqdefault.jpg"))
    } else {
        None
    }
}

fn non_empty(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed == "missing value" {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn attach_artwork(
    info: &mut NowPlaying,
    cached_url: &mut Option<String>,
    cached_bytes: &mut Option<Vec<u8>>,
) {
    let Some(ref url) = info.artwork_url else {
        return;
    };

    if cached_url.as_deref() == Some(url.as_str()) {
        info.artwork_bytes = cached_bytes.clone();
        return;
    }

    if let Ok(output) = Command::new("curl")
        .args(["-sL", "--max-time", "3", url])
        .output()
    {
        if output.status.success() && !output.stdout.is_empty() {
            *cached_url = Some(url.clone());
            *cached_bytes = Some(output.stdout.clone());
            info.artwork_bytes = Some(output.stdout);
        }
    }
}

/// Sends a global macOS media key event via IOKit HID (works for Chrome, Safari, Spotify, Music, etc.).
fn send_hid_media_key(cmd: MediaCommand) {
    use std::ffi::c_void;

    const NX_KEYTYPE_PLAY: u32 = 16;
    const NX_KEYTYPE_NEXT: u32 = 17;
    const NX_KEYTYPE_PREVIOUS: u32 = 18;
    const NX_SYSDEFINED: u32 = 14;
    const NX_SUBTYPE_AUX_CONTROL_BUTTONS: i16 = 8;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct IOGPoint {
        x: i16,
        y: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NXEventDataCompound {
        reserved: i16,
        sub_type: i16,
        misc_l: [i32; 11],
    }

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOServiceMatching(name: *const i8) -> *mut c_void;
        fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
        fn IOServiceOpen(
            service: u32,
            owning_task: u32,
            conn_type: u32,
            connect: *mut u32,
        ) -> i32;
        fn IOServiceClose(connect: u32) -> i32;
        fn IOObjectRelease(object: u32) -> i32;
        fn IOHIDPostEvent(
            connect: u32,
            event_type: u32,
            location: IOGPoint,
            event_data: *const NXEventDataCompound,
            event_data_version: u32,
            event_flags: u32,
            options: u32,
        ) -> i32;
    }

    extern "C" {
        fn mach_task_self() -> u32;
    }

    let key_code = match cmd {
        MediaCommand::PlayPause => NX_KEYTYPE_PLAY,
        MediaCommand::Next => NX_KEYTYPE_NEXT,
        MediaCommand::Previous => NX_KEYTYPE_PREVIOUS,
        _ => return,
    };

    unsafe {
        let matching = IOServiceMatching(c"IOHIDSystem".as_ptr());
        if matching.is_null() {
            return;
        }
        let service = IOServiceGetMatchingService(0, matching);
        if service == 0 {
            return;
        }
        let mut connect: u32 = 0;
        if IOServiceOpen(service, mach_task_self(), 1, &mut connect) == 0 {
            for state in [0x0a_u32, 0x0b_u32] {
                let mut data = NXEventDataCompound {
                    reserved: 0,
                    sub_type: NX_SUBTYPE_AUX_CONTROL_BUTTONS,
                    misc_l: [0; 11],
                };
                data.misc_l[0] = ((key_code << 16) | (state << 8)) as i32;
                IOHIDPostEvent(
                    connect,
                    NX_SYSDEFINED,
                    IOGPoint { x: 0, y: 0 },
                    &data,
                    2,
                    0,
                    0,
                );
            }
            IOServiceClose(connect);
        }
        IOObjectRelease(service);
    }
}
