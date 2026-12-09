/// Damped harmonic oscillator for smooth Apple-style spring animations.
#[derive(Debug, Clone)]
pub struct Spring {
    pub value: f64,
    pub target: f64,
    pub velocity: f64,
    pub stiffness: f64,
    pub damping: f64,
}

impl Spring {
    pub fn new(initial: f64, stiffness: f64, damping: f64) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    pub fn set_target(&mut self, target: f64) {
        self.target = target;
    }

    /// Advances the spring simulation by `dt` seconds.
    /// Returns true if the spring is still moving noticeably.
    pub fn step(&mut self, dt: f64) -> bool {
        let dt = dt.clamp(0.001, 0.05);
        let displacement = self.value - self.target;
        let force = -self.stiffness * displacement - self.damping * self.velocity;
        self.velocity += force * dt;
        self.value += self.velocity * dt;

        if (self.value - self.target).abs() < 0.08 && self.velocity.abs() < 0.4 {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}
