//! Look and motion modelled on macOS: Apple HIG system colours, Spotlight-style panel, soft shadow,
//! springs like those of github.com/fursonek/smooth. Sizes are at 96 DPI and get scaled per monitor.

use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

pub struct Palette {
    pub background: Rgb,
    pub border: Rgb,
    pub text: Rgb,
    pub secondary: Rgb,
    pub accent: Rgb,
    pub keycap: Rgb,
    pub shadow: f32,
}

/// Apple HIG dark: label #F5F5F7, secondaryLabel, systemBlue #0A84FF, systemGray5 #3A3A3C keycaps.
pub const DARK: Palette = Palette {
    background: Rgb(0x26, 0x26, 0x28),
    border: Rgb(0x3D, 0x3D, 0x40),
    text: Rgb(0xF5, 0xF5, 0xF7),
    secondary: Rgb(0x98, 0x98, 0x9D),
    accent: Rgb(0x0A, 0x84, 0xFF),
    keycap: Rgb(0x3A, 0x3A, 0x3C),
    shadow: 0.45,
};

/// Apple HIG light: label #1D1D1F, secondaryLabel #6E6E73, systemBlue #007AFF, systemGray5 #E5E5EA keycaps.
pub const LIGHT: Palette = Palette {
    background: Rgb(0xF6, 0xF6, 0xF6),
    border: Rgb(0xD1, 0xD1, 0xD6),
    text: Rgb(0x1D, 0x1D, 0x1F),
    secondary: Rgb(0x6E, 0x6E, 0x73),
    accent: Rgb(0x00, 0x7A, 0xFF),
    keycap: Rgb(0xE5, 0xE5, 0xEA),
    shadow: 0.22,
};

pub const WHITE: Rgb = Rgb(0xFF, 0xFF, 0xFF);

/// SF Pro may only be used on Apple platforms, so the closest Windows faces stand in, best first.
pub const UI_FONTS: &[&str] = &["Segoe UI Variable Text", "Segoe UI"];
pub const MONO_FONTS: &[&str] = &["Cascadia Mono", "Consolas"];

pub const PANEL_WIDTH: i32 = 560;
pub const PANEL_RADIUS: i32 = 12;
pub const PANEL_PADDING: i32 = 14;
pub const PILL_HEIGHT: i32 = 34;
pub const PILL_BOTTOM: i32 = 24;
pub const HEADER_HEIGHT: i32 = 44;
pub const ROW_HEIGHT: i32 = 30;
pub const KEYCAP_RADIUS: i32 = 5;
pub const SHADOW_BLUR: i32 = 22;
pub const SHADOW_DROP: i32 = 8;
/// Vimium's marker size (11px bold, 1×3px padding, 3px corners), so a label hides as little as it does.
pub const HINT_HEIGHT: i32 = 15;
pub const HINT_PADDING: i32 = 3;
pub const HINT_RADIUS: i32 = 3;

/// The panel appears and leaves this far below its place, and grows from this part of its width.
pub const RISE: i32 = 12;
pub const APPEAR_WIDTH: f32 = 0.85;

/// Quick, with a small overshoot, for what arrives or changes shape.
pub const ARRIVE: Spring = Spring { frequency: 28.0, damping: 0.78 };
/// No overshoot: a bounce on the way out looks like a glitch.
pub const LEAVE: Spring = Spring { frequency: 50.0, damping: 0.99 };

/// `frequency` is in radians per second; `damping` is a ratio below 1.
#[derive(Clone, Copy)]
pub struct Spring {
    pub frequency: f32,
    pub damping: f32,
}

impl Spring {
    /// Position (as distance from the target) and velocity, `t` seconds after `distance` and `velocity`.
    fn sample(self, distance: f32, velocity: f32, t: f32) -> (f32, f32) {
        let decay = self.damping * self.frequency;
        let swing = self.frequency * (1.0 - self.damping * self.damping).sqrt();
        let b = (velocity + decay * distance) / swing;
        let (sin, cos) = (swing * t).sin_cos();
        let fade = (-decay * t).exp();
        let position = fade * (distance * cos + b * sin);
        (position, fade * swing * (b * cos - distance * sin) - decay * position)
    }

    /// Seconds until less than 1/2000 of the way is left.
    fn settle_time(self) -> f32 {
        2000f32.ln() / (self.damping * self.frequency)
    }
}

/// Values moving together on one spring. A new target takes over from the position and speed they have,
/// so an animation can be interrupted at any moment without a jump.
#[derive(Clone, Copy)]
pub struct Motion<const N: usize> {
    from: [f32; N],
    velocity: [f32; N],
    target: [f32; N],
    spring: Spring,
    start: Option<Instant>,
}

impl<const N: usize> Motion<N> {
    pub fn still(at: [f32; N]) -> Self {
        Self { from: at, velocity: [0.0; N], target: at, spring: ARRIVE, start: None }
    }

    pub fn go(&mut self, now: Instant, target: [f32; N], spring: Spring) {
        if target == self.target {
            return;
        }
        let (from, velocity) = self.sample(now);
        *self = Self { from, velocity, target, spring, start: Some(now) };
    }

    pub fn at(&self, now: Instant) -> [f32; N] {
        self.sample(now).0
    }

    pub fn settled(&self, now: Instant) -> bool {
        self.start.is_none_or(|start| now.duration_since(start).as_secs_f32() >= self.spring.settle_time())
    }

    fn sample(&self, now: Instant) -> ([f32; N], [f32; N]) {
        let Some(start) = self.start.filter(|_| !self.settled(now)) else { return (self.target, [0.0; N]) };
        let t = now.duration_since(start).as_secs_f32();
        let mut sampled = (self.target, [0.0; N]);
        for i in 0..N {
            let (distance, velocity) = self.spring.sample(self.from[i] - self.target[i], self.velocity[i], t);
            sampled.0[i] += distance;
            sampled.1[i] = velocity;
        }
        sampled
    }
}

/// Signed distance (pixels) from a pixel centre to a rounded rectangle: negative inside.
pub fn distance(x: i32, y: i32, left: i32, top: i32, right: i32, bottom: i32, radius: i32) -> f32 {
    let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
    let r = radius as f32;
    let (hw, hh) = ((right - left) as f32 / 2.0, (bottom - top) as f32 / 2.0);
    let (mx, my) = (left as f32 + hw, top as f32 + hh);
    let qx = (cx - mx).abs() - (hw - r);
    let qy = (cy - my).abs() - (hh - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// The columns of row `y` that a rounded rectangle covers fully, corners left out; empty for a row outside it.
pub fn solid_columns(y: i32, left: i32, top: i32, right: i32, bottom: i32, radius: i32) -> std::ops::Range<i32> {
    if y < top || y >= bottom {
        left..left
    } else if y < top + radius || y >= bottom - radius {
        left + radius..right - radius
    } else {
        left..right
    }
}

/// How much of a pixel at `distance` the shape covers: antialiased over one pixel.
pub fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// Shadow opacity at `distance` from the shape's edge: full at `blur` inside, half on the edge, nothing at `blur` outside.
pub fn shadow(distance: f32, blur: f32, strength: f32) -> f32 {
    let t = ((distance + blur) / (2.0 * blur)).clamp(0.0, 1.0);
    strength * (1.0 - t * t * (3.0 - 2.0 * t))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn distance_is_negative_inside_and_positive_outside() {
        assert!(distance(50, 20, 0, 0, 100, 40, 10) < 0.0);
        assert!(distance(150, 20, 0, 0, 100, 40, 10) > 0.0);
        // The square corner pixel is cut off by the rounding.
        assert!(distance(0, 0, 0, 0, 100, 40, 10) > 0.0);
        assert!(distance(1, 20, 0, 0, 100, 40, 10) < 0.0);
    }

    #[test]
    fn coverage_is_full_inside_empty_outside_partial_on_the_edge() {
        assert_eq!(coverage(-3.0), 1.0);
        assert_eq!(coverage(3.0), 0.0);
        assert!(coverage(0.0) > 0.0 && coverage(0.0) < 1.0);
    }

    #[test]
    fn solid_columns_are_covered_fully() {
        for (right, bottom, radius) in [(100, 40, 10), (60, 35, 17), (30, 30, 0)] {
            for y in -2..bottom + 2 {
                for x in solid_columns(y, 0, 0, right, bottom, radius) {
                    assert_eq!(coverage(distance(x, y, 0, 0, right, bottom, radius)), 1.0, "({x}, {y})");
                }
            }
        }
        assert!(solid_columns(40, 0, 0, 100, 40, 10).is_empty());
        assert_eq!(solid_columns(20, 0, 0, 100, 40, 10), 0..100);
    }

    #[test]
    fn shadow_fades_out_to_zero() {
        assert_eq!(shadow(-20.0, 20.0, 0.4), 0.4);
        assert_eq!(shadow(0.0, 20.0, 0.4), 0.2);
        assert!(shadow(10.0, 20.0, 0.4) < 0.2);
        assert_eq!(shadow(25.0, 20.0, 0.4), 0.0);
    }

    #[test]
    fn motion_arrives_with_a_small_overshoot() {
        let start = Instant::now();
        let mut motion = Motion::still([0.0]);
        motion.go(start, [100.0], ARRIVE);
        assert_eq!(motion.at(start), [0.0]);

        let peak = (0..400).map(|ms| motion.at(start + Duration::from_millis(ms))[0]).fold(0.0, f32::max);
        assert!(peak > 100.5 && peak < 104.0, "{peak}");
        assert!(motion.settled(start + Duration::from_millis(400)));
        assert_eq!(motion.at(start + Duration::from_millis(400)), [100.0]);
    }

    #[test]
    fn leaving_never_overshoots() {
        let start = Instant::now();
        let mut motion = Motion::still([1.0]);
        motion.go(start, [0.0], LEAVE);
        for ms in 0..300 {
            assert!(motion.at(start + Duration::from_millis(ms))[0] >= -0.001);
        }
        assert!(motion.at(start + Duration::from_millis(140))[0] < 0.01);
    }

    #[test]
    fn a_new_target_keeps_position_and_speed() {
        let start = Instant::now();
        let mut motion = Motion::still([0.0, 50.0]);
        motion.go(start, [100.0, 0.0], ARRIVE);
        let halfway = start + Duration::from_millis(50);
        let before = motion.sample(halfway);
        motion.go(halfway, [20.0, 80.0], LEAVE);
        let after = motion.sample(halfway);
        for i in 0..2 {
            assert!((before.0[i] - after.0[i]).abs() < 0.01 && (before.1[i] - after.1[i]).abs() < 0.1);
        }
        assert!(after.1[0] > 0.0, "still moving the old way");
    }

    #[test]
    fn velocity_is_the_slope_of_position() {
        let at = |t| ARRIVE.sample(3.0, -4.0, t);
        for t in [0.02, 0.08, 0.2] {
            let slope = (at(t + 0.001).0 - at(t - 0.001).0) / 0.002;
            assert!((slope - at(t).1).abs() < 0.2, "{slope} {}", at(t).1);
        }
    }
}
