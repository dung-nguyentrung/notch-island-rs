use std::cell::RefCell;
use std::f64::consts::PI;
use std::sync::Arc;

use objc2::rc::Retained;
use objc2::{define_class, msg_send, AnyThread, DeclaredClass, MainThreadOnly};
use objc2_app_kit::{
    NSBezierPath, NSColor, NSEvent, NSFont, NSFontAttributeName, NSFontWeightBold,
    NSFontWeightLight, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSGradient, NSGraphicsContext, NSImage, NSLineBreakMode,
    NSLineCapStyle, NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSData, NSDictionary, NSObject, NSRect, NSString};

use crate::call::{CallManager, CallPhase, CallState};
use crate::clipboard::ClipboardHistory;
use crate::config::{CompactStyle, IslandConfig};
use crate::hotkey::GlobalHotkeyManager;
use crate::media::{MediaCommand, MediaManager, NowPlaying};
use crate::spring::Spring;
use crate::system::{local_clock_strings, SystemMonitor, SystemStats};
use crate::theme::{ThemeId, ThemePalette};
use crate::timer::IslandTimer;

// Apple HIG Dark Mode Semantic Colors
fn apple_blue(a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(0.039, 0.518, 1.0, a) // #0A84FF
}
fn apple_green(a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(0.188, 0.820, 0.345, a) // #30D158
}
fn apple_orange(a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.624, 0.039, a) // #FF9F0A
}
fn apple_pink(a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.216, 0.373, a) // #FF375F
}
fn apple_purple(a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(0.749, 0.353, 0.949, a) // #BF5AF2
}
fn apple_red(a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.271, 0.227, a) // #FF453A
}
fn apple_white(a: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, a)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandTab {
    Music,
    System,
    Timer,
    Clipboard,
    Settings,
}

impl IslandTab {
    fn index(self) -> usize {
        match self {
            IslandTab::Music => 0,
            IslandTab::System => 1,
            IslandTab::Timer => 2,
            IslandTab::Clipboard => 3,
            IslandTab::Settings => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitAction {
    None,
    Tab(IslandTab),
    ToggleSettings,
    // Music
    Prev,
    PlayPause,
    Next,
    SeekBack5,
    SeekFwd5,
    ScrubBar,
    DemoToggle,
    // System Volume
    VolMute,
    VolSlider,
    // Timer
    TimerPreset(u32),
    TimerToggle,
    TimerReset,
    // Clipboard
    CopyClip(usize),
    DeleteClip(usize),
    ClearAllClip,
    // Call
    CallAccept,
    CallDeclineOrEnd,
    CallMuteToggle,
    // Settings
    NotchFitMinus,
    NotchFitPlus,
    CycleCompactStyle,
    CycleTheme,
    CycleClipHotkey,
    ToggleVolumeHud,
    ToggleClipCapture,
}

pub struct ViewState {
    pub media: Arc<MediaManager>,
    pub system: Arc<SystemMonitor>,
    pub call: Arc<CallManager>,
    pub call_state: CallState,
    pub config: IslandConfig,
    pub hotkey: GlobalHotkeyManager,
    pub now_playing: NowPlaying,
    pub sys_stats: SystemStats,
    pub volume_hud: Option<(f32, bool)>,
    pub timer: IslandTimer,
    pub clipboard: ClipboardHistory,
    pub active_tab: IslandTab,
    pub prev_tab: IslandTab,
    pub tab_indicator_spring: Spring,
    pub pill_w: f64,
    pub pill_h: f64,
    pub expand_progress: f64,
    pub has_notch: bool,
    pub notch_height: f64,
    pub time: f64,
    pub last_frame_time: f64,
    pub hovered_action: HitAction,
    pub hit_zones: Vec<(CGRect, HitAction)>,
    pub vol_slider_rect: CGRect,
    pub music_bar_rect: CGRect,
    pub cached_art_url: Option<String>,
    pub cached_art_image: Option<Retained<NSImage>>,
}

pub struct ViewIvars {
    pub state: RefCell<ViewState>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "DynamicIslandView"]
    #[ivars = ViewIvars]
    pub struct IslandView;

    impl IslandView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: NSRect) {
            self.render();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let loc_in_win = event.locationInWindow();
            let pt = self.convertPoint_fromView(loc_in_win, None);
            let mut st = self.ivars().state.borrow_mut();

            if st.expand_progress < 0.45 {
                return;
            }

            let action = st
                .hit_zones
                .iter()
                .rev()
                .find(|(rect, _)| rect_contains(*rect, pt))
                .map(|(_, a)| *a)
                .unwrap_or(HitAction::None);

            match action {
                HitAction::None => {}
                HitAction::Tab(tab) => {
                    st.active_tab = tab;
                    st.prev_tab = tab;
                    st.tab_indicator_spring.set_target(tab.index() as f64);
                }
                HitAction::ToggleSettings => {
                    if st.active_tab == IslandTab::Settings {
                        st.active_tab = st.prev_tab;
                    } else {
                        st.prev_tab = st.active_tab;
                        st.active_tab = IslandTab::Settings;
                    }
                }
                HitAction::Prev => st.media.send_command(MediaCommand::Previous),
                HitAction::PlayPause => st.media.send_command(MediaCommand::PlayPause),
                HitAction::Next => st.media.send_command(MediaCommand::Next),
                HitAction::SeekBack5 => st.media.send_command(MediaCommand::SeekBy(-5.0)),
                HitAction::SeekFwd5 => st.media.send_command(MediaCommand::SeekBy(5.0)),
                HitAction::ScrubBar => {
                    let r = st.music_bar_rect;
                    let dur = st.now_playing.duration;
                    if r.size.width > 1.0 && dur > 0.0 {
                        let ratio = ((pt.x - r.origin.x) / r.size.width).clamp(0.0, 1.0);
                        st.media.send_command(MediaCommand::SeekTo(ratio * dur));
                    }
                }
                HitAction::DemoToggle => {
                    st.media.toggle_demo_mode();
                    st.now_playing = st.media.snapshot();
                }
                HitAction::VolMute => st.system.toggle_mute(),
                HitAction::VolSlider => {
                    let r = st.vol_slider_rect;
                    if r.size.width > 1.0 {
                        let ratio = ((pt.x - r.origin.x) / r.size.width).clamp(0.0, 1.0);
                        st.system.set_volume((ratio * 100.0) as f32);
                    }
                }
                HitAction::TimerPreset(mins) => st.timer.set_preset(mins),
                HitAction::TimerToggle => st.timer.toggle_run(),
                HitAction::TimerReset => st.timer.reset(),
                HitAction::CopyClip(idx) => st.clipboard.copy_item(idx),
                HitAction::DeleteClip(idx) => st.clipboard.delete_item(idx),
                HitAction::ClearAllClip => st.clipboard.clear_all(),
                HitAction::CallAccept => st.call.accept(),
                HitAction::CallDeclineOrEnd => st.call.decline_or_end(),
                HitAction::CallMuteToggle => st.call.toggle_mute(),
                HitAction::NotchFitMinus => {
                    st.config.notch_width_offset = (st.config.notch_width_offset - 2.0).clamp(-20.0, 60.0);
                    st.config.save();
                }
                HitAction::NotchFitPlus => {
                    st.config.notch_width_offset = (st.config.notch_width_offset + 2.0).clamp(-20.0, 60.0);
                    st.config.save();
                }
                HitAction::CycleCompactStyle => {
                    st.config.compact_style = st.config.compact_style.next();
                    st.config.save();
                }
                HitAction::CycleTheme => {
                    st.config.theme = st.config.theme.next();
                    st.config.save();
                }
                HitAction::CycleClipHotkey => {
                    st.config.clipboard_hotkey = st.config.clipboard_hotkey.next();
                    let preset = st.config.clipboard_hotkey;
                    st.hotkey.apply(preset);
                    st.config.save();
                }
                HitAction::ToggleVolumeHud => {
                    st.config.volume_hud_enabled = !st.config.volume_hud_enabled;
                    st.config.save();
                }
                HitAction::ToggleClipCapture => {
                    st.config.clipboard_enabled = !st.config.clipboard_enabled;
                    st.config.save();
                }
            }
        }
    }
);

impl IslandView {
    pub fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        media: Arc<MediaManager>,
        system: Arc<SystemMonitor>,
        call: Arc<CallManager>,
        has_notch: bool,
        notch_height: f64,
    ) -> Retained<Self> {
        let initial_np = media.snapshot();
        let initial_sys = system.snapshot();
        let initial_call = call.snapshot();
        let config = IslandConfig::load();
        let mut hotkey = GlobalHotkeyManager::new();
        hotkey.apply(config.clipboard_hotkey);
        let this = mtm.alloc::<Self>().set_ivars(ViewIvars {
            state: RefCell::new(ViewState {
                media,
                system,
                call,
                call_state: initial_call,
                config,
                hotkey,
                now_playing: initial_np,
                sys_stats: initial_sys,
                volume_hud: None,
                timer: IslandTimer::default(),
                clipboard: ClipboardHistory::default(),
                active_tab: IslandTab::Music,
                prev_tab: IslandTab::Music,
                tab_indicator_spring: Spring::new(0.0, 480.0, 34.0),
                pill_w: 210.0,
                pill_h: notch_height,
                expand_progress: 0.0,
                has_notch,
                notch_height,
                time: 0.0,
                last_frame_time: 0.0,
                hovered_action: HitAction::None,
                hit_zones: Vec::with_capacity(16),
                vol_slider_rect: CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0)),
                music_bar_rect: CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0)),
                cached_art_url: None,
                cached_art_image: None,
            }),
        });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    pub fn set_tab(&self, tab: IslandTab) {
        let mut st = self.ivars().state.borrow_mut();
        if tab != IslandTab::Settings {
            st.prev_tab = tab;
            st.tab_indicator_spring.set_target(tab.index() as f64);
        }
        st.active_tab = tab;
    }

    pub fn config_snapshot(&self) -> IslandConfig {
        self.ivars().state.borrow().config.clone()
    }

    pub fn update_frame(
        &self,
        now_playing: NowPlaying,
        sys_stats: SystemStats,
        call_state: CallState,
        volume_hud: Option<(f32, bool)>,
        pill_w: f64,
        pill_h: f64,
        expand_progress: f64,
        time: f64,
        local_mouse: Option<CGPoint>,
    ) -> (bool, bool) {
        let mut st = self.ivars().state.borrow_mut();

        let dt = (time - st.last_frame_time).clamp(0.001, 0.05);
        st.last_frame_time = time;
        st.tab_indicator_spring.step(dt);

        let timer_just_finished = st.timer.tick();
        if timer_just_finished {
            st.active_tab = IslandTab::Timer;
            st.tab_indicator_spring.set_target(IslandTab::Timer.index() as f64);
        }
        let clip_enabled = st.config.clipboard_enabled;
        st.clipboard.poll(clip_enabled);

        if now_playing.artwork_url != st.cached_art_url {
            st.cached_art_url = now_playing.artwork_url.clone();
            st.cached_art_image = now_playing.artwork_bytes.as_ref().and_then(|bytes| {
                let data = NSData::with_bytes(bytes);
                NSImage::initWithData(NSImage::alloc(), &data)
            });
        } else if st.cached_art_image.is_none() {
            if let Some(ref bytes) = now_playing.artwork_bytes {
                let data = NSData::with_bytes(bytes);
                st.cached_art_image = NSImage::initWithData(NSImage::alloc(), &data);
            }
        }

        st.now_playing = now_playing;
        st.sys_stats = sys_stats;
        st.call_state = call_state;
        st.volume_hud = volume_hud;
        st.pill_w = pill_w;
        st.pill_h = pill_h;
        st.expand_progress = expand_progress;
        st.time = time;

        st.hovered_action = HitAction::None;
        if let Some(pt) = local_mouse {
            if expand_progress > 0.45 {
                if let Some((_, act)) = st
                    .hit_zones
                    .iter()
                    .rev()
                    .find(|(rect, _)| rect_contains(*rect, pt))
                {
                    st.hovered_action = *act;
                }
            }
        }

        (st.timer.is_active(), st.timer.is_recently_finished())
    }

    fn render(&self) {
        let bounds = self.bounds();
        let canvas_w = bounds.size.width;
        if canvas_w < 10.0 {
            return;
        }

        let mut st = self.ivars().state.borrow_mut();
        st.hit_zones.clear();

        let w = st.pill_w;
        let h = st.pill_h;
        let p = st.expand_progress.clamp(0.0, 1.0);
        let has_notch = st.has_notch;

        let ox = (canvas_w - w) * 0.5;
        let oy = if has_notch { 0.0 } else { 6.0 };
        // Compact mode uses tighter 8pt ears so the silhouette stays strictly inside the notch gap;
        // smoothly widens to 14pt ears when expanded.
        let ear_w = if has_notch { 8.0 + 6.0 * p } else { 0.0 };
        let bottom_r = 12.0 + 18.0 * p;

        // 0. Subtle ambient depth shadow when expanded (lifts cleanly off light windows)
        if p > 0.08 {
            for (spread, alpha) in [(7.0, 0.08), (3.5, 0.14)] {
                let shadow_path = if has_notch {
                    build_notch_path(
                        ox - spread * 0.5,
                        oy,
                        w + spread,
                        h + spread * 0.85,
                        ear_w,
                        bottom_r + spread * 0.5,
                    )
                } else {
                    let r = (18.0 + 12.0 * p).min((h + spread) * 0.5);
                    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                        CGRect::new(
                            CGPoint::new(ox - spread * 0.5, oy + spread * 0.3),
                            CGSize::new(w + spread, h + spread * 0.6),
                        ),
                        r,
                        r,
                    )
                };
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, alpha * p).setFill();
                shadow_path.fill();
            }
        }

        // 1. Dynamic Island silhouette (blends seamlessly from #000000 notch to theme tint on expand)
        let palette = st.config.theme.palette();
        let bg_path = if has_notch {
            build_notch_path(ox, oy, w, h, ear_w, bottom_r)
        } else {
            let r = (18.0 + 10.0 * p).min(h * 0.5);
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(CGPoint::new(ox, oy), CGSize::new(w, h)),
                r,
                r,
            )
        };

        // Rich vertical gradient from #000000 at top notch edge to theme color at bottom
        if p > 0.05 && matches!(st.config.theme, ThemeId::Tet | ThemeId::Christmas | ThemeId::Minions) {
            let top_col = NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 1.0);
            let bot_col = palette.body_color(p);
            if let Some(grad) =
                NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &top_col, &bot_col)
            {
                grad.drawInBezierPath_angle(&bg_path, 90.0);
            } else {
                bot_col.setFill();
                bg_path.fill();
            }
        } else {
            palette.body_color(p).setFill();
            bg_path.fill();
        }

        // Crisp theme keylight rim
        if p > 0.05 {
            palette.rim_color(p).setStroke();
            let rim_w = if matches!(st.config.theme, ThemeId::Tet | ThemeId::Minions) {
                1.25
            } else {
                0.85
            };
            bg_path.setLineWidth(rim_w);
            bg_path.stroke();
        }

        let ctx = NSGraphicsContext::currentContext();
        if let Some(ref c) = ctx {
            c.saveGraphicsState();
        }
        bg_path.addClip();

        let inner_x = ox + ear_w;
        let inner_w = (w - 2.0 * ear_w).max(1.0);

        // Subtle decorative background accents for seasonal/fun themes (Tết, Christmas, Minions)
        if p > 0.15 {
            draw_theme_backdrop(st.config.theme, inner_x, oy, inner_w, h, st.time, p);
        }

        // 2. Compact Live Activities
        let compact_alpha = (1.0 - p * 2.5).clamp(0.0, 1.0);
        if compact_alpha > 0.02 {
            let cy = oy + st.notch_height * 0.5;
            if st.call_state.phase == CallPhase::Active {
                // Active Call Compact Wings: Apple Green phone icon left + live duration right
                let pulse = (st.time * 3.5).sin() * 0.15 + 0.85;
                draw_phone_icon(
                    CGPoint::new(inner_x + 13.0, cy),
                    false,
                    apple_green(pulse * compact_alpha),
                );
                draw_mono_text(
                    &st.call_state.duration_formatted(),
                    CGRect::new(
                        CGPoint::new(inner_x + inner_w - 40.0, cy - 6.5),
                        CGSize::new(36.0, 13.0),
                    ),
                    10.5,
                    true,
                    apple_green(compact_alpha),
                    true,
                );
            } else if let Some((vol, muted)) = st.volume_hud {
                // Ultra-slim Volume HUD flanking the notch (never drops into browser!)
                draw_speaker_icon(
                    CGPoint::new(inner_x + 12.0, cy),
                    muted || vol < 0.5,
                    apple_white(0.92 * compact_alpha),
                );
                let bar_w = 34.0;
                let bar_x = inner_x + inner_w - bar_w - 6.0;
                draw_progress_bar(
                    CGRect::new(CGPoint::new(bar_x, cy - 2.2), CGSize::new(bar_w, 4.4)),
                    if muted { 0.0 } else { (vol / 100.0) as f64 },
                    apple_white(0.95 * compact_alpha),
                    compact_alpha,
                );
            } else {
                match st.config.compact_style {
                    CompactStyle::Hidden => {}
                    CompactStyle::SlimWings => {
                        if st.timer.is_active() {
                            let col = if st.timer.is_recently_finished() {
                                apple_green(compact_alpha)
                            } else {
                                apple_orange(compact_alpha)
                            };
                            draw_mini_ring(
                                CGPoint::new(inner_x + 13.0, cy),
                                6.0,
                                1.8,
                                1.0 - st.timer.progress(),
                                col.clone(),
                                compact_alpha,
                            );
                            let txt = if st.timer.is_recently_finished() {
                                "Done".to_string()
                            } else {
                                st.timer.formatted()
                            };
                            draw_mono_text(
                                &txt,
                                CGRect::new(
                                    CGPoint::new(inner_x + inner_w - 39.0, cy - 6.5),
                                    CGSize::new(36.0, 13.0),
                                ),
                                10.5,
                                true,
                                col,
                                true,
                            );
                        } else if st.now_playing.has_track() {
                            // Ultra-slim wings: 18x18 artwork left, 15pt 4-bar waveform right
                            let art_size = 18.0;
                            draw_artwork(
                                CGRect::new(
                                    CGPoint::new(inner_x + 5.0, cy - art_size * 0.5),
                                    CGSize::new(art_size, art_size),
                                ),
                                4.5,
                                compact_alpha,
                                st.cached_art_image.as_deref(),
                                st.time,
                            );
                            let eq_w = 15.0;
                            let eq_h = 11.0;
                            draw_visualizer(
                                CGRect::new(
                                    CGPoint::new(inner_x + inner_w - eq_w - 5.0, cy - eq_h * 0.5),
                                    CGSize::new(eq_w, eq_h),
                                ),
                                4,
                                st.now_playing.is_playing,
                                st.time,
                                &palette,
                                compact_alpha,
                            );
                        }
                    }
                    CompactStyle::UnderNotch => {
                        let chin_y = if has_notch { oy + st.notch_height } else { oy };
                        let chin_h = if has_notch {
                            (h - st.notch_height).max(0.0)
                        } else {
                            h
                        };
                        let c_cy = chin_y + chin_h * 0.5;
                        let c_pad = 10.0;
                        let c_x = inner_x + c_pad;
                        let c_w = (inner_w - c_pad * 2.0).max(40.0);

                        if chin_h >= 16.0 {
                            if st.timer.is_active() {
                                let col = if st.timer.is_recently_finished() {
                                    apple_green(compact_alpha)
                                } else {
                                    apple_orange(compact_alpha)
                                };
                                draw_mini_ring(
                                    CGPoint::new(c_x + 8.0, c_cy),
                                    6.0,
                                    1.8,
                                    1.0 - st.timer.progress(),
                                    col.clone(),
                                    compact_alpha,
                                );
                                draw_text(
                                    "Timer",
                                    CGRect::new(
                                        CGPoint::new(c_x + 20.0, c_cy - 7.0),
                                        CGSize::new(50.0, 14.0),
                                    ),
                                    10.5,
                                    FontWeight::Medium,
                                    apple_white(0.60 * compact_alpha),
                                    false,
                                );
                                let txt = if st.timer.is_recently_finished() {
                                    "Done".to_string()
                                } else {
                                    st.timer.formatted()
                                };
                                draw_mono_text(
                                    &txt,
                                    CGRect::new(
                                        CGPoint::new(c_x + c_w - 46.0, c_cy - 7.0),
                                        CGSize::new(46.0, 14.0),
                                    ),
                                    11.5,
                                    true,
                                    col,
                                    true,
                                );
                            } else if st.now_playing.has_track() {
                                let art_size = 17.0;
                                draw_artwork(
                                    CGRect::new(
                                        CGPoint::new(c_x, c_cy - art_size * 0.5),
                                        CGSize::new(art_size, art_size),
                                    ),
                                    4.5,
                                    compact_alpha,
                                    st.cached_art_image.as_deref(),
                                    st.time,
                                );
                                let eq_w = 20.0;
                                let eq_h = 11.0;
                                draw_visualizer(
                                    CGRect::new(
                                        CGPoint::new(c_x + c_w - eq_w, c_cy - eq_h * 0.5),
                                        CGSize::new(eq_w, eq_h),
                                    ),
                                    4,
                                    st.now_playing.is_playing,
                                    st.time,
                                    &palette,
                                    compact_alpha,
                                );
                                let title_x = c_x + art_size + 7.0;
                                let title_w = (c_w - art_size - eq_w - 14.0).max(30.0);
                                draw_text(
                                    &st.now_playing.title,
                                    CGRect::new(
                                        CGPoint::new(title_x, c_cy - 7.0),
                                        CGSize::new(title_w, 14.0),
                                    ),
                                    10.5,
                                    FontWeight::Medium,
                                    apple_white(0.88 * compact_alpha),
                                    false,
                                );
                            }
                        }
                    }
                }
            }
        }

        // 3. Expanded Apple HIG Dashboard
        let raw_expand = ((st.expand_progress - 0.25) / 0.75).clamp(0.0, 1.0);
        let expand_alpha = raw_expand * raw_expand * (3.0 - 2.0 * raw_expand);
        if expand_alpha > 0.01 {
            let slide_y = (1.0 - raw_expand) * -12.0;
            let top_y = oy
                + (if has_notch {
                    st.notch_height + 4.0
                } else {
                    12.0
                })
                + slide_y;

            let pad_x = inner_x + 18.0;
            let content_w = (inner_w - 36.0).max(80.0);

            // Priority Override: Incoming Call or Active Call takes over the expanded Dynamic Island
            if st.call_state.phase != CallPhase::Idle {
                render_call_overlay(&mut st, pad_x, top_y, content_w, expand_alpha);
            } else {
            // --- Apple Segmented Control + Gear Settings Button ---
            let seg_h = 26.0;
            let gear_d = 26.0;
            let gear_gap = 8.0;
            let seg_w = content_w - gear_d - gear_gap;
            let seg_rect = CGRect::new(CGPoint::new(pad_x, top_y), CGSize::new(seg_w, seg_h));
            let seg_bg = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                seg_rect,
                seg_h * 0.5,
                seg_h * 0.5,
            );
            apple_white(0.07 * expand_alpha).setFill();
            seg_bg.fill();

            let tabs = [
                (IslandTab::Music, "Music"),
                (IslandTab::System, "System"),
                (IslandTab::Timer, "Timer"),
                (IslandTab::Clipboard, "Clip"),
            ];
            let count = tabs.len() as f64;
            let inset = 2.0;
            let slot_w = (seg_w - inset * 2.0) / count;

            // Spring-animated sliding thumb (hidden when Settings is active)
            if st.active_tab != IslandTab::Settings {
                let thumb_idx = st.tab_indicator_spring.value.clamp(0.0, count - 1.0);
                let thumb_rect = CGRect::new(
                    CGPoint::new(pad_x + inset + thumb_idx * slot_w, top_y + inset),
                    CGSize::new(slot_w, seg_h - inset * 2.0),
                );
                let thumb_r = (seg_h - inset * 2.0) * 0.5;
                let thumb_path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                    thumb_rect,
                    thumb_r,
                    thumb_r,
                );
                apple_white(0.17 * expand_alpha).setFill();
                thumb_path.fill();
                apple_white(0.14 * expand_alpha).setStroke();
                thumb_path.setLineWidth(0.5);
                thumb_path.stroke();
            }

            for (i, (tab, label)) in tabs.iter().enumerate() {
                let tx = pad_x + inset + i as f64 * slot_w;
                let rect = CGRect::new(CGPoint::new(tx, top_y), CGSize::new(slot_w, seg_h));
                let is_active = st.active_tab == *tab;
                let is_hover = st.hovered_action == HitAction::Tab(*tab);
                let fg_alpha = if is_active {
                    0.98
                } else if is_hover {
                    0.82
                } else {
                    0.50
                };
                let fg = apple_white(fg_alpha * expand_alpha);

                let icon_cx = tx + 16.0;
                let icon_cy = top_y + seg_h * 0.5;
                draw_tab_icon(*tab, CGPoint::new(icon_cx, icon_cy), fg.clone());

                draw_text(
                    label,
                    CGRect::new(
                        CGPoint::new(tx + 25.0, top_y + 5.5),
                        CGSize::new(slot_w - 26.0, 15.0),
                    ),
                    11.0,
                    if is_active {
                        FontWeight::Semibold
                    } else {
                        FontWeight::Medium
                    },
                    fg,
                    false,
                );

                st.hit_zones.push((rect, HitAction::Tab(*tab)));
            }

            // Circular Apple Settings Gear Button
            let gear_rect = CGRect::new(
                CGPoint::new(pad_x + seg_w + gear_gap, top_y),
                CGSize::new(gear_d, gear_d),
            );
            let gear_active = st.active_tab == IslandTab::Settings;
            let gear_hover = st.hovered_action == HitAction::ToggleSettings;
            let gear_bg = NSBezierPath::bezierPathWithOvalInRect(gear_rect);
            let g_bg_a = if gear_active {
                0.24
            } else if gear_hover {
                0.15
            } else {
                0.07
            };
            apple_white(g_bg_a * expand_alpha).setFill();
            gear_bg.fill();
            if gear_active {
                apple_white(0.20 * expand_alpha).setStroke();
                gear_bg.setLineWidth(0.5);
                gear_bg.stroke();
            }
            let gear_fg = if gear_active {
                palette.accent_color(expand_alpha)
            } else {
                apple_white((if gear_hover { 0.90 } else { 0.62 }) * expand_alpha)
            };
            draw_gear_icon(
                CGPoint::new(gear_rect.origin.x + gear_d * 0.5, top_y + gear_d * 0.5),
                gear_fg,
            );
            st.hit_zones.push((gear_rect, HitAction::ToggleSettings));

            let body_y = top_y + seg_h + 12.0;

            match st.active_tab {
                IslandTab::Music => {
                    render_music_tab(&mut st, pad_x, body_y, content_w, inner_x, inner_w, expand_alpha);
                }
                IslandTab::System => {
                    render_system_tab(&mut st, pad_x, body_y, content_w, expand_alpha);
                }
                IslandTab::Timer => {
                    render_timer_tab(&mut st, pad_x, body_y, content_w, expand_alpha);
                }
                IslandTab::Clipboard => {
                    render_clipboard_tab(&mut st, pad_x, body_y, content_w, expand_alpha);
                }
                IslandTab::Settings => {
                    render_settings_tab(&mut st, pad_x, body_y, content_w, expand_alpha);
                }
            }
            }
        }

        if let Some(ref c) = ctx {
            c.restoreGraphicsState();
        }
    }
}

fn render_music_tab(
    st: &mut ViewState,
    pad_x: f64,
    body_y: f64,
    content_w: f64,
    inner_x: f64,
    inner_w: f64,
    alpha: f64,
) {
    if st.now_playing.has_track() {
        let art_size = 56.0;
        draw_artwork(
            CGRect::new(CGPoint::new(pad_x, body_y), CGSize::new(art_size, art_size)),
            13.0,
            alpha,
            st.cached_art_image.as_deref(),
            st.time,
        );

        let palette = st.config.theme.palette();
        let eq_w = 34.0;
        let eq_h = 20.0;
        draw_visualizer(
            CGRect::new(
                CGPoint::new(pad_x + content_w - eq_w, body_y + 5.0),
                CGSize::new(eq_w, eq_h),
            ),
            6,
            st.now_playing.is_playing,
            st.time,
            &palette,
            alpha,
        );

        let text_x = pad_x + art_size + 14.0;
        let text_w = (content_w - art_size - eq_w - 24.0).max(60.0);

        draw_text(
            &st.now_playing.title,
            CGRect::new(CGPoint::new(text_x, body_y + 2.0), CGSize::new(text_w, 19.0)),
            14.0,
            FontWeight::Semibold,
            apple_white(0.98 * alpha),
            false,
        );

        let subtitle = if st.now_playing.artist.is_empty() {
            st.now_playing.source.label().to_string()
        } else {
            st.now_playing.artist.clone()
        };
        draw_text(
            &subtitle,
            CGRect::new(CGPoint::new(text_x, body_y + 22.0), CGSize::new(text_w, 16.0)),
            11.5,
            FontWeight::Regular,
            apple_white(0.56 * alpha),
            false,
        );

        // Apple-style scrubber bar (strictly follows actual song duration; no fake looping!)
        let bar_y = body_y + 44.0;
        let pos = st.now_playing.current_position();
        let dur = st.now_playing.duration;
        let ratio = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let bar_w = (content_w - art_size - 14.0).max(40.0);
        let bar_rect = CGRect::new(CGPoint::new(text_x, bar_y), CGSize::new(bar_w, 4.5));
        let bar_hit = CGRect::new(CGPoint::new(text_x, bar_y - 5.0), CGSize::new(bar_w, 15.0));
        st.music_bar_rect = bar_rect;
        draw_progress_bar(bar_rect, ratio, palette.scrubber_color(0.92 * alpha), alpha);
        if dur > 0.0 {
            st.hit_zones.push((bar_hit, HitAction::ScrubBar));
        }

        if dur > 0.0 {
            draw_mono_text(
                &format_time(pos),
                CGRect::new(CGPoint::new(text_x, bar_y + 6.5), CGSize::new(45.0, 12.0)),
                9.5,
                false,
                apple_white(0.45 * alpha),
                false,
            );
            let rem = (dur - pos).max(0.0);
            draw_mono_text(
                &format!("-{}", format_time(rem)),
                CGRect::new(
                    CGPoint::new(text_x + bar_w - 42.0, bar_y + 6.5),
                    CGSize::new(42.0, 12.0),
                ),
                9.5,
                false,
                apple_white(0.45 * alpha),
                false,
            );
        }

        // Symmetrical Apple transport controls: [ |◀ ]  [ ↺5 ]  [ ▶/❚❚ ]  [ 5↻ ]  [ ▶| ]
        let ctrl_y = body_y + 66.0;
        let center_x = inner_x + inner_w * 0.5;
        let btn_size = 32.0;

        let prev_rect = CGRect::new(
            CGPoint::new(center_x - 104.0 - btn_size * 0.5, ctrl_y),
            CGSize::new(btn_size, btn_size),
        );
        let back5_rect = CGRect::new(
            CGPoint::new(center_x - 52.0 - btn_size * 0.5, ctrl_y),
            CGSize::new(btn_size, btn_size),
        );
        let play_rect = CGRect::new(
            CGPoint::new(center_x - btn_size * 0.5, ctrl_y),
            CGSize::new(btn_size, btn_size),
        );
        let fwd5_rect = CGRect::new(
            CGPoint::new(center_x + 52.0 - btn_size * 0.5, ctrl_y),
            CGSize::new(btn_size, btn_size),
        );
        let next_rect = CGRect::new(
            CGPoint::new(center_x + 104.0 - btn_size * 0.5, ctrl_y),
            CGSize::new(btn_size, btn_size),
        );

        draw_control_button(
            prev_rect,
            ControlIcon::Previous,
            st.hovered_action == HitAction::Prev,
            false,
            alpha,
        );
        draw_control_button(
            back5_rect,
            ControlIcon::SeekBack5,
            st.hovered_action == HitAction::SeekBack5,
            false,
            alpha,
        );
        draw_control_button(
            play_rect,
            if st.now_playing.is_playing {
                ControlIcon::Pause
            } else {
                ControlIcon::Play
            },
            st.hovered_action == HitAction::PlayPause,
            true,
            alpha,
        );
        draw_control_button(
            fwd5_rect,
            ControlIcon::SeekFwd5,
            st.hovered_action == HitAction::SeekFwd5,
            false,
            alpha,
        );
        draw_control_button(
            next_rect,
            ControlIcon::Next,
            st.hovered_action == HitAction::Next,
            false,
            alpha,
        );

        st.hit_zones.push((prev_rect, HitAction::Prev));
        st.hit_zones.push((back5_rect, HitAction::SeekBack5));
        st.hit_zones.push((play_rect, HitAction::PlayPause));
        st.hit_zones.push((fwd5_rect, HitAction::SeekFwd5));
        st.hit_zones.push((next_rect, HitAction::Next));
    } else {
        let center_x = inner_x + inner_w * 0.5;
        draw_text(
            "Not Playing",
            CGRect::new(CGPoint::new(pad_x, body_y + 10.0), CGSize::new(content_w, 20.0)),
            14.0,
            FontWeight::Semibold,
            apple_white(0.92 * alpha),
            true,
        );
        draw_text(
            "Spotify, Apple Music, YouTube & Safari",
            CGRect::new(CGPoint::new(pad_x, body_y + 31.0), CGSize::new(content_w, 16.0)),
            11.5,
            FontWeight::Regular,
            apple_white(0.48 * alpha),
            true,
        );

        let pill_w = 136.0;
        let pill_h = 28.0;
        let pill_rect = CGRect::new(
            CGPoint::new(center_x - pill_w * 0.5, body_y + 58.0),
            CGSize::new(pill_w, pill_h),
        );
        draw_apple_button(
            pill_rect,
            "Preview Player",
            st.hovered_action == HitAction::DemoToggle,
            Some(apple_pink(alpha)),
            alpha,
        );
        st.hit_zones.push((pill_rect, HitAction::DemoToggle));
    }
}

fn render_system_tab(
    st: &mut ViewState,
    pad_x: f64,
    body_y: f64,
    content_w: f64,
    alpha: f64,
) {
    let (hm, sec, date) = local_clock_strings();

    // Left Column: Apple Clock + Date + Battery Gauge
    draw_mono_text(
        &hm,
        CGRect::new(CGPoint::new(pad_x, body_y - 4.0), CGSize::new(86.0, 32.0)),
        26.0,
        false,
        apple_white(0.98 * alpha),
        false,
    );
    draw_mono_text(
        &format!(":{sec}"),
        CGRect::new(CGPoint::new(pad_x + 74.0, body_y + 7.0), CGSize::new(28.0, 16.0)),
        12.0,
        false,
        apple_white(0.42 * alpha),
        false,
    );
    draw_text(
        &date,
        CGRect::new(CGPoint::new(pad_x + 1.0, body_y + 27.0), CGSize::new(110.0, 15.0)),
        11.0,
        FontWeight::Medium,
        apple_white(0.52 * alpha),
        false,
    );

    if st.sys_stats.has_battery {
        let batt = st.sys_stats.battery_pct;
        let batt_col = if st.sys_stats.is_charging || batt >= 45 {
            apple_green(alpha)
        } else if batt >= 20 {
            apple_orange(alpha)
        } else {
            apple_red(alpha)
        };
        draw_battery_icon(
            CGPoint::new(pad_x + 1.0, body_y + 47.0),
            batt as f64 / 100.0,
            st.sys_stats.is_charging,
            batt_col.clone(),
            alpha,
        );
        draw_mono_text(
            &format!("{batt}%"),
            CGRect::new(CGPoint::new(pad_x + 34.0, body_y + 46.0), CGSize::new(42.0, 15.0)),
            11.5,
            true,
            batt_col,
            false,
        );
    }

    // Right Column: Two Apple Activity Rings for CPU & RAM
    let ring_r = 21.0;
    let ring_y = body_y + 27.0;
    let cpu_cx = pad_x + content_w - 110.0;
    let ram_cx = pad_x + content_w - 36.0;

    // CPU Ring
    draw_activity_ring(
        CGPoint::new(cpu_cx, ring_y),
        ring_r,
        4.2,
        (st.sys_stats.cpu_pct / 100.0) as f64,
        apple_blue(alpha),
        alpha,
    );
    draw_mono_text(
        &format!("{:.0}%", st.sys_stats.cpu_pct),
        CGRect::new(CGPoint::new(cpu_cx - 20.0, ring_y - 7.5), CGSize::new(40.0, 15.0)),
        11.0,
        true,
        apple_white(0.95 * alpha),
        true,
    );
    draw_text(
        "CPU",
        CGRect::new(CGPoint::new(cpu_cx - 22.0, ring_y + ring_r + 4.0), CGSize::new(44.0, 13.0)),
        10.0,
        FontWeight::Medium,
        apple_white(0.50 * alpha),
        true,
    );

    // RAM Ring
    let ram_ratio = (st.sys_stats.ram_used_gb / st.sys_stats.ram_total_gb.max(1.0)) as f64;
    draw_activity_ring(
        CGPoint::new(ram_cx, ring_y),
        ring_r,
        4.2,
        ram_ratio,
        apple_purple(alpha),
        alpha,
    );
    draw_mono_text(
        &format!("{:.1}G", st.sys_stats.ram_used_gb),
        CGRect::new(CGPoint::new(ram_cx - 22.0, ring_y - 7.5), CGSize::new(44.0, 15.0)),
        10.5,
        true,
        apple_white(0.95 * alpha),
        true,
    );
    draw_text(
        "RAM",
        CGRect::new(CGPoint::new(ram_cx - 22.0, ring_y + ring_r + 4.0), CGSize::new(44.0, 13.0)),
        10.0,
        FontWeight::Medium,
        apple_white(0.50 * alpha),
        true,
    );

    // Bottom Row: Authentic Apple Control Center Volume Slider Capsule (click anywhere to set!)
    let vol_y = body_y + 72.0;
    let vol_h = 26.0;
    let mute_w = 34.0;
    let mute_rect = CGRect::new(CGPoint::new(pad_x, vol_y), CGSize::new(mute_w, vol_h));
    let slider_rect = CGRect::new(
        CGPoint::new(pad_x + mute_w + 8.0, vol_y),
        CGSize::new(content_w - mute_w - 8.0, vol_h),
    );
    st.vol_slider_rect = slider_rect;

    // Mute capsule button
    let mute_bg = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        mute_rect,
        vol_h * 0.5,
        vol_h * 0.5,
    );
    let mute_hover = st.hovered_action == HitAction::VolMute;
    apple_white((if mute_hover { 0.18 } else { 0.10 }) * alpha).setFill();
    mute_bg.fill();
    draw_speaker_icon(
        CGPoint::new(mute_rect.origin.x + mute_w * 0.5, vol_y + vol_h * 0.5),
        st.sys_stats.is_muted || st.sys_stats.volume_pct < 0.5,
        apple_white(0.92 * alpha),
    );

    // Unified Apple Control Center white-filled slider capsule
    let slider_r = vol_h * 0.5;
    let track = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        slider_rect,
        slider_r,
        slider_r,
    );
    apple_white(0.11 * alpha).setFill();
    track.fill();

    let vol_ratio = if st.sys_stats.is_muted {
        0.0
    } else {
        (st.sys_stats.volume_pct / 100.0) as f64
    };
    if vol_ratio > 0.01 {
        let ctx = NSGraphicsContext::currentContext();
        if let Some(ref c) = ctx {
            c.saveGraphicsState();
        }
        track.addClip();
        let fill_w = (slider_rect.size.width * vol_ratio).max(vol_h);
        let fill_rect = CGRect::new(slider_rect.origin, CGSize::new(fill_w, vol_h));
        let fill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            fill_rect,
            slider_r,
            slider_r,
        );
        apple_white(0.92 * alpha).setFill();
        fill.fill();
        if let Some(ref c) = ctx {
            c.restoreGraphicsState();
        }
    }

    // Percentage label inside right edge of slider
    let lbl_col = if vol_ratio > 0.85 {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.08, 0.08, 0.10, alpha)
    } else {
        apple_white(0.75 * alpha)
    };
    let vol_lbl = if st.sys_stats.is_muted {
        "Muted".to_string()
    } else {
        format!("{:.0}%", st.sys_stats.volume_pct)
    };
    draw_mono_text(
        &vol_lbl,
        CGRect::new(
            CGPoint::new(slider_rect.origin.x + slider_rect.size.width - 44.0, vol_y + 6.0),
            CGSize::new(36.0, 14.0),
        ),
        10.5,
        true,
        lbl_col,
        true,
    );

    st.hit_zones.push((mute_rect, HitAction::VolMute));
    st.hit_zones.push((slider_rect, HitAction::VolSlider));
}

fn render_timer_tab(
    st: &mut ViewState,
    pad_x: f64,
    body_y: f64,
    content_w: f64,
    alpha: f64,
) {
    let accent = if st.timer.is_recently_finished() {
        apple_green(alpha)
    } else {
        apple_orange(alpha)
    };

    // Left: Circular Apple Timer Ring
    let ring_cx = pad_x + 28.0;
    let ring_cy = body_y + 28.0;
    draw_activity_ring(
        CGPoint::new(ring_cx, ring_cy),
        23.0,
        4.0,
        1.0 - st.timer.progress(),
        accent.clone(),
        alpha,
    );
    draw_tab_icon(IslandTab::Timer, CGPoint::new(ring_cx, ring_cy), accent.clone());

    // Center: Crisp Apple Monospace Countdown
    let status_lbl = if st.timer.is_recently_finished() {
        "Time's Up"
    } else if st.timer.running {
        "Running"
    } else {
        "Timer"
    };
    draw_text(
        status_lbl,
        CGRect::new(CGPoint::new(pad_x + 64.0, body_y + 4.0), CGSize::new(120.0, 14.0)),
        11.0,
        FontWeight::Medium,
        apple_white(0.50 * alpha),
        false,
    );
    draw_mono_text(
        &st.timer.formatted(),
        CGRect::new(CGPoint::new(pad_x + 64.0, body_y + 19.0), CGSize::new(130.0, 34.0)),
        29.0,
        false,
        if st.timer.running || st.timer.is_recently_finished() {
            accent.clone()
        } else {
            apple_white(0.96 * alpha)
        },
        false,
    );

    // Right: iOS Dynamic Island circular Start/Pause & Reset buttons
    let btn_d = 38.0;
    let btn_y = body_y + 10.0;
    let reset_rect = CGRect::new(
        CGPoint::new(pad_x + content_w - btn_d, btn_y),
        CGSize::new(btn_d, btn_d),
    );
    let toggle_rect = CGRect::new(
        CGPoint::new(pad_x + content_w - btn_d * 2.0 - 10.0, btn_y),
        CGSize::new(btn_d, btn_d),
    );

    // Toggle circle (Apple Orange tinted)
    let toggle_hover = st.hovered_action == HitAction::TimerToggle;
    let toggle_circle = NSBezierPath::bezierPathWithOvalInRect(toggle_rect);
    let orange_bg = if toggle_hover { 0.34 } else { 0.22 };
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.624, 0.039, orange_bg * alpha).setFill();
    toggle_circle.fill();
    draw_simple_play_pause(
        CGPoint::new(toggle_rect.origin.x + btn_d * 0.5, btn_y + btn_d * 0.5),
        st.timer.running,
        apple_orange(alpha),
    );

    // Reset circle (Apple Gray tinted)
    let reset_hover = st.hovered_action == HitAction::TimerReset;
    let reset_circle = NSBezierPath::bezierPathWithOvalInRect(reset_rect);
    apple_white((if reset_hover { 0.22 } else { 0.12 }) * alpha).setFill();
    reset_circle.fill();
    draw_close_x_icon(
        CGPoint::new(reset_rect.origin.x + btn_d * 0.5, btn_y + btn_d * 0.5),
        apple_white(0.85 * alpha),
    );

    st.hit_zones.push((toggle_rect, HitAction::TimerToggle));
    st.hit_zones.push((reset_rect, HitAction::TimerReset));

    // Bottom: 4 clean Apple preset chips
    let preset_y = body_y + 72.0;
    let presets = [(1u32, "1 min"), (5, "5 min"), (15, "15 min"), (25, "25 min")];
    let p_gap = 8.0;
    let p_w = (content_w - p_gap * 3.0) / 4.0;
    for (i, (mins, lbl)) in presets.iter().enumerate() {
        let rect = CGRect::new(
            CGPoint::new(pad_x + i as f64 * (p_w + p_gap), preset_y),
            CGSize::new(p_w, 25.0),
        );
        draw_apple_button(
            rect,
            lbl,
            st.hovered_action == HitAction::TimerPreset(*mins),
            None,
            alpha,
        );
        st.hit_zones.push((rect, HitAction::TimerPreset(*mins)));
    }
}

fn render_clipboard_tab(
    st: &mut ViewState,
    pad_x: f64,
    body_y: f64,
    content_w: f64,
    alpha: f64,
) {
    let hk_label = st.config.clipboard_hotkey.label();

    if st.clipboard.items.is_empty() {
        draw_text(
            "Clipboard Empty",
            CGRect::new(CGPoint::new(pad_x, body_y + 18.0), CGSize::new(content_w, 18.0)),
            13.5,
            FontWeight::Semibold,
            apple_white(0.90 * alpha),
            true,
        );
        draw_text(
            &format!("Copy with ⌘C  ·  Open anywhere with {hk_label}"),
            CGRect::new(CGPoint::new(pad_x, body_y + 40.0), CGSize::new(content_w, 16.0)),
            11.0,
            FontWeight::Regular,
            apple_white(0.46 * alpha),
            true,
        );
        return;
    }

    let row_h = 23.0;
    let row_gap = 4.5;
    let icon_d = 18.0;

    for (i, item) in st.clipboard.items.iter().take(3).enumerate() {
        let ry = body_y + i as f64 * (row_h + row_gap);
        let row_rect = CGRect::new(CGPoint::new(pad_x, ry), CGSize::new(content_w, row_h));
        let del_rect = CGRect::new(
            CGPoint::new(pad_x + content_w - icon_d - 4.0, ry + (row_h - icon_d) * 0.5),
            CGSize::new(icon_d, icon_d),
        );
        let copy_icon_rect = CGRect::new(
            CGPoint::new(
                pad_x + content_w - icon_d * 2.0 - 9.0,
                ry + (row_h - icon_d) * 0.5,
            ),
            CGSize::new(icon_d, icon_d),
        );
        let copy_rect = CGRect::new(
            CGPoint::new(pad_x, ry),
            CGSize::new(content_w - icon_d - 8.0, row_h),
        );

        let hovered_copy = st.hovered_action == HitAction::CopyClip(i);
        let hovered_del = st.hovered_action == HitAction::DeleteClip(i);
        let just_copied = st
            .clipboard
            .copied_feedback_idx
            .map(|(idx, t)| idx == i && t.elapsed().as_millis() < 1400)
            .unwrap_or(false);

        let bg = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(row_rect, 7.5, 7.5);
        if just_copied {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.188, 0.820, 0.345, 0.22 * alpha).setFill();
        } else if hovered_copy {
            apple_white(0.13 * alpha).setFill();
        } else {
            apple_white(0.06 * alpha).setFill();
        }
        bg.fill();

        draw_text(
            item,
            CGRect::new(
                CGPoint::new(pad_x + 9.0, ry + 4.5),
                CGSize::new(content_w - 58.0, 14.0),
            ),
            11.0,
            FontWeight::Regular,
            apple_white(0.92 * alpha),
            false,
        );

        // Copy / Checkmark circular icon button
        let copy_circle = NSBezierPath::bezierPathWithOvalInRect(copy_icon_rect);
        if just_copied {
            apple_green(0.24 * alpha).setFill();
        } else if hovered_copy {
            apple_blue(0.26 * alpha).setFill();
        } else {
            apple_white(0.08 * alpha).setFill();
        }
        copy_circle.fill();
        let copy_center = CGPoint::new(
            copy_icon_rect.origin.x + icon_d * 0.5,
            copy_icon_rect.origin.y + icon_d * 0.5,
        );
        if just_copied {
            draw_checkmark_icon(copy_center, apple_green(alpha));
        } else {
            draw_copy_icon(
                copy_center,
                if hovered_copy {
                    apple_blue(alpha)
                } else {
                    apple_white(0.70 * alpha)
                },
            );
        }

        // Per-item Delete (×) circular button
        let del_circle = NSBezierPath::bezierPathWithOvalInRect(del_rect);
        if hovered_del {
            apple_red(0.28 * alpha).setFill();
        } else {
            apple_white(0.08 * alpha).setFill();
        }
        del_circle.fill();
        draw_small_x_icon(
            CGPoint::new(del_rect.origin.x + icon_d * 0.5, del_rect.origin.y + icon_d * 0.5),
            if hovered_del {
                apple_red(alpha)
            } else {
                apple_white(0.55 * alpha)
            },
        );

        st.hit_zones.push((copy_rect, HitAction::CopyClip(i)));
        st.hit_zones.push((del_rect, HitAction::DeleteClip(i)));
    }

    // Footer bar: Global Hotkey indicator (click to change) + Clear All button
    let foot_y = body_y + 82.0;
    let hk_rect = CGRect::new(CGPoint::new(pad_x, foot_y), CGSize::new(132.0, 20.0));
    let hk_hover = st.hovered_action == HitAction::CycleClipHotkey;
    draw_text(
        &format!("Shortcut: {hk_label}"),
        CGRect::new(CGPoint::new(pad_x + 2.0, foot_y + 3.0), CGSize::new(130.0, 14.0)),
        10.5,
        FontWeight::Medium,
        apple_white((if hk_hover { 0.85 } else { 0.45 }) * alpha),
        false,
    );

    let clear_w = 72.0;
    let clear_rect = CGRect::new(
        CGPoint::new(pad_x + content_w - clear_w, foot_y),
        CGSize::new(clear_w, 20.0),
    );
    draw_apple_button(
        clear_rect,
        "Clear All",
        st.hovered_action == HitAction::ClearAllClip,
        Some(apple_red(alpha)),
        alpha,
    );

    st.hit_zones.push((hk_rect, HitAction::CycleClipHotkey));
    st.hit_zones.push((clear_rect, HitAction::ClearAllClip));
}

fn render_settings_tab(
    st: &mut ViewState,
    pad_x: f64,
    body_y: f64,
    content_w: f64,
    alpha: f64,
) {
    let row_h = 22.0;
    let gap = 4.0;
    let palette = st.config.theme.palette();

    // Row 1: Theme Picker (left) + Compact Style (right)
    let y0 = body_y;
    draw_text(
        "Theme",
        CGRect::new(CGPoint::new(pad_x + 2.0, y0 + 3.5), CGSize::new(50.0, 15.0)),
        11.5,
        FontWeight::Medium,
        apple_white(0.88 * alpha),
        false,
    );
    let theme_rect = CGRect::new(CGPoint::new(pad_x + 54.0, y0), CGSize::new(112.0, 21.0));
    draw_apple_button(
        theme_rect,
        st.config.theme.label(),
        st.hovered_action == HitAction::CycleTheme,
        Some(palette.accent_color(alpha)),
        alpha,
    );
    // Color swatch dot inside theme pill
    let dot = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
        CGPoint::new(theme_rect.origin.x + 8.0, y0 + 7.0),
        CGSize::new(7.0, 7.0),
    ));
    palette.accent_color(alpha).setFill();
    dot.fill();
    st.hit_zones.push((theme_rect, HitAction::CycleTheme));

    draw_text(
        "Compact",
        CGRect::new(
            CGPoint::new(pad_x + content_w - 154.0, y0 + 3.5),
            CGSize::new(58.0, 15.0),
        ),
        11.5,
        FontWeight::Medium,
        apple_white(0.88 * alpha),
        false,
    );
    let style_rect = CGRect::new(
        CGPoint::new(pad_x + content_w - 92.0, y0),
        CGSize::new(92.0, 21.0),
    );
    draw_apple_button(
        style_rect,
        st.config.compact_style.label(),
        st.hovered_action == HitAction::CycleCompactStyle,
        None,
        alpha,
    );
    st.hit_zones.push((style_rect, HitAction::CycleCompactStyle));

    // Row 2: Notch Width Fit (- / value / +)
    let y1 = y0 + row_h + gap;
    draw_text(
        "Notch Width Fit",
        CGRect::new(CGPoint::new(pad_x + 2.0, y1 + 3.5), CGSize::new(150.0, 15.0)),
        11.5,
        FontWeight::Medium,
        apple_white(0.88 * alpha),
        false,
    );
    let plus_rect = CGRect::new(
        CGPoint::new(pad_x + content_w - 24.0, y1),
        CGSize::new(24.0, 21.0),
    );
    let minus_rect = CGRect::new(
        CGPoint::new(pad_x + content_w - 94.0, y1),
        CGSize::new(24.0, 21.0),
    );
    draw_apple_button(
        minus_rect,
        "−",
        st.hovered_action == HitAction::NotchFitMinus,
        None,
        alpha,
    );
    draw_mono_text(
        &format!("{:+.0} pt", st.config.notch_width_offset),
        CGRect::new(CGPoint::new(pad_x + content_w - 70.0, y1 + 3.5), CGSize::new(46.0, 15.0)),
        11.0,
        true,
        apple_white(0.92 * alpha),
        true,
    );
    draw_apple_button(
        plus_rect,
        "+",
        st.hovered_action == HitAction::NotchFitPlus,
        None,
        alpha,
    );
    st.hit_zones.push((minus_rect, HitAction::NotchFitMinus));
    st.hit_zones.push((plus_rect, HitAction::NotchFitPlus));

    // Row 3: Clipboard Global Hotkey selector
    let y2 = y1 + row_h + gap;
    draw_text(
        "Clipboard Shortcut",
        CGRect::new(CGPoint::new(pad_x + 2.0, y2 + 3.5), CGSize::new(170.0, 15.0)),
        11.5,
        FontWeight::Medium,
        apple_white(0.88 * alpha),
        false,
    );
    let hk_rect = CGRect::new(
        CGPoint::new(pad_x + content_w - 72.0, y2),
        CGSize::new(72.0, 21.0),
    );
    draw_apple_button(
        hk_rect,
        st.config.clipboard_hotkey.label(),
        st.hovered_action == HitAction::CycleClipHotkey,
        Some(apple_blue(alpha)),
        alpha,
    );
    st.hit_zones.push((hk_rect, HitAction::CycleClipHotkey));

    // Row 4: Auto Volume HUD & Clipboard Auto-Save toggles side by side
    let y3 = y2 + row_h + gap + 2.0;
    let half_w = (content_w - 16.0) * 0.5;
    draw_text(
        "Volume HUD",
        CGRect::new(CGPoint::new(pad_x + 2.0, y3 + 3.0), CGSize::new(100.0, 15.0)),
        11.0,
        FontWeight::Medium,
        apple_white(0.86 * alpha),
        false,
    );
    let vol_tog_rect = CGRect::new(
        CGPoint::new(pad_x + half_w - 36.0, y3 + 1.0),
        CGSize::new(36.0, 19.0),
    );
    draw_apple_toggle(vol_tog_rect, st.config.volume_hud_enabled, alpha);
    st.hit_zones.push((vol_tog_rect, HitAction::ToggleVolumeHud));

    let right_x = pad_x + half_w + 16.0;
    draw_text(
        "Clip Auto-Save",
        CGRect::new(CGPoint::new(right_x, y3 + 3.0), CGSize::new(110.0, 15.0)),
        11.0,
        FontWeight::Medium,
        apple_white(0.86 * alpha),
        false,
    );
    let clip_tog_rect = CGRect::new(
        CGPoint::new(pad_x + content_w - 36.0, y3 + 1.0),
        CGSize::new(36.0, 19.0),
    );
    draw_apple_toggle(clip_tog_rect, st.config.clipboard_enabled, alpha);
    st.hit_zones.push((clip_tog_rect, HitAction::ToggleClipCapture));
}

fn render_call_overlay(
    st: &mut ViewState,
    pad_x: f64,
    top_y: f64,
    content_w: f64,
    alpha: f64,
) {
    let is_ringing = st.call_state.phase == CallPhase::Ringing;
    let cy = top_y + 34.0;

    // Left: Caller Avatar Circle + Pulsing Green Ring while ringing
    let av_d = 46.0;
    let av_rect = CGRect::new(
        CGPoint::new(pad_x, cy - av_d * 0.5),
        CGSize::new(av_d, av_d),
    );

    let (br, bg, bb) = st.call_state.app.brand_rgb();

    if is_ringing {
        let pulse = ((st.time * 3.2).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        let halo_pad = 3.0 + pulse * 4.5;
        let halo = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
            CGPoint::new(av_rect.origin.x - halo_pad, av_rect.origin.y - halo_pad),
            CGSize::new(av_d + halo_pad * 2.0, av_d + halo_pad * 2.0),
        ));
        NSColor::colorWithSRGBRed_green_blue_alpha(
            br,
            bg,
            bb,
            (0.55 * (1.0 - pulse * 0.55)) * alpha,
        )
        .setStroke();
        halo.setLineWidth(2.0);
        halo.stroke();
    }

    let av_circle = NSBezierPath::bezierPathWithOvalInRect(av_rect);
    let c1 = NSColor::colorWithSRGBRed_green_blue_alpha(
        (br * 0.85 + 0.10).clamp(0.0, 1.0),
        (bg * 0.85 + 0.10).clamp(0.0, 1.0),
        (bb * 0.85 + 0.10).clamp(0.0, 1.0),
        alpha,
    );
    let c2 = NSColor::colorWithSRGBRed_green_blue_alpha(
        (br * 0.45).clamp(0.0, 1.0),
        (bg * 0.45).clamp(0.0, 1.0),
        (bb * 0.45).clamp(0.0, 1.0),
        alpha,
    );
    if let Some(grad) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &c1, &c2) {
        grad.drawInBezierPath_angle(&av_circle, 135.0);
    }
    apple_white(0.22 * alpha).setStroke();
    av_circle.setLineWidth(0.75);
    av_circle.stroke();

    let initials = st.call_state.initials();
    draw_text(
        &initials,
        CGRect::new(
            CGPoint::new(av_rect.origin.x, cy - 9.0),
            CGSize::new(av_d, 18.0),
        ),
        16.0,
        FontWeight::Semibold,
        apple_white(0.95 * alpha),
        true,
    );

    // Center: Subtitle + Caller Name (or live timer + voice wave during active call)
    let text_x = pad_x + av_d + 13.0;
    let text_w = (content_w - av_d - 116.0).max(80.0);

    if is_ringing {
        draw_text(
            &st.call_state.subtitle,
            CGRect::new(CGPoint::new(text_x, cy - 18.0), CGSize::new(text_w, 14.0)),
            11.0,
            FontWeight::Regular,
            apple_white(0.55 * alpha),
            false,
        );
        draw_text(
            &st.call_state.caller_name,
            CGRect::new(CGPoint::new(text_x, cy - 1.0), CGSize::new(text_w, 20.0)),
            16.0,
            FontWeight::Semibold,
            apple_white(0.98 * alpha),
            false,
        );
    } else {
        draw_text(
            &st.call_state.caller_name,
            CGRect::new(CGPoint::new(text_x, cy - 19.0), CGSize::new(text_w, 18.0)),
            14.5,
            FontWeight::Semibold,
            apple_white(0.98 * alpha),
            false,
        );
        let dur_str = if st.call_state.is_muted {
            format!("{}  ·  Muted", st.call_state.duration_formatted())
        } else {
            st.call_state.duration_formatted()
        };
        draw_mono_text(
            &dur_str,
            CGRect::new(CGPoint::new(text_x, cy + 2.0), CGSize::new(text_w, 16.0)),
            12.0,
            true,
            if st.call_state.is_muted {
                apple_orange(alpha)
            } else {
                apple_green(alpha)
            },
            false,
        );
    }

    // Right: Iconic iPhone Dynamic Island Circular Action Buttons
    let btn_d = 38.0;
    let btn_y = cy - btn_d * 0.5;

    if is_ringing {
        let accept_rect = CGRect::new(
            CGPoint::new(pad_x + content_w - btn_d, btn_y),
            CGSize::new(btn_d, btn_d),
        );
        let decline_rect = CGRect::new(
            CGPoint::new(pad_x + content_w - btn_d * 2.0 - 12.0, btn_y),
            CGSize::new(btn_d, btn_d),
        );

        // Red Decline button
        let dec_hover = st.hovered_action == HitAction::CallDeclineOrEnd;
        let dec_circle = NSBezierPath::bezierPathWithOvalInRect(decline_rect);
        apple_red((if dec_hover { 1.0 } else { 0.90 }) * alpha).setFill();
        dec_circle.fill();
        draw_phone_icon(
            CGPoint::new(decline_rect.origin.x + btn_d * 0.5, cy),
            true,
            apple_white(alpha),
        );

        // Green Accept button
        let acc_hover = st.hovered_action == HitAction::CallAccept;
        let acc_circle = NSBezierPath::bezierPathWithOvalInRect(accept_rect);
        apple_green((if acc_hover { 1.0 } else { 0.92 }) * alpha).setFill();
        acc_circle.fill();
        draw_phone_icon(
            CGPoint::new(accept_rect.origin.x + btn_d * 0.5, cy),
            false,
            apple_white(alpha),
        );

        st.hit_zones.push((decline_rect, HitAction::CallDeclineOrEnd));
        st.hit_zones.push((accept_rect, HitAction::CallAccept));
    } else {
        let end_rect = CGRect::new(
            CGPoint::new(pad_x + content_w - btn_d, btn_y),
            CGSize::new(btn_d, btn_d),
        );
        let mute_rect = CGRect::new(
            CGPoint::new(pad_x + content_w - btn_d * 2.0 - 12.0, btn_y),
            CGSize::new(btn_d, btn_d),
        );

        // Mute Mic button
        let mute_hover = st.hovered_action == HitAction::CallMuteToggle;
        let mute_circle = NSBezierPath::bezierPathWithOvalInRect(mute_rect);
        if st.call_state.is_muted {
            apple_white((if mute_hover { 0.98 } else { 0.90 }) * alpha).setFill();
        } else {
            apple_white((if mute_hover { 0.24 } else { 0.14 }) * alpha).setFill();
        }
        mute_circle.fill();
        draw_mic_icon(
            CGPoint::new(mute_rect.origin.x + btn_d * 0.5, cy),
            st.call_state.is_muted,
            if st.call_state.is_muted {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.05, 0.05, 0.07, alpha)
            } else {
                apple_white(0.92 * alpha)
            },
        );

        // Red End Call button
        let end_hover = st.hovered_action == HitAction::CallDeclineOrEnd;
        let end_circle = NSBezierPath::bezierPathWithOvalInRect(end_rect);
        apple_red((if end_hover { 1.0 } else { 0.90 }) * alpha).setFill();
        end_circle.fill();
        draw_phone_icon(
            CGPoint::new(end_rect.origin.x + btn_d * 0.5, cy),
            true,
            apple_white(alpha),
        );

        st.hit_zones.push((mute_rect, HitAction::CallMuteToggle));
        st.hit_zones.push((end_rect, HitAction::CallDeclineOrEnd));
    }
}

fn draw_phone_icon(c: CGPoint, hangup: bool, color: Retained<NSColor>) {
    color.setStroke();
    color.setFill();
    if hangup {
        // Horizontal downward-curved handset (End / Decline call)
        let arc = NSBezierPath::bezierPath();
        arc.setLineWidth(2.6);
        arc.setLineCapStyle(NSLineCapStyle::Round);
        arc.moveToPoint(CGPoint::new(c.x - 6.8, c.y + 1.8));
        arc.curveToPoint_controlPoint1_controlPoint2(
            CGPoint::new(c.x + 6.8, c.y + 1.8),
            CGPoint::new(c.x - 3.2, c.y - 3.4),
            CGPoint::new(c.x + 3.2, c.y - 3.4),
        );
        arc.stroke();
    } else {
        // Diagonal upward handset (Accept / Active call)
        let arc = NSBezierPath::bezierPath();
        arc.setLineWidth(2.4);
        arc.setLineCapStyle(NSLineCapStyle::Round);
        arc.moveToPoint(CGPoint::new(c.x - 4.8, c.y - 4.8));
        arc.curveToPoint_controlPoint1_controlPoint2(
            CGPoint::new(c.x + 4.8, c.y + 4.8),
            CGPoint::new(c.x - 5.2, c.y + 1.8),
            CGPoint::new(c.x - 1.8, c.y + 5.2),
        );
        arc.stroke();
    }
}

fn draw_mic_icon(c: CGPoint, muted: bool, color: Retained<NSColor>) {
    color.setStroke();
    color.setFill();
    let capsule = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        CGRect::new(CGPoint::new(c.x - 2.6, c.y - 6.4), CGSize::new(5.2, 8.4)),
        2.6,
        2.6,
    );
    capsule.fill();

    let cup = NSBezierPath::bezierPath();
    cup.setLineWidth(1.4);
    cup.setLineCapStyle(NSLineCapStyle::Round);
    cup.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
        CGPoint::new(c.x, c.y - 1.2),
        5.0,
        15.0,
        165.0,
        false,
    );
    cup.moveToPoint(CGPoint::new(c.x, c.y + 3.8));
    cup.lineToPoint(CGPoint::new(c.x, c.y + 6.8));
    cup.moveToPoint(CGPoint::new(c.x - 2.8, c.y + 6.8));
    cup.lineToPoint(CGPoint::new(c.x + 2.8, c.y + 6.8));
    cup.stroke();

    if muted {
        let slash = NSBezierPath::bezierPath();
        slash.setLineWidth(1.7);
        slash.setLineCapStyle(NSLineCapStyle::Round);
        slash.moveToPoint(CGPoint::new(c.x - 6.0, c.y - 6.0));
        slash.lineToPoint(CGPoint::new(c.x + 6.0, c.y + 6.0));
        slash.stroke();
    }
}

fn draw_theme_backdrop(
    theme: ThemeId,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    time: f64,
    alpha: f64,
) {
    match theme {
        ThemeId::Tet => {
            // 1. Curved dark-gold apricot branch sweeping from bottom-left & bottom-right corners
            let branch_l = NSBezierPath::bezierPath();
            branch_l.setLineWidth(1.6);
            branch_l.setLineCapStyle(NSLineCapStyle::Round);
            branch_l.moveToPoint(CGPoint::new(x - 2.0, y + h - 8.0));
            branch_l.curveToPoint_controlPoint1_controlPoint2(
                CGPoint::new(x + 54.0, y + h - 34.0),
                CGPoint::new(x + 18.0, y + h - 10.0),
                CGPoint::new(x + 36.0, y + h - 28.0),
            );
            NSColor::colorWithSRGBRed_green_blue_alpha(0.68, 0.42, 0.14, 0.55 * alpha).setStroke();
            branch_l.stroke();

            let branch_r = NSBezierPath::bezierPath();
            branch_r.setLineWidth(1.6);
            branch_r.setLineCapStyle(NSLineCapStyle::Round);
            branch_r.moveToPoint(CGPoint::new(x + w + 2.0, y + h - 6.0));
            branch_r.curveToPoint_controlPoint1_controlPoint2(
                CGPoint::new(x + w - 58.0, y + h - 32.0),
                CGPoint::new(x + w - 20.0, y + h - 8.0),
                CGPoint::new(x + w - 38.0, y + h - 26.0),
            );
            branch_r.stroke();

            // 2. Crisp 5-petal Golden Hoa Mai blossoms on both branches
            draw_hoa_mai(CGPoint::new(x + 20.0, y + h - 16.0), 8.5, 0.85 * alpha);
            draw_hoa_mai(CGPoint::new(x + 42.0, y + h - 29.0), 6.0, 0.72 * alpha);
            draw_hoa_mai(CGPoint::new(x + w - 22.0, y + h - 15.0), 9.0, 0.85 * alpha);
            draw_hoa_mai(CGPoint::new(x + w - 46.0, y + h - 28.0), 6.2, 0.72 * alpha);

            // 3. Cute miniature red-and-gold Tết lanterns hanging gently at top-left & top-right corners
            let sway = (time * 1.8).sin() * 1.8;
            draw_tet_lantern(CGPoint::new(x + 14.0 + sway, y + 26.0), 0.78 * alpha);
            draw_tet_lantern(CGPoint::new(x + w - 14.0 - sway, y + 26.0), 0.78 * alpha);
        }
        ThemeId::Christmas => {
            // 1. Warm glowing Christmas fairy string lights along the bottom edge
            let bulb_colors = [
                (1.0, 0.26, 0.24),  // Red
                (1.0, 0.84, 0.18),  // Warm Gold
                (0.22, 0.90, 0.48), // Pine Green
                (0.35, 0.78, 1.0),  // Ice Blue
            ];
            let wire = NSBezierPath::bezierPath();
            wire.setLineWidth(1.0);
            wire.moveToPoint(CGPoint::new(x + 12.0, y + h - 7.0));
            wire.curveToPoint_controlPoint1_controlPoint2(
                CGPoint::new(x + w - 12.0, y + h - 7.0),
                CGPoint::new(x + w * 0.35, y + h - 1.5),
                CGPoint::new(x + w * 0.65, y + h - 1.5),
            );
            apple_white(0.22 * alpha).setStroke();
            wire.stroke();

            let count = 11;
            for i in 0..count {
                let t = (i as f64 + 0.5) / count as f64;
                let bx = x + 16.0 + t * (w - 32.0);
                let sag = (t * PI).sin() * 3.2;
                let by = y + h - 7.0 + sag;
                let (r, g, b) = bulb_colors[i % bulb_colors.len()];
                let twinkle = 0.65 + 0.35 * (time * 3.0 + i as f64 * 0.9).sin();

                // Soft glowing halo
                let halo = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(bx - 6.0, by - 6.0),
                    CGSize::new(12.0, 12.0),
                ));
                NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.22 * twinkle * alpha).setFill();
                halo.fill();

                // Crisp bright bulb core
                let bulb = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(bx - 2.3, by - 2.3),
                    CGSize::new(4.6, 4.6),
                ));
                NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 0.95 * twinkle * alpha).setFill();
                bulb.fill();
            }

            // 2. Crisp 6-pointed geometric snowflakes drifting softly
            for i in 0..6 {
                let fi = i as f64;
                let sx = x + 18.0 + ((fi * 67.3 + (time * 0.9 + fi).sin() * 8.0) % (w - 36.0)).abs();
                let sy = y + 20.0 + ((fi * 33.7 + time * (7.0 + (i % 3) as f64 * 2.5)) % (h - 34.0));
                let r = 3.2 + (i % 2) as f64 * 1.4;
                draw_snowflake(CGPoint::new(sx, sy), r, 0.34 * alpha);
            }
        }
        ThemeId::Minions => {
            // 1. Subtle Banana-Yellow overalls stitching along the bottom curve
            let stitch = NSBezierPath::bezierPath();
            stitch.setLineWidth(1.2);
            let dashes: [f64; 2] = [5.0, 5.0];
            unsafe {
                stitch.setLineDash_count_phase(dashes.as_ptr(), 2, 0.0);
            }
            stitch.moveToPoint(CGPoint::new(x + 20.0, y + h - 5.5));
            stitch.lineToPoint(CGPoint::new(x + w - 76.0, y + h - 5.5));
            NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.86, 0.10, 0.35 * alpha).setStroke();
            stitch.stroke();

            // 2. Iconic Minion Double-Goggle Eyes peeking in the bottom-right corner!
            let gx = x + w - 38.0;
            let gy = y + h - 22.0;

            // Black goggle strap
            let strap = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(CGPoint::new(gx - 28.0, gy - 3.5), CGSize::new(56.0, 7.0)),
                2.0,
                2.0,
            );
            NSColor::colorWithSRGBRed_green_blue_alpha(0.05, 0.06, 0.08, 0.85 * alpha).setFill();
            strap.fill();

            // Two cute metallic goggle eyes looking slightly toward the center
            let look_x = (time * 0.8).sin() * 1.5 - 1.2;
            for dx in [-11.5, 11.5] {
                let cx = gx + dx;
                // Silver metallic goggle frame
                let outer = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(cx - 11.5, gy - 11.5),
                    CGSize::new(23.0, 23.0),
                ));
                NSColor::colorWithSRGBRed_green_blue_alpha(0.68, 0.72, 0.78, 0.90 * alpha).setFill();
                outer.fill();

                // White sclera
                let eye = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(cx - 8.2, gy - 8.2),
                    CGSize::new(16.4, 16.4),
                ));
                NSColor::colorWithSRGBRed_green_blue_alpha(0.98, 0.98, 1.0, 0.95 * alpha).setFill();
                eye.fill();

                // Warm brown iris
                let iris = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(cx + look_x - 4.0, gy - 4.0),
                    CGSize::new(8.0, 8.0),
                ));
                NSColor::colorWithSRGBRed_green_blue_alpha(0.45, 0.26, 0.10, 0.95 * alpha).setFill();
                iris.fill();

                // Black pupil
                let pupil = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(cx + look_x - 2.1, gy - 2.1),
                    CGSize::new(4.2, 4.2),
                ));
                NSColor::colorWithSRGBRed_green_blue_alpha(0.04, 0.04, 0.05, alpha).setFill();
                pupil.fill();

                // Specular white glint
                let glint = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                    CGPoint::new(cx + look_x - 2.6, gy - 3.2),
                    CGSize::new(2.0, 2.0),
                ));
                apple_white(0.95 * alpha).setFill();
                glint.fill();
            }
        }
        _ => {}
    }
}

fn draw_hoa_mai(c: CGPoint, radius: f64, alpha: f64) {
    // 5 golden petals around the center
    let petal_r = radius * 0.48;
    let dist = radius * 0.56;
    for i in 0..5 {
        let angle = (i as f64) * (2.0 * PI / 5.0) - PI * 0.5;
        let px = c.x + angle.cos() * dist;
        let py = c.y + angle.sin() * dist;
        let petal = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
            CGPoint::new(px - petal_r, py - petal_r),
            CGSize::new(petal_r * 2.0, petal_r * 2.0),
        ));
        NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.84, 0.10, alpha).setFill();
        petal.fill();
    }
    // Warm crimson/orange pistil center
    let core_r = radius * 0.24;
    let core = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
        CGPoint::new(c.x - core_r, c.y - core_r),
        CGSize::new(core_r * 2.0, core_r * 2.0),
    ));
    NSColor::colorWithSRGBRed_green_blue_alpha(0.95, 0.25, 0.12, alpha).setFill();
    core.fill();
}

fn draw_tet_lantern(top: CGPoint, alpha: f64) {
    // String
    let line = NSBezierPath::bezierPath();
    line.setLineWidth(1.0);
    line.moveToPoint(CGPoint::new(top.x, top.y - 6.0));
    line.lineToPoint(CGPoint::new(top.x, top.y));
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.84, 0.14, alpha).setStroke();
    line.stroke();

    // Red lantern body
    let body = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
        CGPoint::new(top.x - 5.5, top.y),
        CGSize::new(11.0, 12.5),
    ));
    NSColor::colorWithSRGBRed_green_blue_alpha(0.92, 0.14, 0.14, alpha).setFill();
    body.fill();
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.84, 0.14, 0.8 * alpha).setStroke();
    body.setLineWidth(0.9);
    body.stroke();

    // Gold top & bottom caps + tassel
    let cap_top = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        CGRect::new(CGPoint::new(top.x - 3.0, top.y - 1.0), CGSize::new(6.0, 2.2)),
        0.8,
        0.8,
    );
    let cap_bot = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        CGRect::new(CGPoint::new(top.x - 3.0, top.y + 11.5), CGSize::new(6.0, 2.2)),
        0.8,
        0.8,
    );
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.84, 0.14, alpha).setFill();
    cap_top.fill();
    cap_bot.fill();

    let tassel = NSBezierPath::bezierPath();
    tassel.setLineWidth(1.1);
    tassel.moveToPoint(CGPoint::new(top.x, top.y + 13.7));
    tassel.lineToPoint(CGPoint::new(top.x, top.y + 18.5));
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.78, 0.14, alpha).setStroke();
    tassel.stroke();
}

fn draw_snowflake(c: CGPoint, r: f64, alpha: f64) {
    apple_white(alpha).setStroke();
    let p = NSBezierPath::bezierPath();
    p.setLineWidth(0.9);
    p.setLineCapStyle(NSLineCapStyle::Round);
    for i in 0..3 {
        let angle = (i as f64) * (PI / 3.0);
        let dx = angle.cos() * r;
        let dy = angle.sin() * r;
        p.moveToPoint(CGPoint::new(c.x - dx, c.y - dy));
        p.lineToPoint(CGPoint::new(c.x + dx, c.y + dy));
    }
    p.stroke();
}

// --- Apple Vector Icons & Primitives ---

fn draw_tab_icon(tab: IslandTab, c: CGPoint, color: Retained<NSColor>) {
    match tab {
        IslandTab::Music => {
            color.setFill();
            color.setStroke();
            // Crisp eighth-note pair
            let n1 = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                CGPoint::new(c.x - 5.2, c.y + 1.5),
                CGSize::new(3.6, 2.8),
            ));
            let n2 = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                CGPoint::new(c.x + 1.2, c.y + 0.5),
                CGSize::new(3.6, 2.8),
            ));
            n1.fill();
            n2.fill();
            let stems = NSBezierPath::bezierPath();
            stems.setLineWidth(1.25);
            stems.moveToPoint(CGPoint::new(c.x - 2.0, c.y + 2.6));
            stems.lineToPoint(CGPoint::new(c.x - 2.0, c.y - 3.8));
            stems.lineToPoint(CGPoint::new(c.x + 4.4, c.y - 4.8));
            stems.lineToPoint(CGPoint::new(c.x + 4.4, c.y + 1.6));
            stems.stroke();
        }
        IslandTab::System => {
            color.setStroke();
            // Minimal speedometer / gauge arc
            let arc = NSBezierPath::bezierPath();
            arc.setLineWidth(1.3);
            arc.setLineCapStyle(NSLineCapStyle::Round);
            arc.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                CGPoint::new(c.x, c.y + 1.0),
                4.8,
                145.0,
                35.0,
                false,
            );
            arc.stroke();
            let needle = NSBezierPath::bezierPath();
            needle.setLineWidth(1.3);
            needle.setLineCapStyle(NSLineCapStyle::Round);
            needle.moveToPoint(CGPoint::new(c.x, c.y + 1.5));
            needle.lineToPoint(CGPoint::new(c.x + 2.5, c.y - 2.2));
            needle.stroke();
        }
        IslandTab::Timer => {
            color.setStroke();
            let ring = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
                CGPoint::new(c.x - 4.5, c.y - 3.5),
                CGSize::new(9.0, 9.0),
            ));
            ring.setLineWidth(1.25);
            ring.stroke();
            let hands = NSBezierPath::bezierPath();
            hands.setLineWidth(1.25);
            hands.setLineCapStyle(NSLineCapStyle::Round);
            // Top crown
            hands.moveToPoint(CGPoint::new(c.x - 1.8, c.y - 5.2));
            hands.lineToPoint(CGPoint::new(c.x + 1.8, c.y - 5.2));
            // Hand
            hands.moveToPoint(CGPoint::new(c.x, c.y + 1.0));
            hands.lineToPoint(CGPoint::new(c.x + 2.0, c.y - 1.2));
            hands.stroke();
        }
        IslandTab::Clipboard | IslandTab::Settings => {
            color.setStroke();
            let board = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(CGPoint::new(c.x - 4.0, c.y - 3.8), CGSize::new(8.0, 9.2)),
                1.6,
                1.6,
            );
            board.setLineWidth(1.2);
            board.stroke();
            let clip = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(CGPoint::new(c.x - 2.0, c.y - 5.0), CGSize::new(4.0, 2.2)),
                0.8,
                0.8,
            );
            clip.setLineWidth(1.1);
            clip.stroke();
        }
    }
}

fn draw_gear_icon(c: CGPoint, color: Retained<NSColor>) {
    color.setStroke();
    let ring = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
        CGPoint::new(c.x - 3.2, c.y - 3.2),
        CGSize::new(6.4, 6.4),
    ));
    ring.setLineWidth(1.3);
    ring.stroke();

    let teeth = NSBezierPath::bezierPath();
    teeth.setLineWidth(1.4);
    teeth.setLineCapStyle(NSLineCapStyle::Round);
    for i in 0..8 {
        let angle = (i as f64) * PI / 4.0;
        let dx = angle.cos();
        let dy = angle.sin();
        teeth.moveToPoint(CGPoint::new(c.x + dx * 4.2, c.y + dy * 4.2));
        teeth.lineToPoint(CGPoint::new(c.x + dx * 5.8, c.y + dy * 5.8));
    }
    teeth.stroke();
}

fn draw_copy_icon(c: CGPoint, color: Retained<NSColor>) {
    color.setStroke();
    // Back sheet (top-left)
    let back = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        CGRect::new(CGPoint::new(c.x - 4.2, c.y - 4.4), CGSize::new(5.8, 6.8)),
        1.2,
        1.2,
    );
    back.setLineWidth(1.1);
    back.stroke();
    // Front sheet (bottom-right)
    let front_rect = CGRect::new(CGPoint::new(c.x - 1.6, c.y - 2.2), CGSize::new(5.8, 6.8));
    let front = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(front_rect, 1.2, 1.2);
    NSColor::colorWithSRGBRed_green_blue_alpha(0.06, 0.06, 0.07, 0.95).setFill();
    front.fill();
    front.setLineWidth(1.15);
    front.stroke();
}

fn draw_checkmark_icon(c: CGPoint, color: Retained<NSColor>) {
    color.setStroke();
    let p = NSBezierPath::bezierPath();
    p.setLineWidth(1.5);
    p.setLineCapStyle(NSLineCapStyle::Round);
    p.moveToPoint(CGPoint::new(c.x - 3.4, c.y + 0.2));
    p.lineToPoint(CGPoint::new(c.x - 1.0, c.y + 2.8));
    p.lineToPoint(CGPoint::new(c.x + 3.6, c.y - 2.6));
    p.stroke();
}

fn draw_small_x_icon(c: CGPoint, color: Retained<NSColor>) {
    color.setStroke();
    let p = NSBezierPath::bezierPath();
    p.setLineWidth(1.3);
    p.setLineCapStyle(NSLineCapStyle::Round);
    let d = 3.0;
    p.moveToPoint(CGPoint::new(c.x - d, c.y - d));
    p.lineToPoint(CGPoint::new(c.x + d, c.y + d));
    p.moveToPoint(CGPoint::new(c.x + d, c.y - d));
    p.lineToPoint(CGPoint::new(c.x - d, c.y + d));
    p.stroke();
}

fn draw_apple_toggle(rect: CGRect, on: bool, alpha: f64) {
    let r = rect.size.height * 0.5;
    let track = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, r, r);
    if on {
        apple_green(alpha).setFill();
    } else {
        apple_white(0.18 * alpha).setFill();
    }
    track.fill();

    let knob_d = rect.size.height - 4.0;
    let knob_x = if on {
        rect.origin.x + rect.size.width - knob_d - 2.0
    } else {
        rect.origin.x + 2.0
    };
    let knob = NSBezierPath::bezierPathWithOvalInRect(CGRect::new(
        CGPoint::new(knob_x, rect.origin.y + 2.0),
        CGSize::new(knob_d, knob_d),
    ));
    apple_white(0.98 * alpha).setFill();
    knob.fill();
}

fn draw_speaker_icon(c: CGPoint, muted: bool, color: Retained<NSColor>) {
    color.setFill();
    color.setStroke();

    let body = NSBezierPath::bezierPath();
    body.moveToPoint(CGPoint::new(c.x - 5.5, c.y - 2.2));
    body.lineToPoint(CGPoint::new(c.x - 2.5, c.y - 2.2));
    body.lineToPoint(CGPoint::new(c.x + 1.0, c.y - 5.2));
    body.lineToPoint(CGPoint::new(c.x + 1.0, c.y + 5.2));
    body.lineToPoint(CGPoint::new(c.x - 2.5, c.y + 2.2));
    body.lineToPoint(CGPoint::new(c.x - 5.5, c.y + 2.2));
    body.closePath();
    body.fill();

    if muted {
        let slash = NSBezierPath::bezierPath();
        slash.setLineWidth(1.4);
        slash.setLineCapStyle(NSLineCapStyle::Round);
        slash.moveToPoint(CGPoint::new(c.x + 3.0, c.y - 2.4));
        slash.lineToPoint(CGPoint::new(c.x + 6.5, c.y + 2.4));
        slash.moveToPoint(CGPoint::new(c.x + 6.5, c.y - 2.4));
        slash.lineToPoint(CGPoint::new(c.x + 3.0, c.y + 2.4));
        slash.stroke();
    } else {
        for r in [3.2, 5.4] {
            let wave = NSBezierPath::bezierPath();
            wave.setLineWidth(1.25);
            wave.setLineCapStyle(NSLineCapStyle::Round);
            wave.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                CGPoint::new(c.x + 1.5, c.y),
                r,
                -42.0,
                42.0,
                false,
            );
            wave.stroke();
        }
    }
}

fn draw_battery_icon(
    origin: CGPoint,
    ratio: f64,
    charging: bool,
    fill_color: Retained<NSColor>,
    alpha: f64,
) {
    let w = 24.0;
    let h = 12.0;
    let body = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        CGRect::new(origin, CGSize::new(w, h)),
        3.2,
        3.2,
    );
    apple_white(0.42 * alpha).setStroke();
    body.setLineWidth(1.1);
    body.stroke();

    // Positive battery terminal nub
    let nub = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        CGRect::new(CGPoint::new(origin.x + w + 1.2, origin.y + 3.8), CGSize::new(2.0, 4.4)),
        1.0,
        1.0,
    );
    apple_white(0.42 * alpha).setFill();
    nub.fill();

    // Inner charge level bar
    let pad = 2.0;
    let max_fw = w - pad * 2.0;
    let fw = (max_fw * ratio.clamp(0.0, 1.0)).max(2.0);
    let fill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        CGRect::new(CGPoint::new(origin.x + pad, origin.y + pad), CGSize::new(fw, h - pad * 2.0)),
        1.6,
        1.6,
    );
    fill_color.setFill();
    fill.fill();

    if charging {
        // Crisp minimalist lightning bolt
        let cx = origin.x + w * 0.5;
        let cy = origin.y + h * 0.5;
        let bolt = NSBezierPath::bezierPath();
        bolt.moveToPoint(CGPoint::new(cx + 0.8, cy - 4.2));
        bolt.lineToPoint(CGPoint::new(cx - 2.6, cy + 0.5));
        bolt.lineToPoint(CGPoint::new(cx + 0.2, cy + 0.5));
        bolt.lineToPoint(CGPoint::new(cx - 0.8, cy + 4.2));
        bolt.lineToPoint(CGPoint::new(cx + 2.6, cy - 0.5));
        bolt.lineToPoint(CGPoint::new(cx - 0.2, cy - 0.5));
        bolt.closePath();
        NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.9 * alpha).setFill();
        bolt.fill();
    }
}

fn draw_activity_ring(
    center: CGPoint,
    radius: f64,
    line_w: f64,
    progress: f64,
    color: Retained<NSColor>,
    alpha: f64,
) {
    // Background track
    let track = NSBezierPath::bezierPath();
    track.setLineWidth(line_w);
    track.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
        center, radius, 0.0, 360.0, false,
    );
    apple_white(0.11 * alpha).setStroke();
    track.stroke();

    // Foreground arc starting at 12 o'clock (-90° in flipped coordinates)
    let p = progress.clamp(0.0, 1.0);
    if p > 0.005 {
        let arc = NSBezierPath::bezierPath();
        arc.setLineWidth(line_w);
        arc.setLineCapStyle(NSLineCapStyle::Round);
        let start = -90.0;
        let end = start + 360.0 * p;
        arc.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
            center, radius, start, end, false,
        );
        color.setStroke();
        arc.stroke();
    }
}

fn draw_mini_ring(
    center: CGPoint,
    radius: f64,
    line_w: f64,
    progress: f64,
    color: Retained<NSColor>,
    alpha: f64,
) {
    draw_activity_ring(center, radius, line_w, progress, color, alpha);
}

fn draw_simple_play_pause(c: CGPoint, is_playing: bool, color: Retained<NSColor>) {
    color.setFill();
    if is_playing {
        let l = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            CGRect::new(CGPoint::new(c.x - 4.5, c.y - 5.8), CGSize::new(3.2, 11.6)),
            1.2,
            1.2,
        );
        let r = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            CGRect::new(CGPoint::new(c.x + 1.3, c.y - 5.8), CGSize::new(3.2, 11.6)),
            1.2,
            1.2,
        );
        l.fill();
        r.fill();
    } else {
        let tri = NSBezierPath::bezierPath();
        tri.moveToPoint(CGPoint::new(c.x - 3.8, c.y - 6.0));
        tri.lineToPoint(CGPoint::new(c.x + 6.2, c.y));
        tri.lineToPoint(CGPoint::new(c.x - 3.8, c.y + 6.0));
        tri.closePath();
        tri.fill();
    }
}

fn draw_close_x_icon(c: CGPoint, color: Retained<NSColor>) {
    color.setStroke();
    let p = NSBezierPath::bezierPath();
    p.setLineWidth(1.8);
    p.setLineCapStyle(NSLineCapStyle::Round);
    let d = 4.6;
    p.moveToPoint(CGPoint::new(c.x - d, c.y - d));
    p.lineToPoint(CGPoint::new(c.x + d, c.y + d));
    p.moveToPoint(CGPoint::new(c.x + d, c.y - d));
    p.lineToPoint(CGPoint::new(c.x - d, c.y + d));
    p.stroke();
}

fn draw_progress_bar(rect: CGRect, ratio: f64, fill_color: Retained<NSColor>, alpha: f64) {
    let r = rect.size.height * 0.5;
    let track = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, r, r);
    apple_white(0.16 * alpha).setFill();
    track.fill();

    let clamped = ratio.clamp(0.0, 1.0);
    if clamped > 0.005 {
        let fill_rect = CGRect::new(
            rect.origin,
            CGSize::new((rect.size.width * clamped).max(rect.size.height), rect.size.height),
        );
        let fill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(fill_rect, r, r);
        fill_color.setFill();
        fill.fill();
    }
}

fn draw_apple_button(
    rect: CGRect,
    label: &str,
    hovered: bool,
    tint: Option<Retained<NSColor>>,
    alpha: f64,
) {
    let r = rect.size.height * 0.5;
    let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, r, r);
    let text_col = if let Some(t) = tint {
        let bg_a = if hovered { 0.30 } else { 0.18 };
        t.colorWithAlphaComponent(bg_a * alpha).setFill();
        path.fill();
        t
    } else {
        let bg_a = if hovered { 0.18 } else { 0.09 };
        apple_white(bg_a * alpha).setFill();
        path.fill();
        apple_white(0.90 * alpha)
    };

    draw_text(
        label,
        CGRect::new(
            CGPoint::new(rect.origin.x, rect.origin.y + (rect.size.height - 15.0) * 0.5),
            CGSize::new(rect.size.width, 15.0),
        ),
        11.5,
        FontWeight::Semibold,
        text_col,
        true,
    );
}

fn build_notch_path(
    ox: f64,
    oy: f64,
    w: f64,
    h: f64,
    ear: f64,
    bottom_r: f64,
) -> Retained<NSBezierPath> {
    let r = bottom_r.min((w - 2.0 * ear) * 0.45).min(h - ear).max(6.0);
    let path = NSBezierPath::bezierPath();

    path.moveToPoint(CGPoint::new(ox, oy));
    path.curveToPoint_controlPoint1_controlPoint2(
        CGPoint::new(ox + ear, oy + ear),
        CGPoint::new(ox + ear * 0.72, oy),
        CGPoint::new(ox + ear, oy + ear * 0.28),
    );
    path.lineToPoint(CGPoint::new(ox + ear, oy + h - r));
    path.curveToPoint_controlPoint1_controlPoint2(
        CGPoint::new(ox + ear + r, oy + h),
        CGPoint::new(ox + ear, oy + h - r * 0.35),
        CGPoint::new(ox + ear + r * 0.35, oy + h),
    );
    path.lineToPoint(CGPoint::new(ox + w - ear - r, oy + h));
    path.curveToPoint_controlPoint1_controlPoint2(
        CGPoint::new(ox + w - ear, oy + h - r),
        CGPoint::new(ox + w - ear - r * 0.35, oy + h),
        CGPoint::new(ox + w - ear, oy + h - r * 0.35),
    );
    path.lineToPoint(CGPoint::new(ox + w - ear, oy + ear));
    path.curveToPoint_controlPoint1_controlPoint2(
        CGPoint::new(ox + w, oy),
        CGPoint::new(ox + w - ear, oy + ear * 0.28),
        CGPoint::new(ox + w - ear * 0.72, oy),
    );
    path.closePath();
    path
}

fn draw_artwork(
    rect: CGRect,
    radius: f64,
    alpha: f64,
    image: Option<&NSImage>,
    time: f64,
) {
    let ctx = NSGraphicsContext::currentContext();
    if let Some(ref c) = ctx {
        c.saveGraphicsState();
    }
    let clip = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
    clip.addClip();

    if let Some(img) = image {
        let img_size = img.size();
        let src = CGRect::new(CGPoint::new(0.0, 0.0), img_size);
        unsafe {
            img.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                rect,
                src,
                objc2_app_kit::NSCompositingOperation::SourceOver,
                alpha,
                true,
                None,
            );
        }
    } else {
        // Apple Music signature pink-to-red gradient
        let shift = (time * 0.35).sin() * 0.05;
        let c1 = NSColor::colorWithSRGBRed_green_blue_alpha(
            1.0,
            (0.22 + shift).clamp(0.0, 1.0),
            0.38,
            alpha,
        );
        let c2 = NSColor::colorWithSRGBRed_green_blue_alpha(
            0.86,
            0.12,
            (0.48 - shift).clamp(0.0, 1.0),
            alpha,
        );
        if let Some(grad) =
            NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &c1, &c2)
        {
            grad.drawInBezierPath_angle(&clip, 135.0);
        }

        let cx = rect.origin.x + rect.size.width * 0.5;
        let cy = rect.origin.y + rect.size.height * 0.5;
        draw_tab_icon(IslandTab::Music, CGPoint::new(cx, cy), apple_white(0.95 * alpha));
    }

    if let Some(ref c) = ctx {
        c.restoreGraphicsState();
    }

    // Subtle Apple inner glass stroke on artwork
    apple_white(0.14 * alpha).setStroke();
    clip.setLineWidth(0.6);
    clip.stroke();
}

fn draw_visualizer(
    rect: CGRect,
    bars: usize,
    is_playing: bool,
    time: f64,
    palette: &ThemePalette,
    alpha: f64,
) {
    let gap = 2.4;
    let bar_w = ((rect.size.width - gap * (bars as f64 - 1.0)) / bars as f64).max(2.0);

    for i in 0..bars {
        let phase = i as f64 * 1.15;
        let norm = if is_playing {
            let s1 = (time * 5.6 + phase).sin();
            let s2 = (time * 9.3 + phase * 1.7).cos();
            let combined = (s1 * 0.6 + s2 * 0.4) * 0.5 + 0.5;
            0.22 + combined * 0.78
        } else {
            0.16
        };

        let bar_h = (rect.size.height * norm).max(2.5);
        let x = rect.origin.x + i as f64 * (bar_w + gap);
        let y = rect.origin.y + (rect.size.height - bar_h) * 0.5;

        let bar_rect = CGRect::new(CGPoint::new(x, y), CGSize::new(bar_w, bar_h));
        let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            bar_rect,
            bar_w * 0.5,
            bar_w * 0.5,
        );

        let t = i as f64 / (bars.saturating_sub(1).max(1)) as f64;
        let a = if is_playing { 0.95 * alpha } else { 0.36 * alpha };
        palette.wave_color(t, a).setFill();
        path.fill();
    }
}

#[derive(Clone, Copy)]
enum ControlIcon {
    Previous,
    SeekBack5,
    Play,
    Pause,
    SeekFwd5,
    Next,
}

fn draw_control_button(
    rect: CGRect,
    icon: ControlIcon,
    hovered: bool,
    primary: bool,
    alpha: f64,
) {
    let bg_alpha = if primary {
        if hovered { 0.24 } else { 0.14 }
    } else if hovered {
        0.16
    } else {
        0.0
    };

    if bg_alpha > 0.01 {
        let circle = NSBezierPath::bezierPathWithOvalInRect(rect);
        apple_white(bg_alpha * alpha).setFill();
        circle.fill();
    }

    let cx = rect.origin.x + rect.size.width * 0.5;
    let cy = rect.origin.y + rect.size.height * 0.5;

    let fg = apple_white((if hovered || primary { 0.98 } else { 0.82 }) * alpha);
    fg.setFill();

    match icon {
        ControlIcon::Play => {
            let tri = NSBezierPath::bezierPath();
            tri.moveToPoint(CGPoint::new(cx - 4.2, cy - 6.8));
            tri.lineToPoint(CGPoint::new(cx + 6.8, cy));
            tri.lineToPoint(CGPoint::new(cx - 4.2, cy + 6.8));
            tri.closePath();
            tri.fill();
        }
        ControlIcon::Pause => {
            let left = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(CGPoint::new(cx - 5.0, cy - 6.5), CGSize::new(3.6, 13.0)),
                1.3,
                1.3,
            );
            let right = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(CGPoint::new(cx + 1.4, cy - 6.5), CGSize::new(3.6, 13.0)),
                1.3,
                1.3,
            );
            left.fill();
            right.fill();
        }
        ControlIcon::Previous => {
            // Standard Apple backward.end.fill: vertical bar on left + left triangle (|◀)
            let bar = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(CGPoint::new(cx - 7.0, cy - 5.6), CGSize::new(2.2, 11.2)),
                0.8,
                0.8,
            );
            bar.fill();

            let tri = NSBezierPath::bezierPath();
            tri.moveToPoint(CGPoint::new(cx + 6.5, cy - 5.6));
            tri.lineToPoint(CGPoint::new(cx - 4.0, cy));
            tri.lineToPoint(CGPoint::new(cx + 6.5, cy + 5.6));
            tri.closePath();
            tri.fill();
        }
        ControlIcon::Next => {
            // Standard Apple forward.end.fill: right triangle + vertical bar on right (▶|)
            let tri = NSBezierPath::bezierPath();
            tri.moveToPoint(CGPoint::new(cx - 6.5, cy - 5.6));
            tri.lineToPoint(CGPoint::new(cx + 4.0, cy));
            tri.lineToPoint(CGPoint::new(cx - 6.5, cy + 5.6));
            tri.closePath();
            tri.fill();

            let bar = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                CGRect::new(CGPoint::new(cx + 4.8, cy - 5.6), CGSize::new(2.2, 11.2)),
                0.8,
                0.8,
            );
            bar.fill();
        }
        ControlIcon::SeekBack5 => {
            // Apple SF Symbol gobackward.5: 270° counter-clockwise arc + arrowhead + "5"
            fg.setStroke();
            let arc = NSBezierPath::bezierPath();
            arc.setLineWidth(1.5);
            arc.setLineCapStyle(NSLineCapStyle::Round);
            arc.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                CGPoint::new(cx, cy + 0.5),
                7.2,
                -90.0,
                180.0,
                false,
            );
            arc.stroke();

            // Left-pointing arrowhead at 12 o'clock
            let head = NSBezierPath::bezierPath();
            head.moveToPoint(CGPoint::new(cx - 3.6, cy - 6.7));
            head.lineToPoint(CGPoint::new(cx + 0.6, cy - 9.2));
            head.lineToPoint(CGPoint::new(cx + 0.6, cy - 4.2));
            head.closePath();
            head.fill();

            draw_mono_text(
                "5",
                CGRect::new(CGPoint::new(cx - 5.0, cy - 4.8), CGSize::new(10.0, 11.0)),
                8.5,
                true,
                fg,
                true,
            );
        }
        ControlIcon::SeekFwd5 => {
            // Apple SF Symbol goforward.5: 270° clockwise arc + arrowhead + "5"
            fg.setStroke();
            let arc = NSBezierPath::bezierPath();
            arc.setLineWidth(1.5);
            arc.setLineCapStyle(NSLineCapStyle::Round);
            arc.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
                CGPoint::new(cx, cy + 0.5),
                7.2,
                0.0,
                270.0,
                false,
            );
            arc.stroke();

            // Right-pointing arrowhead at 12 o'clock
            let head = NSBezierPath::bezierPath();
            head.moveToPoint(CGPoint::new(cx + 3.6, cy - 6.7));
            head.lineToPoint(CGPoint::new(cx - 0.6, cy - 9.2));
            head.lineToPoint(CGPoint::new(cx - 0.6, cy - 4.2));
            head.closePath();
            head.fill();

            draw_mono_text(
                "5",
                CGRect::new(CGPoint::new(cx - 5.0, cy - 4.8), CGSize::new(10.0, 11.0)),
                8.5,
                true,
                fg,
                true,
            );
        }
    }
}

#[derive(Clone, Copy)]
enum FontWeight {
    Regular,
    Medium,
    Semibold,
}

fn draw_text(
    text: &str,
    rect: CGRect,
    size: f64,
    weight: FontWeight,
    color: Retained<NSColor>,
    centered: bool,
) {
    let ns_str = NSString::from_str(text);
    let w = unsafe {
        match weight {
            FontWeight::Regular => NSFontWeightRegular,
            FontWeight::Medium => NSFontWeightMedium,
            FontWeight::Semibold => NSFontWeightSemibold,
        }
    };
    let _ = unsafe { (NSFontWeightBold, NSFontWeightLight) };
    let font = NSFont::systemFontOfSize_weight(size, w);

    let para = NSMutableParagraphStyle::new();
    para.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    if centered {
        para.setAlignment(objc2_app_kit::NSTextAlignment::Center);
    }

    unsafe {
        let keys: [&NSString; 3] = [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSParagraphStyleAttributeName,
        ];
        let vals: [&NSObject; 3] = [&font, &color, &para];
        let attrs = NSDictionary::from_slices(&keys, &vals);
        let _: () = msg_send![&ns_str, drawInRect: rect, withAttributes: &*attrs];
    }
}

fn draw_mono_text(
    text: &str,
    rect: CGRect,
    size: f64,
    bold: bool,
    color: Retained<NSColor>,
    centered: bool,
) {
    let ns_str = NSString::from_str(text);
    let w = unsafe {
        if bold {
            NSFontWeightSemibold
        } else {
            NSFontWeightRegular
        }
    };
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(size, w);

    let para = NSMutableParagraphStyle::new();
    para.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    if centered {
        para.setAlignment(objc2_app_kit::NSTextAlignment::Center);
    }

    unsafe {
        let keys: [&NSString; 3] = [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSParagraphStyleAttributeName,
        ];
        let vals: [&NSObject; 3] = [&font, &color, &para];
        let attrs = NSDictionary::from_slices(&keys, &vals);
        let _: () = msg_send![&ns_str, drawInRect: rect, withAttributes: &*attrs];
    }
}

fn format_time(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let mins = total / 60;
    let rem = total % 60;
    format!("{mins}:{rem:02}")
}

fn rect_contains(rect: CGRect, pt: CGPoint) -> bool {
    pt.x >= rect.origin.x
        && pt.x <= rect.origin.x + rect.size.width
        && pt.y >= rect.origin.y
        && pt.y <= rect.origin.y + rect.size.height
}

#[allow(dead_code)]
const _PI_REF: f64 = PI;
