use serde::{Deserialize, Serialize};

/// Points are in the global top-left coordinate system, never backing pixels.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub fn distance(self, to: Self) -> f64 {
        (self.x - to.x).hypot(self.y - to.y)
    }
    pub fn shift(self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy)
    }
    pub fn towards(self, end: Self, t: f64) -> Self {
        self.shift((end.x - self.x) * t, (end.y - self.y) * t)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn center(self) -> Point {
        Point::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
    pub fn right(self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(self) -> f64 {
        self.y + self.h
    }
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }
    pub fn includes(self, other: Self) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }
    pub fn shift(self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn expand(self, x: f64, y: f64) -> Self {
        Self::new(self.x - x, self.y - y, self.w + 2. * x, self.h + 2. * y)
    }
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }
    pub fn intersect(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let w = self.right().min(other.right()) - x;
        let h = self.bottom().min(other.bottom()) - y;
        (w > 0. && h > 0.).then_some(Self::new(x, y, w, h))
    }
    pub fn inside(self, bounds: Self) -> Self {
        let w = self.w.min(bounds.w).max(0.);
        let h = self.h.min(bounds.h).max(0.);
        Self::new(
            self.x.min(bounds.right() - w).max(bounds.x),
            self.y.min(bounds.bottom() - h).max(bounds.y),
            w,
            h,
        )
    }
    pub fn flip(self, primary_height: f64) -> Self {
        Self::new(self.x, primary_height - self.bottom(), self.w, self.h)
    }
    pub fn locate(self, x: u16, y: u16) -> Option<Point> {
        if x > 1000 || y > 1000 || self.w <= 0. || self.h <= 0. {
            return None;
        }
        Some(Point::new(
            self.x + (self.w * f64::from(x) / 1000.).min((self.w - 0.5).max(0.)),
            self.y + (self.h * f64::from(y) / 1000.).min((self.h - 0.5).max(0.)),
        ))
    }
    pub fn relative(self, p: Point) -> (i32, i32) {
        (
            ((p.x - self.x) * 1000. / self.w).round() as i32,
            ((p.y - self.y) * 1000. / self.h).round() as i32,
        )
    }
    pub fn edge(self, towards: Point) -> Point {
        let c = self.center();
        let dx = towards.x - c.x;
        let dy = towards.y - c.y;
        let d = (dx.abs() / (self.w * 0.5).max(1.))
            .max(dy.abs() / (self.h * 0.5).max(1.))
            .max(1.);
        c.shift(dx / d, dy / d)
    }
    pub fn distance(self, other: Self) -> f64 {
        let dx = (self.x - other.right()).max(other.x - self.right()).max(0.);
        let dy = (self.y - other.bottom())
            .max(other.y - self.bottom())
            .max(0.);
        dx.hypot(dy)
    }
}
