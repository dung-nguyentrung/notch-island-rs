use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, DeclaredClass, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSPanel, NSScreen, NSStatusWindowLevel,
    NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
    NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceScreensDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSNotification, NSObject, NSRect, NSTimer};

/// Global sleep state shared with background pollers so closing the MacBook lid drops CPU to 0%.
static SYSTEM_ASLEEP: AtomicBool = AtomicBool::new(false);

pub fn is_system_asleep() -> bool {
    SYSTEM_ASLEEP.load(Ordering::Relaxed)
}

use crate::call::{CallManager, CallPhase};
use crate::config::CompactStyle;
use crate::hotkey::take_clipboard_hotkey_triggered;
use crate::media::MediaManager;
use crate::spring::Spring;
use crate::system::SystemMonitor;
use crate::view::{IslandTab, IslandView};

/// Fixed transparent canvas size so the NSWindow NEVER resizes during animation.
pub const CANVAS_WIDTH: f64 = 480.0;
pub const CANVAS_HEIGHT: f64 = 220.0;

#[derive(Debug, Clone, Copy)]
pub struct ScreenNotchMetrics {
    pub screen_frame: CGRect,
    pub has_notch: bool,
    pub notch_width: f64,
    pub notch_height: f64,
}

impl ScreenNotchMetrics {
    pub fn detect(mtm: MainThreadMarker) -> Self {
        let Some(screen) = NSScreen::mainScreen(mtm) else {
            return Self {
                screen_frame: CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1512.0, 982.0)),
                has_notch: false,
                notch_width: 190.0,
                notch_height: 32.0,
            };
        };

        let frame = screen.frame();
        let insets = screen.safeAreaInsets();
        let has_notch = insets.top > 0.0;

        let notch_height = if has_notch {
            insets.top.clamp(30.0, 42.0)
        } else {
            34.0
        };

        let notch_width = if has_notch {
            let left = screen.auxiliaryTopLeftArea();
            let right = screen.auxiliaryTopRightArea();
            let gap = frame.size.width - left.size.width - right.size.width;
            if gap > 100.0 && gap < 340.0 {
                gap
            } else {
                188.0
            }
        } else {
            190.0
        };

        Self {
            screen_frame: frame,
            has_notch,
            notch_width,
            notch_height,
        }
    }
}

pub struct ControllerState {
    pub panel: Retained<NSPanel>,
    pub view: Retained<IslandView>,
    pub media: Arc<MediaManager>,
    pub system: Arc<SystemMonitor>,
    pub call: Arc<CallManager>,
    pub metrics: ScreenNotchMetrics,
    pub width_spring: Spring,
    pub height_spring: Spring,
    pub expand_spring: Spring,
    pub pinned_expanded: bool,
    pub hovered: bool,
    pub mouse_leave_since: Option<Instant>,
    pub ignores_mouse: bool,
    pub timer_active_prev: bool,
    pub anim_timer: Option<Retained<NSTimer>>,
    pub last_redraw: Instant,
    pub start_time: Instant,
    pub last_tick: Instant,
}

pub struct ControllerIvars {
    pub state: RefCell<ControllerState>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "DynamicIslandController"]
    #[ivars = ControllerIvars]
    pub struct IslandController;

    impl IslandController {
        #[unsafe(method(tick:))]
        fn tick(&self, _timer: &NSTimer) {
            self.on_tick();
        }

        #[unsafe(method(toggleExpand:))]
        fn toggle_expand_action(&self, _sender: Option<&NSObject>) {
            let mut st = self.ivars().state.borrow_mut();
            st.pinned_expanded = !st.pinned_expanded;
        }

        #[unsafe(method(toggleDemo:))]
        fn toggle_demo_action(&self, _sender: Option<&NSObject>) {
            let st = self.ivars().state.borrow();
            st.media.toggle_demo_mode();
            st.view.set_tab(IslandTab::Music);
        }

        #[unsafe(method(openSystemTab:))]
        fn open_system_tab(&self, _sender: Option<&NSObject>) {
            let mut st = self.ivars().state.borrow_mut();
            st.view.set_tab(IslandTab::System);
            st.pinned_expanded = true;
        }

        #[unsafe(method(openTimerTab:))]
        fn open_timer_tab(&self, _sender: Option<&NSObject>) {
            let mut st = self.ivars().state.borrow_mut();
            st.view.set_tab(IslandTab::Timer);
            st.pinned_expanded = true;
        }

        #[unsafe(method(openClipTab:))]
        fn open_clip_tab(&self, _sender: Option<&NSObject>) {
            let mut st = self.ivars().state.borrow_mut();
            st.view.set_tab(IslandTab::Clipboard);
            st.pinned_expanded = true;
        }

        #[unsafe(method(openSettingsTab:))]
        fn open_settings_tab(&self, _sender: Option<&NSObject>) {
            let mut st = self.ivars().state.borrow_mut();
            st.view.set_tab(IslandTab::Settings);
            st.pinned_expanded = true;
        }

        #[unsafe(method(onSystemSleep:))]
        fn on_system_sleep(&self, _notif: Option<&NSNotification>) {
            SYSTEM_ASLEEP.store(true, Ordering::Relaxed);
            let mut st = self.ivars().state.borrow_mut();
            if let Some(t) = st.anim_timer.take() {
                t.invalidate();
            }
            st.hovered = false;
            st.pinned_expanded = false;
            st.panel.setIgnoresMouseEvents(true);
            st.ignores_mouse = true;
            st.panel.orderOut(None);
        }

        #[unsafe(method(onSystemWake:))]
        fn on_system_wake(&self, _notif: Option<&NSNotification>) {
            SYSTEM_ASLEEP.store(false, Ordering::Relaxed);
            let mtm = MainThreadMarker::from(self);
            let mut st = self.ivars().state.borrow_mut();

            // Re-detect notch/screen geometry in case display setup changed while asleep
            let metrics = ScreenNotchMetrics::detect(mtm);
            st.metrics = metrics;
            st.panel.setFrame_display(compute_canvas_rect(&metrics), false);
            st.panel.orderFrontRegardless();
            st.last_tick = Instant::now();
            st.last_redraw = Instant::now();

            if st.anim_timer.is_none() {
                unsafe {
                    let timer =
                        NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                            1.0 / 120.0,
                            self,
                            sel!(tick:),
                            None,
                            true,
                        );
                    timer.setTolerance(0.0);
                    st.anim_timer = Some(timer);
                }
            }
            st.view.setNeedsDisplay(true);
        }
    }
);

impl IslandController {
    pub fn new(
        mtm: MainThreadMarker,
        media: Arc<MediaManager>,
        system: Arc<SystemMonitor>,
        call: Arc<CallManager>,
    ) -> Retained<Self> {
        let metrics = ScreenNotchMetrics::detect(mtm);
        let canvas_frame = compute_canvas_rect(&metrics);

        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc::<NSPanel>(),
            canvas_frame,
            style,
            NSBackingStoreType::Buffered,
            false,
        );

        panel.setFloatingPanel(true);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setHidesOnDeactivate(false);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);
        panel.setIgnoresMouseEvents(true);
        panel.setLevel(NSStatusWindowLevel + 3);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );

        let view_frame = NSRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(CANVAS_WIDTH, CANVAS_HEIGHT),
        );
        let view = IslandView::new(
            mtm,
            view_frame,
            Arc::clone(&media),
            Arc::clone(&system),
            Arc::clone(&call),
            metrics.has_notch,
            metrics.notch_height,
        );
        view.setWantsLayer(true);
        panel.setContentView(Some(&view));
        panel.orderFrontRegardless();

        let cfg = view.config_snapshot();
        let initial_w = metrics.notch_width + cfg.notch_width_offset;
        let initial_h = metrics.notch_height;

        let now = Instant::now();
        let controller = mtm.alloc::<Self>().set_ivars(ControllerIvars {
            state: RefCell::new(ControllerState {
                panel,
                view,
                media,
                system,
                call,
                metrics,
                width_spring: Spring::new(initial_w, 420.0, 27.0),
                height_spring: Spring::new(initial_h, 420.0, 27.0),
                expand_spring: Spring::new(0.0, 380.0, 26.0),
                pinned_expanded: false,
                hovered: false,
                mouse_leave_since: None,
                ignores_mouse: true,
                timer_active_prev: false,
                anim_timer: None,
                last_redraw: now,
                start_time: now,
                last_tick: now,
            }),
        });
        let controller: Retained<Self> = unsafe { msg_send![super(controller), init] };

        unsafe {
            let timer = NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                1.0 / 120.0,
                &controller,
                sel!(tick:),
                None,
                true,
            );
            timer.setTolerance(0.0);
            controller.ivars().state.borrow_mut().anim_timer = Some(timer);

            // Subscribe to MacBook lid-close / sleep / wake notifications for 0% CPU sleep
            let ws = NSWorkspace::sharedWorkspace();
            let nc = ws.notificationCenter();
            nc.addObserver_selector_name_object(
                &controller,
                sel!(onSystemSleep:),
                Some(NSWorkspaceWillSleepNotification),
                None,
            );
            nc.addObserver_selector_name_object(
                &controller,
                sel!(onSystemSleep:),
                Some(NSWorkspaceScreensDidSleepNotification),
                None,
            );
            nc.addObserver_selector_name_object(
                &controller,
                sel!(onSystemWake:),
                Some(NSWorkspaceDidWakeNotification),
                None,
            );
            nc.addObserver_selector_name_object(
                &controller,
                sel!(onSystemWake:),
                Some(NSWorkspaceScreensDidWakeNotification),
                None,
            );
        }

        controller
    }

    fn on_tick(&self) {
        let mut st = self.ivars().state.borrow_mut();

        let now = Instant::now();
        let dt = now.duration_since(st.last_tick).as_secs_f64();
        st.last_tick = now;
        let elapsed = now.duration_since(st.start_time).as_secs_f64();

        // Handle global macOS Clipboard hotkey (e.g. ⌥⌘V) from any app!
        if take_clipboard_hotkey_triggered() {
            if st.pinned_expanded {
                st.pinned_expanded = false;
            } else {
                st.view.set_tab(IslandTab::Clipboard);
                st.pinned_expanded = true;
            }
        }

        let cfg = st.view.config_snapshot();
        let np = st.media.snapshot();
        let sys_stats = st.system.snapshot();
        let call_state = st.call.snapshot();
        let volume_hud = if cfg.volume_hud_enabled {
            st.system.volume_hud_active()
        } else {
            None
        };

        let canvas_frame = st.panel.frame();
        let cur_w = st.width_spring.value;
        let cur_h = st.height_spring.value;

        let pill_screen_x = canvas_frame.origin.x + (CANVAS_WIDTH - cur_w) * 0.5;
        let top_margin = if st.metrics.has_notch { 0.0 } else { 6.0 };
        let pill_screen_top = canvas_frame.origin.y + CANVAS_HEIGHT - top_margin;
        let pill_screen_y = pill_screen_top - cur_h;

        let mouse = NSEvent::mouseLocation();
        // When collapsed: strictly require the cursor to be INSIDE the actual black notch area
        // (zero outward padding, inset past the outer ears & 2pt above bottom edge) so hovering
        // near browser tabs or menu bar icons never triggers it accidentally.
        // When already expanded: keep a comfortable exit margin around the expanded card.
        let in_pill = if st.hovered {
            let pad = 8.0;
            mouse.x >= pill_screen_x - pad
                && mouse.x <= pill_screen_x + cur_w + pad
                && mouse.y >= pill_screen_y - pad
                && mouse.y <= pill_screen_top + 4.0
        } else {
            let ear_inset = if st.metrics.has_notch { 8.0 } else { 0.0 };
            mouse.x >= pill_screen_x + ear_inset
                && mouse.x <= pill_screen_x + cur_w - ear_inset
                && mouse.y >= pill_screen_y + 2.0
                && mouse.y <= pill_screen_top
        };

        if in_pill {
            st.hovered = true;
            st.mouse_leave_since = None;
        } else if st.hovered {
            match st.mouse_leave_since {
                None => st.mouse_leave_since = Some(now),
                Some(t) if now.duration_since(t).as_millis() >= 110 => {
                    st.hovered = false;
                    st.mouse_leave_since = None;
                }
                _ => {}
            }
        }

        let local_mouse = if in_pill {
            let lx = mouse.x - canvas_frame.origin.x;
            let ly = CANVAS_HEIGHT - (mouse.y - canvas_frame.origin.y);
            Some(CGPoint::new(lx, ly))
        } else {
            None
        };

        // Update view model first so we know if Timer is active / just finished
        let pill_w_prev = cur_w.clamp(120.0, CANVAS_WIDTH - 4.0);
        let pill_h_prev = cur_h.clamp(24.0, CANVAS_HEIGHT - 8.0);
        let (timer_active, timer_finished) = st.view.update_frame(
            np.clone(),
            sys_stats,
            call_state.clone(),
            volume_hud,
            pill_w_prev,
            pill_h_prev,
            st.expand_spring.value,
            elapsed,
            local_mouse,
        );

        let is_call_ringing = call_state.phase == CallPhase::Ringing;
        let is_call_active = call_state.phase == CallPhase::Active;
        let is_expanded = st.hovered || st.pinned_expanded || timer_finished || is_call_ringing;

        let should_ignore_mouse = !(is_expanded && in_pill);
        if should_ignore_mouse != st.ignores_mouse {
            st.panel.setIgnoresMouseEvents(should_ignore_mouse);
            st.ignores_mouse = should_ignore_mouse;
        }

        let (stiff, damp) = if is_expanded {
            (420.0, 26.0)
        } else {
            (500.0, 35.0)
        };
        st.width_spring.stiffness = stiff;
        st.width_spring.damping = damp;
        st.height_spring.stiffness = stiff;
        st.height_spring.damping = damp;

        let ear_extra = if st.metrics.has_notch { 28.0 } else { 0.0 };
        let base_notch_w = (st.metrics.notch_width + cfg.notch_width_offset).clamp(150.0, 320.0);
        let has_live_activity = volume_hud.is_some() || timer_active || np.has_track();

        let (target_w, target_h, target_expand) = if is_expanded {
            if is_call_ringing || is_call_active {
                // Sleek iPhone Dynamic Island call banner height
                let h = if st.metrics.has_notch {
                    st.metrics.notch_height + 76.0
                } else {
                    88.0
                };
                (406.0 + ear_extra, h, 1.0)
            } else {
                let h = if st.metrics.has_notch {
                    st.metrics.notch_height + 158.0
                } else {
                    168.0
                };
                (416.0 + ear_extra, h, 1.0)
            }
        } else if is_call_active {
            // Active call compact live activity: green phone icon left + live duration right
            (base_notch_w + 76.0, st.metrics.notch_height, 0.0)
        } else if volume_hud.is_some() {
            (base_notch_w + 84.0, st.metrics.notch_height, 0.0)
        } else if has_live_activity {
            match cfg.compact_style {
                CompactStyle::SlimWings => {
                    let extra = if timer_active { 76.0 } else { 54.0 };
                    (base_notch_w + extra, st.metrics.notch_height, 0.0)
                }
                CompactStyle::Hidden => (base_notch_w, st.metrics.notch_height, 0.0),
                CompactStyle::UnderNotch => {
                    let h = if st.metrics.has_notch {
                        st.metrics.notch_height + 26.0
                    } else {
                        34.0
                    };
                    (base_notch_w, h, 0.0)
                }
            }
        } else {
            (base_notch_w, st.metrics.notch_height, 0.0)
        };

        st.width_spring.set_target(target_w);
        st.height_spring.set_target(target_h);
        st.expand_spring.set_target(target_expand);

        let moved_w = st.width_spring.step(dt);
        let moved_h = st.height_spring.step(dt);
        let moved_e = st.expand_spring.step(dt);

        let pill_w = st.width_spring.value.clamp(120.0, CANVAS_WIDTH - 4.0);
        let pill_h = st.height_spring.value.clamp(24.0, CANVAS_HEIGHT - 8.0);

        let _ = st.view.update_frame(
            np.clone(),
            st.system.snapshot(),
            call_state,
            volume_hud,
            pill_w,
            pill_h,
            st.expand_spring.value,
            elapsed,
            local_mouse,
        );

        // Adaptive FPS:
        // - Full 120Hz while spring animations are actively moving (silky ProMotion)
        // - 30fps for visualizer / ringing pulse / expanded interactions (cuts CPU ~4x!)
        // - 5fps when idle
        let springs_moving = moved_w || moved_h || moved_e;
        let animating_content =
            np.is_playing || is_expanded || timer_active || is_call_ringing || is_call_active || volume_hud.is_some();
        let since_redraw = now.duration_since(st.last_redraw).as_millis();

        let should_redraw = springs_moving
            || timer_active != st.timer_active_prev
            || (animating_content && since_redraw >= 33)
            || since_redraw >= 250;

        st.timer_active_prev = timer_active;

        if should_redraw {
            st.last_redraw = now;
            st.view.setNeedsDisplay(true);
        }
    }
}

fn compute_canvas_rect(metrics: &ScreenNotchMetrics) -> CGRect {
    let sf = metrics.screen_frame;
    let x = sf.origin.x + (sf.size.width - CANVAS_WIDTH) * 0.5;
    let y = sf.origin.y + sf.size.height - CANVAS_HEIGHT;
    CGRect::new(CGPoint::new(x, y), CGSize::new(CANVAS_WIDTH, CANVAS_HEIGHT))
}
