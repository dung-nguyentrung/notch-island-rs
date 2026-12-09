use std::process::Command;
use std::thread;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct IslandTimer {
    pub total_secs: f64,
    pub remaining_secs: f64,
    pub running: bool,
    pub finished_at: Option<Instant>,
    last_tick: Instant,
}

impl Default for IslandTimer {
    fn default() -> Self {
        Self {
            total_secs: 25.0 * 60.0,
            remaining_secs: 25.0 * 60.0,
            running: false,
            finished_at: None,
            last_tick: Instant::now(),
        }
    }
}

impl IslandTimer {
    pub fn set_preset(&mut self, minutes: u32) {
        let secs = (minutes as f64) * 60.0;
        self.total_secs = secs;
        self.remaining_secs = secs;
        self.running = true;
        self.finished_at = None;
        self.last_tick = Instant::now();
    }

    pub fn toggle_run(&mut self) {
        if self.remaining_secs <= 0.1 {
            self.remaining_secs = self.total_secs;
            self.finished_at = None;
        }
        self.running = !self.running;
        self.last_tick = Instant::now();
    }

    pub fn reset(&mut self) {
        self.remaining_secs = self.total_secs;
        self.running = false;
        self.finished_at = None;
        self.last_tick = Instant::now();
    }

    /// Advances timer; returns `true` on the exact frame it completes.
    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f64();
        self.last_tick = now;

        if self.running {
            self.remaining_secs = (self.remaining_secs - dt).max(0.0);
            if self.remaining_secs <= 0.0 {
                self.running = false;
                self.finished_at = Some(now);
                play_done_sound();
                return true;
            }
        }
        false
    }

    pub fn is_active(&self) -> bool {
        self.running
            || self
                .finished_at
                .map(|t| t.elapsed().as_secs() < 5)
                .unwrap_or(false)
    }

    pub fn is_recently_finished(&self) -> bool {
        self.finished_at
            .map(|t| t.elapsed().as_secs() < 4)
            .unwrap_or(false)
    }

    pub fn formatted(&self) -> String {
        let secs = self.remaining_secs.ceil() as u64;
        let m = secs / 60;
        let s = secs % 60;
        format!("{m:02}:{s:02}")
    }

    pub fn progress(&self) -> f64 {
        if self.total_secs <= 0.0 {
            0.0
        } else {
            (1.0 - self.remaining_secs / self.total_secs).clamp(0.0, 1.0)
        }
    }
}

fn play_done_sound() {
    thread::spawn(|| {
        let _ = Command::new("afplay")
            .arg("/System/Library/Sounds/Glass.aiff")
            .status();
    });
}
