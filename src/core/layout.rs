use super::geometry::{Point, Rect};

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Layout {
    pub target: Rect,
    pub card: Rect,
    pub start: Point,
    pub tip: Point,
    pub bend: Point,
}

impl Layout {
    pub fn pending(target: Rect) -> Self {
        let anchor = target.center();
        Self {
            target,
            card: Rect::default(),
            start: anchor,
            tip: anchor,
            bend: anchor,
        }
    }
    pub fn bounds(&self) -> Rect {
        self.target
            .union(self.card)
            .union(Rect::new(self.bend.x, self.bend.y, 1., 1.))
            .expand(18., 18.)
    }

    pub fn path_point(&self, t: f64) -> Point {
        let u = 1. - t;
        let middle = 3. * t * u;
        Point::new(
            self.start.x * u.powi(3) + middle * self.bend.x + self.tip.x * t.powi(3),
            self.start.y * u.powi(3) + middle * self.bend.y + self.tip.y * t.powi(3),
        )
    }
}

pub struct Canvas<'a> {
    pub screen: Rect,
    pub avoid: &'a [Rect],
    pub words: &'a [Rect],
    pub window: Option<Rect>,
}

impl Canvas<'_> {
    /// Try both ends of wide labels. Scoring the card alone can leave a long
    /// diagonal arrow across several rows of text.
    pub fn place(&self, rect: Rect, width: f64, height: f64) -> Layout {
        let screen = self.screen.expand(-10., -10.);
        let target = rect.expand(7., 6.).inside(self.screen.expand(-3., -3.));
        let tc = target.center();
        let (w, h) = (width.min(screen.w).max(1.), height.min(screen.h).max(1.));
        let (x, y) = (tc.x - w / 2., tc.y - h / 2.);
        let mut choices = Vec::new();
        let mut unique = std::collections::HashSet::new();
        let mut add = |a: f64, b: f64| {
            let c = Rect::new(a.round(), b.round(), w, h).inside(screen);
            if unique.insert((c.x.to_bits(), c.y.to_bits())) {
                choices.push((c, self.score(c, target)));
            }
        };
        for (a, gap) in std::iter::once((target, 46.)).chain(self.window.map(|r| (r, 24.))) {
            for dy in [
                -22.,
                20.,
                -h - 44.,
                h + 44.,
                -h * 2. - 52.,
                h * 2. + 52.,
                0.,
            ] {
                add(a.right() + gap, y + dy);
                add(a.x - w - gap, y + dy);
            }
            for dx in [-20., 20., -w / 2., w / 2., -w - 36., w + 36., 0.] {
                add(x + dx, a.bottom() + gap);
                add(x + dx, a.y - h - gap);
            }
        }
        if target.w > 2. * target.h {
            for a in [
                target.x,
                x,
                target.right() - w,
                screen.x,
                screen.right() - w,
            ] {
                add(a, target.y - h - 46.);
                add(a, target.bottom() + 46.);
            }
        }
        for a in self
            .avoid
            .iter()
            .take(24)
            .filter(|v| v.expand(w, h).intersect(target).is_some())
        {
            for dy in [0., -h - 22., h + 22.] {
                add(a.right() + 20., y + dy);
                add(a.x - w - 20., y + dy);
            }
        }
        let mut yy = screen.y;
        while yy <= screen.bottom() {
            add(screen.x + 5., yy);
            add(screen.right() - w - 5., yy);
            yy += (h * 0.72).max(32.)
        }
        let mut xx = screen.x;
        while xx <= screen.right() {
            add(xx, screen.y + 8.);
            add(xx, screen.bottom() - h - 8.);
            xx += (w * 0.58).max(70.)
        }
        choices.sort_by(|a, b| a.1.total_cmp(&b.1));
        let blockers: Vec<_> = self
            .avoid
            .iter()
            .chain(self.words)
            .filter(|a| !a.contains(tc))
            .map(|a| a.expand(4., 4.))
            .collect();
        let mut best = f64::INFINITY;
        let mut result = Layout {
            target,
            card: Rect::new(x, y, w, h).inside(screen),
            start: tc,
            tip: tc,
            bend: tc,
        };
        for (card, cost) in choices.into_iter().take(55) {
            if cost >= best {
                break;
            }
            let mut tips = vec![target.edge(card.edge(tc))];
            // A short path can end in the gap between two controls. Also
            // try the exposed edges, away from the neighbouring label.
            let crowded = |q| {
                self.words
                    .iter()
                    .any(|a| !a.contains(tc) && a.expand(9., 9.).contains(q))
            };
            if crowded(tips[0]) {
                tips.extend([
                    Point::new(tc.x, target.y),
                    Point::new(tc.x, target.bottom()),
                    Point::new(target.x, tc.y),
                    Point::new(target.right(), tc.y),
                ]);
            }
            if target.w > 2. * target.h && (card.bottom() < target.y || card.y > target.bottom()) {
                let inset = 18_f64.min(target.w / 2.);
                let low = target.x + inset;
                let high = target.right() - inset;
                for x in [card.center().x.min(high).max(low), low, high] {
                    tips.push(Point::new(
                        x,
                        if card.bottom() < target.y {
                            target.y
                        } else {
                            target.bottom()
                        },
                    ));
                }
            }
            for tip in tips {
                let start = card.edge(tip);
                let (dx, dy) = (tip.x - start.x, tip.y - start.y);
                for k in [0.15, -0.15, 0., 0.3, -0.3, 0.48, -0.48] {
                    let bend = Point::new(
                        (start.x + dx * 0.5 - dy * k)
                            .max(screen.x)
                            .min(screen.right()),
                        (start.y + dy * 0.5 + dx * k)
                            .max(screen.y)
                            .min(screen.bottom()),
                    );
                    let mut value =
                        cost + 0.68 * dx.hypot(dy) + if k == 0. { 8. } else { k.abs() * 20. };
                    if crowded(tip) {
                        value += 4500.;
                    }
                    let layout = Layout {
                        target,
                        card,
                        start,
                        tip,
                        bend,
                    };
                    for j in 1..25 {
                        if value >= best {
                            break;
                        }
                        let v = layout.path_point(f64::from(j) / 25.);
                        if target.contains(v)
                            || card.expand(-2., -2.).contains(v)
                            || blockers.iter().any(|b| b.contains(v))
                        {
                            value += 420.;
                        }
                    }
                    if value < best {
                        result = layout;
                        best = value;
                    }
                }
            }
        }
        result
    }
    fn score(&self, c: Rect, t: Rect) -> f64 {
        let padded = c.expand(12., 12.);
        let mut score = c.distance(t) + 0.06 * t.center().distance(c.center());
        if c.expand(21., 21.).intersect(t).is_some() {
            score += 10_000_000.
        }
        for r in self.avoid.iter().chain([&t]) {
            if let Some(overlap) = r.intersect(padded) {
                score += 100_000. + overlap.w * overlap.h
            }
        }
        for word in self.words {
            if word.intersect(padded).is_some() {
                score += 2400.
            }
        }
        if self.window.and_then(|a| a.intersect(padded)).is_some() {
            score += 1100.
        }
        if c.x > t.right() || c.right() < t.x {
            score -= (0.3 * c.w).min(68.);
        }
        let d = (c.center().y - t.center().y).abs();
        if (12.0..36.0).contains(&d) {
            score -= 20.
        }
        score
    }
}
