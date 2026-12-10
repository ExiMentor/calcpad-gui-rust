//! Ctrl+mouse-wheel zoom of the editor and the report.
//!
//! One normal wheel notch changes the zoom by exactly one [`STEP`] (5 %),
//! independent of frame rate. The wheel is read from the raw input events
//! (egui spreads its own `zoom_delta` over several frames, which used to make
//! a single notch fire several 10 % steps). High-resolution wheels and
//! touchpads deliver fractions of a notch; those are collected until they add
//! up to a whole notch, so they can't cause large jumps either.

use egui::{Event, MouseWheelUnit};

/// Zoom change per wheel notch (5 %).
pub const STEP_PERCENT: i32 = 5;
/// Zoom limits (70 % … 220 %), unchanged from earlier versions.
pub const MIN_PERCENT: i32 = 70;
pub const MAX_PERCENT: i32 = 220;
/// Touchpad / pixel scrolling: this many points count as one wheel notch
/// (egui's own line height for wheel scrolling).
pub const POINTS_PER_NOTCH: f32 = 40.0;
/// A pinch gesture of this factor counts as one notch.
const PINCH_PER_NOTCH: f32 = 1.05;
/// Unused fractions are forgotten after this pause (seconds).
const IDLE_RESET: f64 = 0.6;

/// Wheel notches (+ zoom in, - zoom out) in a frame's input events. Only
/// wheel events with Ctrl (Cmd on macOS) held count; plain wheel scrolling is
/// left alone.
pub fn notches(events: &[Event]) -> f32 {
    let mut n = 0.0;
    for e in events {
        match e {
            Event::MouseWheel { unit, delta, modifiers } if modifiers.command || modifiers.ctrl => {
                let d = delta.x + delta.y;
                n += match unit {
                    MouseWheelUnit::Line => d,
                    MouseWheelUnit::Point => d / POINTS_PER_NOTCH,
                    // A page per event is far too much for zooming: one notch.
                    MouseWheelUnit::Page => d.signum(),
                };
            }
            Event::Zoom(f) if f.is_finite() && *f > 0.0 => n += f.ln() / PINCH_PER_NOTCH.ln(),
            _ => {}
        }
    }
    if n.is_finite() {
        n
    } else {
        0.0
    }
}

/// Collects fractional notches and hands out whole zoom steps.
#[derive(Clone, Copy, Debug, Default)]
pub struct WheelZoom {
    pending: f32,
    last_time: f64,
}

impl WheelZoom {
    /// Add `notches` seen at `time` (seconds); returns whole steps to apply.
    pub fn feed(&mut self, notches: f32, time: f64) -> i32 {
        if notches == 0.0 {
            return 0;
        }
        if time - self.last_time > IDLE_RESET {
            self.pending = 0.0;
        }
        self.last_time = time;
        self.pending += notches;
        // A tiny tolerance so 0.333 + 0.333 + 0.334 counts as one notch.
        let steps = (self.pending + self.pending.signum() * 1e-3).trunc();
        self.pending -= steps;
        steps as i32
    }
}

/// New zoom factor after `steps` wheel steps. The result lies on the 5 % grid
/// (100 → 105 → 110 …) and within the limits.
pub fn apply(zoom: f32, steps: i32) -> f32 {
    let pct = (zoom * 100.0).round() as i32;
    let snapped = ((pct as f32 / STEP_PERCENT as f32).round() as i32) * STEP_PERCENT;
    let new = (snapped + steps * STEP_PERCENT).clamp(MIN_PERCENT, MAX_PERCENT);
    new as f32 / 100.0
}

/// Ctrl+wheel steps for the area `id` this frame (0 when none). Call it only
/// when the pointer is over that area.
pub fn wheel_steps(ui: &egui::Ui, id: egui::Id) -> i32 {
    let (n, time) = ui.input(|i| (notches(&i.events), i.time));
    if n == 0.0 {
        return 0;
    }
    ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<WheelZoom>(id).feed(n, time))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Modifiers, Vec2};

    fn wheel(unit: MouseWheelUnit, y: f32, ctrl: bool) -> Event {
        let modifiers = if ctrl { Modifiers::COMMAND } else { Modifiers::NONE };
        Event::MouseWheel { unit, delta: Vec2::new(0.0, y), modifiers }
    }

    #[test]
    fn one_notch_is_five_percent() {
        let mut z = 1.0;
        let mut w = WheelZoom::default();
        let mut seen = Vec::new();
        for k in 0..3 {
            let s = w.feed(notches(&[wheel(MouseWheelUnit::Line, 1.0, true)]), k as f64 * 0.1);
            z = apply(z, s);
            seen.push((z * 100.0).round() as i32);
        }
        assert_eq!(seen, vec![105, 110, 115]);
        let mut z = 1.0;
        let mut seen = Vec::new();
        for k in 0..3 {
            let s = w.feed(notches(&[wheel(MouseWheelUnit::Line, -1.0, true)]), 1.0 + k as f64 * 0.1);
            z = apply(z, s);
            seen.push((z * 100.0).round() as i32);
        }
        assert_eq!(seen, vec![95, 90, 85]);
    }

    #[test]
    fn plain_wheel_does_not_zoom() {
        assert_eq!(notches(&[wheel(MouseWheelUnit::Line, 3.0, false)]), 0.0);
        assert_eq!(notches(&[wheel(MouseWheelUnit::Point, 120.0, false)]), 0.0);
    }

    #[test]
    fn high_resolution_wheel_needs_a_whole_notch() {
        // A wheel that reports 1/8 notch per event.
        let mut w = WheelZoom::default();
        let mut z = 1.0;
        for k in 0..7 {
            z = apply(z, w.feed(notches(&[wheel(MouseWheelUnit::Line, 0.125, true)]), k as f64 * 0.01));
            assert_eq!(z, 1.0, "no step before a full notch");
        }
        z = apply(z, w.feed(notches(&[wheel(MouseWheelUnit::Line, 0.125, true)]), 0.08));
        assert_eq!((z * 100.0).round(), 105.0);
    }

    #[test]
    fn touchpad_pixels_are_scaled() {
        let mut w = WheelZoom::default();
        // 10 points: a quarter notch, no step.
        assert_eq!(w.feed(notches(&[wheel(MouseWheelUnit::Point, 10.0, true)]), 0.0), 0);
        // A big flick of 200 points is five notches, not a jump to the limit.
        let mut w = WheelZoom::default();
        assert_eq!(w.feed(notches(&[wheel(MouseWheelUnit::Point, 200.0, true)]), 0.0), 5);
        // Pinch: factor 1.05 is one notch.
        assert_eq!((notches(&[Event::Zoom(1.05)]) * 1000.0).round(), 1000.0);
    }

    #[test]
    fn leftover_fractions_expire() {
        let mut w = WheelZoom::default();
        assert_eq!(w.feed(0.6, 0.0), 0);
        assert_eq!(w.feed(0.6, 5.0), 0, "old fraction forgotten after a pause");
        assert_eq!(w.feed(0.4, 5.1), 1);
    }

    #[test]
    fn limits_and_grid() {
        assert_eq!(apply(2.2, 1), 2.2);
        assert_eq!(apply(0.7, -1), 0.7);
        assert_eq!(apply(1.0, 100), 2.2);
        assert_eq!(apply(1.0, -100), 0.7);
        // Values from older settings are put on the 5 % grid.
        assert_eq!(apply(1.23, 1), 1.3);
        assert_eq!(apply(1.1, -1), 1.05);
    }
}
