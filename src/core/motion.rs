//! Shared, interruptible spring for the native top panel and portable UI.
//! The analytic solution preserves velocity on reversal and is independent of
//! display refresh rate. No timers can finish an obsolete transition.
use serde::Serialize;
use std::time::Duration;

#[derive(Default, Clone, Copy)]
pub struct PanelState {
    pub active: bool,
    pub wide: bool,
    pub reduced: bool,
}

#[derive(Default, Clone, Debug)]
struct Spring {
    position: f64,
    velocity: f64,
    goal: f64,
}
impl Spring {
    fn advance(&mut self, dt: f64, goal: f64, panel: PanelState) {
        self.goal = goal;
        if panel.reduced {
            self.position = goal;
            self.velocity = 0.;
            return;
        }
        let delta = self.position - goal;
        let drag = if goal > self.position { 12.6 } else { 14.0 };
        let rate = if goal > self.position { 10.2 } else { 11.2 };
        let (sin, cos) = (rate * dt).sin_cos();
        let decay = (-drag * dt).exp();
        let amplitude = (self.velocity + drag * delta) / rate;
        let value = delta * cos + amplitude * sin;
        self.position = goal + decay * value;
        self.velocity = decay * ((amplitude * cos - delta * sin) * rate - drag * value);
        if (self.position - goal).abs() < 0.00035 && self.velocity.abs() < 0.018 {
            self.position = goal;
            self.velocity = 0.;
        }
    }
    fn moving(&self) -> bool {
        (self.position - self.goal).abs() > 0.00001 || self.velocity.abs() > 0.001
    }
}
fn smooth(x: f64) -> f64 {
    let v = x.clamp(0., 1.);
    v * v * (3. - 2. * v)
}
#[derive(Default)]
pub struct Morph {
    fold: Spring,
    wide: Spring,
    last: Option<Duration>,
    pub minimized: bool,
    pub editing: bool,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    pub width: f64,
    pub height: f64,
    pub text: f64,
    pub sky: f64,
    pub sun: f64,
    pub size: f64,
    pub offset: f64,
    pub reflection: f64,
    pub phase: f64,
    pub minimized: bool,
    pub moving: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            width: 282.,
            height: 42.,
            text: 1.,
            sky: 0.,
            sun: 1.,
            size: 23.,
            offset: -118.,
            reflection: 1.,
            phase: 0.,
            minimized: false,
            moving: false,
        }
    }
}
impl Morph {
    pub fn step(&mut self, now: Duration, panel: PanelState) -> Appearance {
        let delta = now
            .saturating_sub(self.last.replace(now).unwrap_or(now))
            .as_secs_f64();
        let small = self.minimized || (panel.active && !self.editing);
        self.fold.advance(delta, if small { 1. } else { 0. }, panel);
        self.wide
            .advance(delta, if panel.wide { 1. } else { 0. }, panel);
        let t = self.fold.position;
        let phase = t.clamp(0., 1.);
        let w = 282. + 110. * self.wide.position;
        let width = (w + (39. - w) * t).max(38.);
        let sky = smooth((phase - 0.37) / 0.63);
        let sun = 1. - smooth((phase - 0.08) / 0.38) + smooth((phase - 0.55) / 0.45);
        let offset = -(width * 0.5 - 23.).max(0.) * (1. - smooth((phase - 0.26) / 0.54));
        let stretch = (phase * std::f64::consts::PI).sin();
        Appearance {
            width,
            height: 42. - 3. * phase - 3. * stretch,
            text: 1. - smooth(phase / 0.32),
            sky,
            sun,
            offset,
            reflection: 1. + 1.32 * stretch * stretch,
            size: 23. + 16. * phase + (t - 1.).clamp(0., 0.04) * 112.,
            phase,
            minimized: self.minimized,
            moving: self.fold.moving() || self.wide.moving(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversal_has_no_jump_and_converges() {
        for rate in [30., 60., 120., 144.] {
            let mut m = Morph::default();
            let at = |frame: i32| Duration::from_secs_f64(frame as f64 / rate);
            m.step(at(0), PanelState::default());
            m.minimized = true;
            let mut p = Appearance::default();
            for i in 1..=(rate as i32 / 10) {
                p = m.step(at(i), PanelState::default());
            }
            assert!(p.width < 275. && p.width > 47.);
            m.minimized = false;
            let reversed = m.step(at(rate as i32 / 10), PanelState::default());
            assert!((p.width - reversed.width).abs() < 0.00001);
            for i in (rate as i32 / 10 + 1)..rate as i32 {
                p = m.step(at(i), PanelState::default());
            }
            assert_eq!(p.width, 282.);
            assert!(!p.moving);
            m.minimized = true;
            let v = m.step(
                at(180),
                PanelState {
                    reduced: true,
                    ..Default::default()
                },
            );
            assert_eq!((v.width, v.sky, v.text), (39., 1., 0.));
        }
    }
}
