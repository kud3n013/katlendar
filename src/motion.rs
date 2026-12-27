//! How things move. Every duration and easing lives here, so the same kind
//! of motion runs at the same speed wherever it happens: a page turned by a
//! key, a button or a block carried to the edge all slide as one.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, epaint::ClippedShape};

/// Whether things move at all; follows the setting under Appearance.
pub static ANIMATE: AtomicBool = AtomicBool::new(true);

/// How long one kind of motion takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed(pub f32);

impl Speed {
    /// The time in seconds, or nothing while animations are off.
    pub fn secs(self) -> f32 {
        if on() {
            self.0
        } else {
            0.0
        }
    }
}

/// glows under the pointer, switches flipping
pub const HOVER: Speed = Speed(0.1);
/// a block catching up with the pointer that drags it
pub const FOLLOW: Speed = Speed(0.06);
/// opening, folding, fading in and out, blocks settling into place
pub const NORMAL: Speed = Speed(0.175);
/// a window changing its size, another view fading in
pub const LONG: Speed = Speed(0.275);
/// one page of the calendar sliding over to the next
pub const SLIDE: Speed = Speed(0.55);

/// how long a dragged block waits at the edge before the page turns
pub const EDGE_HOLD_S: f64 = 0.3;
/// and the pause between turns while it stays there
pub const EDGE_REPEAT_S: f64 = 0.25;

/// how quickly the hours glide to a new zoom, per second
pub const ZOOM_RATE: f32 = 14.0;

/// Whether anything moves at all.
pub fn on() -> bool {
    ANIMATE.load(Ordering::Relaxed)
}

/// 0..1 towards `on`, easing out over [`NORMAL`]; at rest at once while
/// animations are off.
pub fn eased(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    let out = egui::emath::easing::cubic_out;
    ctx.animate_bool_with_time_and_easing(id, on, NORMAL.secs(), out)
}

/// Rows making room for one that is carried over them: it folds out of the
/// list while a gap opens where it would land, a place `K`. Aimed at another
/// place half way, everything goes on from where it is, so the gaps together
/// are always open as far as it is folded away, and the rows after them stay.
#[derive(Clone, Debug)]
pub struct Room<K> {
    since: f64,
    /// where it all was when it was last aimed: how far what is carried had
    /// folded away, and the gaps
    out: f32,
    gaps: Vec<(K, f32)>,
    to: Option<K>,
}

impl<K> Default for Room<K> {
    fn default() -> Self {
        Room {
            since: f64::NEG_INFINITY,
            out: 0.0,
            gaps: vec![],
            to: None,
        }
    }
}

impl<K: Copy + PartialEq> Room<K> {
    /// From `from` towards 1 where `on`, else 0, as far as it is by `now`.
    fn at(&self, now: f64, from: f32, on: bool) -> f32 {
        let secs = NORMAL.secs();
        let t = if secs <= 0.0 {
            1.0
        } else {
            (((now - self.since) as f32) / secs).clamp(0.0, 1.0)
        };
        let goal = if on { 1.0 } else { 0.0 };
        from + (goal - from) * egui::emath::easing::cubic_out(t)
    }

    /// Where it would land now; None while it is over no place here.
    pub fn aim(&mut self, now: f64, to: Option<K>) {
        if self.to == to {
            return;
        }
        let mut gaps: Vec<(K, f32)> = self
            .gaps
            .iter()
            .map(|(k, _)| (*k, self.open(now, *k)))
            .filter(|g| g.1 > 0.0)
            .collect();
        if let Some(k) = to.filter(|k| gaps.iter().all(|g| g.0 != *k)) {
            gaps.push((k, 0.0));
        }
        self.out = self.out(now);
        (self.gaps, self.to, self.since) = (gaps, to, now);
    }

    /// How far what is carried is folded away (0..1).
    pub fn out(&self, now: f64) -> f32 {
        self.at(now, self.out, self.to.is_some())
    }

    /// How far the gap at `k` is open (0..1).
    pub fn open(&self, now: f64, k: K) -> f32 {
        let from = self.gaps.iter().find(|g| g.0 == k);
        from.map_or(0.0, |g| self.at(now, g.1, self.to == Some(k)))
    }

    pub fn moving(&self, now: f64) -> bool {
        now - self.since < NORMAL.secs() as f64
    }
}

/// How far what is under a row is still folded away (1..0), `age` seconds
/// after the row was let go at its new place.
pub fn unfolding(age: f64) -> f32 {
    let secs = NORMAL.secs();
    if secs <= 0.0 {
        return 0.0;
    }
    1.0 - egui::emath::easing::cubic_out((age as f32 / secs).clamp(0.0, 1.0))
}

/// How long a row let go at its new place glows, in seconds.
const SETTLE_S: f64 = 0.7;

/// How strong that glow is (1..0), `age` seconds after it was let go. None
/// once it is over, or while animations are off.
pub fn settling(age: f64) -> Option<f32> {
    let k = 1.0 - (age / SETTLE_S) as f32;
    (on() && k > 0.0).then_some(k * k)
}

/// Gentle at both ends (cubic in-out), for `t` from 0 to 1.
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// The calendar page moving in time. The page on screen slides from an
/// offset back to rest; the pages it pushes aside are kept as they were
/// last painted, each at its resting place beside the current one. A new
/// step while it moves starts from where things are, so going back half way
/// turns the slide round instead of jumping.
pub struct Slide {
    began: f64,
    /// where the page on screen started, in points from its resting place
    from: f32,
    /// a fade, for a change of view, in place of a slide
    fade: bool,
    /// the pages slid aside, with their resting places beside this one
    pub pages: Vec<(Vec<ClippedShape>, f32)>,
}

impl Default for Slide {
    fn default() -> Self {
        Self {
            began: f64::NEG_INFINITY,
            from: 0.0,
            fade: false,
            pages: vec![],
        }
    }
}

impl Slide {
    fn t(&self, now: f64) -> f32 {
        let secs = if self.fade { LONG } else { SLIDE }.secs();
        if secs <= 0.0 {
            1.0
        } else {
            (((now - self.began) as f32) / secs).clamp(0.0, 1.0)
        }
    }

    pub fn moving(&self, now: f64) -> bool {
        self.t(now) < 1.0
    }

    pub fn sliding(&self, now: f64) -> bool {
        !self.fade && self.moving(now)
    }

    /// How far the page on screen is from its resting place.
    pub fn offset(&self, now: f64) -> f32 {
        if self.fade {
            0.0
        } else {
            self.from * (1.0 - ease_in_out(self.t(now)))
        }
    }

    pub fn opacity(&self, now: f64) -> f32 {
        if self.fade {
            0.25 + 0.75 * ease_in_out(self.t(now))
        } else {
            1.0
        }
    }

    /// The page moved `by` points (forward is positive: the new page comes
    /// in from the right). `last` is the page that was on screen, painted
    /// at rest; `width` is how wide the pages are.
    pub fn step(&mut self, now: f64, by: f32, last: Vec<ClippedShape>, width: f32) {
        let here = if self.sliding(now) {
            self.offset(now)
        } else {
            0.0
        };
        if !self.sliding(now) {
            self.pages.clear();
        }
        for p in &mut self.pages {
            p.1 -= by;
        }
        self.pages.push((last, -by));
        // pressed many times over, it catches up rather than run far behind
        let from = (here + by).clamp(-3.0 * width, 3.0 * width);
        // keep only the pages that will be in view on the way
        self.pages
            .retain(|p| from.max(0.0) + p.1 > -width && from.min(0.0) + p.1 < width);
        *self = Self {
            began: now,
            from,
            fade: false,
            pages: std::mem::take(&mut self.pages),
        };
    }

    /// Another view: no slide, it fades in.
    pub fn fade(&mut self, now: f64) {
        *self = Self {
            began: now,
            from: 0.0,
            fade: true,
            pages: vec![],
        };
    }

    /// Once at rest, the pages slid aside are not needed.
    pub fn settle(&mut self, now: f64) {
        if !self.moving(now) {
            self.pages.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_back_half_way_turns_round_where_it_is() {
        let w = 100.0;
        let mut s = Slide::default();
        s.step(0.0, w, vec![], w);
        assert_eq!(s.offset(0.0), w);
        let half = SLIDE.0 as f64 / 2.0;
        let here = s.offset(half);
        assert!(here > 0.0 && here < w);
        // back: the page that was arriving is pushed aside from where it is
        s.step(half, -w, vec![], w);
        let arriving = s.pages.last().unwrap().1;
        assert!((s.offset(half) + arriving - here).abs() < 1e-3);
        assert!(s.offset(half) < 0.0);
        assert!(!s.moving(half + SLIDE.0 as f64 + 0.01));
    }

    #[test]
    fn room_is_as_tall_as_what_folded_away_however_it_is_aimed() {
        let mut r = Room::default();
        let mut last = 0.0;
        // aimed elsewhere every 50 ms, back and forth, then out of the list
        let aims = [Some(1), Some(2), Some(1), Some(3), None, Some(2), None];
        for n in 0..600 {
            let now = n as f64 / 1000.0;
            if n % 50 == 0 {
                r.aim(now, aims.get(n / 50).copied().flatten());
            }
            let gaps: f32 = (1..=3).map(|k| r.open(now, k)).sum();
            assert!((gaps - r.out(now)).abs() < 1e-4, "{n}: {gaps}");
            assert!((r.out(now) - last).abs() < 0.03, "{n}: it jumps");
            last = r.out(now);
        }
        assert_eq!(last, 0.0);
        assert!(!r.moving(0.6));
    }

    #[test]
    fn eases_from_zero_to_one() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
    }
}
