use std::ffi::c_void;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct SystemStats {
    pub battery_pct: u8,
    pub is_charging: bool,
    pub has_battery: bool,
    pub cpu_pct: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub volume_pct: f32, // 0.0..=100.0
    pub is_muted: bool,
    pub last_volume_change: Option<Instant>,
}

impl Default for SystemStats {
    fn default() -> Self {
        Self {
            battery_pct: 100,
            is_charging: false,
            has_battery: true,
            cpu_pct: 0.0,
            ram_used_gb: 0.0,
            ram_total_gb: 16.0,
            volume_pct: 50.0,
            is_muted: false,
            last_volume_change: None,
        }
    }
}

pub struct SystemMonitor {
    stats: Arc<Mutex<SystemStats>>,
}

impl SystemMonitor {
    pub fn new() -> Arc<Self> {
        let initial_vol = get_system_volume().unwrap_or((50.0, false));
        let initial_ram_total = get_total_ram_gb();
        let monitor = Arc::new(Self {
            stats: Arc::new(Mutex::new(SystemStats {
                volume_pct: initial_vol.0,
                is_muted: initial_vol.1,
                ram_total_gb: initial_ram_total,
                ..Default::default()
            })),
        });

        // Fast 120ms volume poller via native CoreAudio FFI (instant HUD pop on hardware volume keys!)
        let vol_stats = Arc::clone(&monitor.stats);
        thread::spawn(move || {
            let mut prev_vol = initial_vol.0;
            let mut prev_mute = initial_vol.1;
            loop {
                if crate::island::is_system_asleep() {
                    thread::sleep(Duration::from_secs(2));
                    continue;
                }
                if let Some((vol, muted)) = get_system_volume() {
                    if (vol - prev_vol).abs() >= 0.8 || muted != prev_mute {
                        prev_vol = vol;
                        prev_mute = muted;
                        if let Ok(mut g) = vol_stats.lock() {
                            g.volume_pct = vol;
                            g.is_muted = muted;
                            g.last_volume_change = Some(Instant::now());
                        }
                    }
                }
                thread::sleep(Duration::from_millis(120));
            }
        });

        // 2s poller for Battery, CPU, and RAM
        let sys_stats = Arc::clone(&monitor.stats);
        thread::spawn(move || {
            let mut prev_cpu_ticks: Option<(u64, u64)> = None;
            loop {
                if crate::island::is_system_asleep() {
                    thread::sleep(Duration::from_secs(2));
                    continue;
                }
                let (batt_pct, charging, has_batt) = query_battery();
                let cpu = query_cpu_usage(&mut prev_cpu_ticks);
                let ram_used = query_used_ram_gb();

                if let Ok(mut g) = sys_stats.lock() {
                    g.battery_pct = batt_pct;
                    g.is_charging = charging;
                    g.has_battery = has_batt;
                    g.cpu_pct = cpu;
                    g.ram_used_gb = ram_used;
                }
                thread::sleep(Duration::from_secs(2));
            }
        });

        monitor
    }

    pub fn snapshot(&self) -> SystemStats {
        self.stats.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// Returns true if the volume changed within the last 1.8 seconds (for auto Volume HUD).
    pub fn volume_hud_active(&self) -> Option<(f32, bool)> {
        let g = self.stats.lock().ok()?;
        let t = g.last_volume_change?;
        if t.elapsed() < Duration::from_millis(1800) {
            Some((g.volume_pct, g.is_muted))
        } else {
            None
        }
    }

    pub fn set_volume(&self, pct: f32) {
        let target = pct.clamp(0.0, 100.0);
        if let Ok(mut g) = self.stats.lock() {
            g.volume_pct = target;
            g.is_muted = false;
            g.last_volume_change = Some(Instant::now());
        }
        thread::spawn(move || {
            let v = target.round() as i32;
            let _ = Command::new("osascript")
                .args(["-e", &format!("set volume output volume {v} without output muted")])
                .status();
        });
    }

    pub fn toggle_mute(&self) {
        let next_mute = {
            let mut g = match self.stats.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            g.is_muted = !g.is_muted;
            g.last_volume_change = Some(Instant::now());
            g.is_muted
        };
        thread::spawn(move || {
            let flag = if next_mute { "true" } else { "false" };
            let _ = Command::new("osascript")
                .args(["-e", &format!("set volume output muted {flag}")])
                .status();
        });
    }
}

/// Returns current local `(HH:MM, SS, "Wed, Dec 09")` using libc `localtime_r`.
pub fn local_clock_strings() -> (String, String, String) {
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: isize,
        tm_zone: *const i8,
    }
    extern "C" {
        fn time(t: *mut isize) -> isize;
        fn localtime_r(timep: *const isize, result: *mut Tm) -> *mut Tm;
    }

    const DAYS: [&str; 7] = ["CN", "T2", "T3", "T4", "T5", "T6", "T7"];
    unsafe {
        let now = time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed::<Tm>();
        localtime_r(&now, &mut tm);
        let hm = format!("{:02}:{:02}", tm.tm_hour, tm.tm_min);
        let sec = format!("{:02}", tm.tm_sec);
        let wday = DAYS.get(tm.tm_wday as usize).copied().unwrap_or("");
        let date = format!("{wday}, {:02}/{:02}", tm.tm_mday, tm.tm_mon + 1);
        (hm, sec, date)
    }
}

fn query_battery() -> (u8, bool, bool) {
    let Ok(out) = Command::new("pmset").args(["-g", "batt"]).output() else {
        return (100, false, false);
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut pct = 100u8;
    let mut has_batt = false;
    for token in text.split_whitespace() {
        if let Some(num) = token.strip_suffix("%;").or_else(|| token.strip_suffix('%')) {
            if let Ok(v) = num.parse::<u8>() {
                pct = v.min(100);
                has_batt = true;
                break;
            }
        }
    }
    let charging = text.contains("charging;")
        || text.contains("AC Power") && !text.contains("discharging");
    (pct, charging, has_batt)
}

// --- Native macOS Mach CPU & RAM queries (zero subprocess overhead) ---

fn query_cpu_usage(prev: &mut Option<(u64, u64)>) -> f32 {
    const HOST_CPU_LOAD_INFO: i32 = 3;
    const HOST_CPU_LOAD_INFO_COUNT: u32 = 4;

    extern "C" {
        fn mach_host_self() -> u32;
        fn host_statistics(
            host: u32,
            flavor: i32,
            info_out: *mut u32,
            count: *mut u32,
        ) -> i32;
    }

    let mut info = [0u32; 4]; // user, system, idle, nice
    let mut count = HOST_CPU_LOAD_INFO_COUNT;
    let kr = unsafe { host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, info.as_mut_ptr(), &mut count) };
    if kr != 0 {
        return 0.0;
    }

    let user = info[0] as u64;
    let sys = info[1] as u64;
    let idle = info[2] as u64;
    let nice = info[3] as u64;
    let active = user + sys + nice;
    let total = active + idle;

    let pct = if let Some((p_active, p_total)) = *prev {
        let d_active = active.saturating_sub(p_active);
        let d_total = total.saturating_sub(p_total);
        if d_total > 0 {
            ((d_active as f64 / d_total as f64) * 100.0) as f32
        } else {
            0.0
        }
    } else {
        0.0
    };
    *prev = Some((active, total));
    pct.clamp(0.0, 100.0)
}

fn get_total_ram_gb() -> f32 {
    extern "C" {
        fn sysctlbyname(
            name: *const i8,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *mut c_void,
            newlen: usize,
        ) -> i32;
    }
    let mut memsize: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    let ret = unsafe {
        sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut memsize as *mut u64).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if ret == 0 && memsize > 0 {
        memsize as f32 / (1024.0 * 1024.0 * 1024.0)
    } else {
        16.0
    }
}

fn query_used_ram_gb() -> f32 {
    const HOST_VM_INFO64: i32 = 4;

    #[repr(C)]
    #[derive(Default)]
    struct VmStatistics64 {
        free_count: u32,
        active_count: u32,
        inactive_count: u32,
        wire_count: u32,
        zero_fill_count: u64,
        reactivations: u64,
        pageins: u64,
        pageouts: u64,
        faults: u64,
        cow_faults: u64,
        lookups: u64,
        hits: u64,
        purges: u64,
        purgeable_count: u32,
        speculative_count: u32,
        decompressions: u64,
        compressions: u64,
        swapins: u64,
        swapouts: u64,
        compressor_page_count: u32,
        throttled_count: u32,
        external_page_count: u32,
        internal_page_count: u32,
        total_uncompressed_pages_in_compressor: u64,
    }

    extern "C" {
        fn mach_host_self() -> u32;
        fn host_page_size(host: u32, out_page_size: *mut usize) -> i32;
        fn host_statistics64(
            host: u32,
            flavor: i32,
            info_out: *mut i32,
            count: *mut u32,
        ) -> i32;
    }

    unsafe {
        let host = mach_host_self();
        let mut page_size: usize = 16384;
        let _ = host_page_size(host, &mut page_size);
        let mut vm = VmStatistics64::default();
        let mut count = (std::mem::size_of::<VmStatistics64>() / std::mem::size_of::<i32>()) as u32;
        let kr = host_statistics64(host, HOST_VM_INFO64, (&mut vm as *mut VmStatistics64).cast(), &mut count);
        if kr != 0 {
            return 0.0;
        }
        // Activity Monitor "Memory Used" ≈ active + wired + compressed
        let used_pages =
            vm.active_count as u64 + vm.wire_count as u64 + vm.compressor_page_count as u64;
        let bytes = used_pages * page_size as u64;
        bytes as f32 / (1024.0 * 1024.0 * 1024.0)
    }
}

// --- Native CoreAudio FFI for instant zero-latency Volume & Mute reading ---

fn get_system_volume() -> Option<(f32, bool)> {
    #[repr(C)]
    struct AudioObjectPropertyAddress {
        selector: u32,
        scope: u32,
        element: u32,
    }

    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyData(
            in_object_id: u32,
            in_address: *const AudioObjectPropertyAddress,
            in_qualifier_data_size: u32,
            in_qualifier_data: *const c_void,
            io_data_size: *mut u32,
            out_data: *mut c_void,
        ) -> i32;
    }

    const AUDIO_OBJECT_SYSTEM: u32 = 1;
    const K_PROP_DEFAULT_OUTPUT_DEVICE: u32 = u32::from_be_bytes(*b"dOut");
    const K_PROP_SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
    const K_PROP_SCOPE_OUTPUT: u32 = u32::from_be_bytes(*b"outp");
    const K_PROP_VIRTUAL_MAIN_VOLUME: u32 = u32::from_be_bytes(*b"vmvc");
    const K_PROP_VOLUME_SCALAR: u32 = u32::from_be_bytes(*b"volm");
    const K_PROP_MUTE: u32 = u32::from_be_bytes(*b"mute");

    unsafe {
        let mut device_id: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let addr = AudioObjectPropertyAddress {
            selector: K_PROP_DEFAULT_OUTPUT_DEVICE,
            scope: K_PROP_SCOPE_GLOBAL,
            element: 0,
        };
        if AudioObjectGetPropertyData(
            AUDIO_OBJECT_SYSTEM,
            &addr,
            0,
            std::ptr::null(),
            &mut size,
            (&mut device_id as *mut u32).cast(),
        ) != 0
            || device_id == 0
        {
            return None;
        }

        // Try virtual main volume first, then channel 0/1 scalar volume
        let mut vol: f32 = 0.0;
        let mut vol_ok = false;
        for (sel, elem) in [
            (K_PROP_VIRTUAL_MAIN_VOLUME, 0),
            (K_PROP_VOLUME_SCALAR, 0),
            (K_PROP_VOLUME_SCALAR, 1),
        ] {
            let mut vsz = std::mem::size_of::<f32>() as u32;
            let vaddr = AudioObjectPropertyAddress {
                selector: sel,
                scope: K_PROP_SCOPE_OUTPUT,
                element: elem,
            };
            if AudioObjectGetPropertyData(
                device_id,
                &vaddr,
                0,
                std::ptr::null(),
                &mut vsz,
                (&mut vol as *mut f32).cast(),
            ) == 0
            {
                vol_ok = true;
                break;
            }
        }
        if !vol_ok {
            return None;
        }

        let mut muted: u32 = 0;
        let mut msz = std::mem::size_of::<u32>() as u32;
        let maddr = AudioObjectPropertyAddress {
            selector: K_PROP_MUTE,
            scope: K_PROP_SCOPE_OUTPUT,
            element: 0,
        };
        let _ = AudioObjectGetPropertyData(
            device_id,
            &maddr,
            0,
            std::ptr::null(),
            &mut msz,
            (&mut muted as *mut u32).cast(),
        );

        Some(((vol * 100.0).clamp(0.0, 100.0), muted != 0))
    }
}
