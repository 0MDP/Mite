//! How things move on the screen: nothing starts or stops abruptly. A value that
//! is drawn is asked for by its name; whenever it is to be another one, it gets
//! there over the next frames.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;

/// How fast something gets where it belongs, and how far it swings beyond that.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    speed: f32,
    /// 1 stops without swinging.
    damping: f32,
}

/// For what follows the pointer or a click at once.
pub const QUICK: Pace = Pace { speed: 34.0, damping: 1.0 };
/// For what changes its place or its size.
pub const SMOOTH: Pace = Pace { speed: 22.0, damping: 1.0 };
/// For what may swing a little.
pub const LIVELY: Pace = Pace { speed: 25.0, damping: 0.52 };

/// A value on its way, as if a spring pulled it: it speeds up and slows down, and
/// goes on smoothly if it is sent elsewhere halfway.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub at: f32,
    speed: f32,
    pub to: f32,
}

impl Spring {
    pub fn new(at: f32) -> Self {
        Self { at, speed: 0.0, to: at }
    }

    /// Returns whether it is still on its way.
    pub fn step(&mut self, dt: f32, pace: Pace) -> bool {
        // Short steps, so that it does not matter how long a frame takes.
        let steps = (dt * 240.0).ceil().clamp(1.0, 60.0);
        let dt = dt / steps;
        for _ in 0..steps as usize {
            let pull = pace.speed * pace.speed * (self.to - self.at);
            self.speed += (pull - 2.0 * pace.damping * pace.speed * self.speed) * dt;
            self.at += self.speed * dt;
        }
        // Positions are asked for in units of the layout, everything else from 0 to 1.
        let near = 0.002 * self.to.abs().max(1.0);
        let moving = (self.to - self.at).abs() > near || self.speed.abs() > 12.0 * near;
        if !moving {
            (self.at, self.speed) = (self.to, 0.0);
        }
        moving
    }
}

struct Moving {
    spring: Spring,
    pace: Pace,
    /// It was asked for since the last frame.
    seen: bool,
}

/// Values by what they are for.
pub struct Motions<K> {
    all: RefCell<HashMap<K, Moving>>,
    /// Nobody wants to see anything move.
    still: Cell<bool>,
    /// In the next frame, everything is where it belongs.
    jump: Cell<bool>,
}

impl<K> Default for Motions<K> {
    fn default() -> Self {
        Self { all: RefCell::default(), still: Cell::new(false), jump: Cell::new(false) }
    }
}

impl<K: Eq + Hash> Motions<K> {
    pub fn keep_still(&self, still: bool) {
        self.still.set(still);
    }

    pub fn is_still(&self) -> bool {
        self.still.get()
    }

    /// The window has another size: its parts are not on their way there, but have to be
    /// there at once.
    pub fn jump(&self) {
        self.jump.set(true);
    }

    /// Where it is on its way to `to`. The first time, it is there already.
    pub fn follow(&self, key: K, to: f32, pace: Pace) -> f32 {
        self.from(key, to, to, pace)
    }

    /// The same for something that has just appeared: it begins at `start`.
    pub fn from(&self, key: K, start: f32, to: f32, pace: Pace) -> f32 {
        if self.still.get() {
            return to;
        }
        let mut all = self.all.borrow_mut();
        let new = || Moving { spring: Spring::new(start), pace, seen: true };
        let m = all.entry(key).or_insert_with(new);
        (m.spring.to, m.pace, m.seen) = (to, pace, true);
        if self.jump.get() && m.spring.at != start {
            m.spring = Spring::new(to);
        }
        m.spring.at
    }

    /// Without any way in between.
    pub fn set(&self, key: K, to: f32) -> f32 {
        let moving = Moving { spring: Spring::new(to), pace: QUICK, seen: true };
        self.all.borrow_mut().insert(key, moving);
        to
    }

    pub fn step(&self, dt: f32) -> bool {
        let mut any = false;
        for m in self.all.borrow_mut().values_mut() {
            any |= m.spring.step(dt, m.pace);
        }
        any
    }

    /// A frame has been drawn: forgets what is not in it any more. Returns whether
    /// something has yet to get where it belongs.
    pub fn end_frame(&self) -> bool {
        self.jump.set(false);
        let mut all = self.all.borrow_mut();
        all.retain(|_, m| std::mem::take(&mut m.seen));
        all.values().any(|m| m.spring.at != m.spring.to)
    }

    #[cfg(test)]
    pub fn finish(&self) {
        for m in self.all.borrow_mut().values_mut() {
            m.spring = Spring::new(m.spring.to);
        }
    }
}

/// Starts fast and comes to rest slowly, for what appears.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Starts slowly and goes away fast.
pub fn ease_in(t: f32) -> f32 {
    t.clamp(0.0, 1.0).powi(3)
}

/// Starts and stops equally gently, for what goes a long way.
pub fn ease_both(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t.powi(3) } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 }
}

/// Leaps to where it belongs, goes a little too far and settles, for a picture that flies.
pub fn bounce(t: f32) -> f32 {
    // A spring that is let go; at 1, what is left of its swing cannot be seen.
    const DAMPING: f32 = 0.78;
    const SPEED: f32 = 9.5;
    let t = t.clamp(0.0, 1.0);
    let wave = SPEED * (1.0 - DAMPING * DAMPING).sqrt();
    let (s, c) = (wave * t).sin_cos();
    let swing = (-DAMPING * SPEED * t).exp() * (c + DAMPING * SPEED / wave * s);
    // The rest is taken away evenly, so that nothing jumps in the end.
    1.0 - swing * (1.0 - t * t)
}

/// Speeds up quickly and takes its time to come to rest, for what moves across the
/// window.
pub fn ease(t: f32) -> f32 {
    // A Bezier curve through (0.3, 0) and (0.15, 1).
    let t = t.clamp(0.0, 1.0);
    let curve = |a: f32, b: f32, u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * a + 3.0 * v * u * u * b + u * u * u
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let u = (low + high) / 2.0;
        if curve(0.3, 0.15, u) < t { low = u } else { high = u }
    }
    curve(0.0, 1.0, (low + high) / 2.0)
}

/// A part of something longer: 0 before `from`, 1 after `to`.
pub fn between(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// How far down a gallery is, `t` (0 to 1) of the way between two places. What is far
/// away is not scrolled through: past the middle, where it is too fast to be read, it
/// goes on close to the end.
pub fn travel(from: f32, to: f32, screen: f32, t: f32) -> f32 {
    let (way, near) = (to - from, 1.3 * screen);
    if way.abs() <= 2.0 * near {
        return from + way * ease(t);
    }
    let near = near * way.signum();
    if t < 0.4 {
        from + near * ease_in(t / 0.4)
    } else {
        to - near * (1.0 - ease_out((t - 0.4) / 0.6))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_arrive() {
        for pace in [QUICK, SMOOTH, LIVELY] {
            for to in [1.0, 900.0, -56.0] {
                let mut s = Spring { to, ..Spring::new(0.0) };
                let mut frames = 0;
                while s.step(1.0 / 60.0, pace) {
                    frames += 1;
                    assert!(frames < 90 && s.at.abs() < 1.4 * to.abs(), "{pace:?} to {to}");
                }
                assert_eq!(s.at, to);
                // Neither at once nor with a jump at the beginning.
                assert!(frames > 6);
            }
        }
    }

    #[test]
    fn curves_begin_and_end_where_they_should() {
        for curve in [ease, ease_in, ease_out] {
            assert!(curve(0.0).abs() < 1e-3 && (curve(1.0) - 1.0).abs() < 1e-3);
            let steps: Vec<f32> = (0..=20).map(|i| curve(i as f32 / 20.0)).collect();
            assert!(steps.is_sorted());
        }
        assert!(ease(0.05) < 0.05, "starts slowly");
        for (from, to) in [(0.0, 300.0), (9000.0, 0.0)] {
            assert!((travel(from, to, 700.0, 0.0) - from).abs() < 1.0);
            assert!((travel(from, to, 700.0, 1.0) - to).abs() < 1.0);
        }
    }

    #[test]
    fn values_are_forgotten_when_they_are_not_drawn() {
        let m = Motions::default();
        assert_eq!(m.follow("a", 1.0, QUICK), 1.0);
        assert!(!m.end_frame());
        assert_eq!(m.follow("a", 2.0, QUICK), 1.0);
        assert!(m.end_frame() && m.step(0.01));
        m.end_frame();
        assert_eq!(m.from("a", 0.0, 5.0, QUICK), 0.0, "begins anew");
        m.keep_still(true);
        assert_eq!(m.from("a", 0.0, 7.0, QUICK), 7.0);
    }
}
