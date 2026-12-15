use super::{
    actions::token,
    geometry::{Point, Rect},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub label: String,
    pub rect: Rect,
}

impl Hit {
    pub fn new(label: impl Into<String>, rect: Rect) -> Self {
        Self {
            label: label.into(),
            rect,
        }
    }
    pub fn at(label: &str, point: Point) -> Self {
        Self::new(label, Rect::new(point.x - 1., point.y - 1., 2., 2.))
    }
}

fn unique<'a>(hits: impl Iterator<Item = &'a Hit>, hint: Option<Point>) -> Option<&'a Hit> {
    let mut count = 0;
    let mut candidate = None;
    let mut near = None;
    let mut close = 0;
    for h in hits {
        count += 1;
        candidate = Some(h);
        if hint.is_some_and(|p| h.rect.expand(14., 9.).contains(p)) {
            near = Some(h);
            close += 1;
        }
    }
    if count == 1 {
        candidate
    } else if close == 1 {
        near
    } else {
        None
    }
}
fn canonical(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Resolve only the model's own label. Leave ambiguous targets to its coordinates.
pub fn visible_text<'a>(query: &str, hits: &'a [Hit], hint: Option<Point>) -> Option<&'a Hit> {
    let key = token(query);
    if key.is_empty() {
        return None;
    }
    let normalized = hits
        .iter()
        .map(|h| (h, token(&h.label)))
        .collect::<Vec<_>>();
    let mut exact = normalized
        .iter()
        .filter(|(_, s)| s == &key)
        .map(|(h, _)| *h)
        .peekable();
    if exact.peek().is_some() {
        return unique(exact, hint);
    }
    let title = canonical(&key);
    let len = title.chars().count();
    if len < 5 {
        return None;
    }
    let candidates = normalized
        .iter()
        .filter_map(|(h, k)| {
            let line = canonical(k);
            let n = line.chars().count();
            let score = if line == title {
                usize::MAX
            } else if (len >= 8 && line.starts_with(&title))
                || (n >= 15 && title.starts_with(&line))
            {
                len.min(n)
            } else {
                return None;
            };
            Some((*h, score))
        })
        .collect::<Vec<_>>();
    let best = candidates.iter().map(|v| v.1).max()?;
    unique(
        candidates.into_iter().filter(|v| v.1 == best).map(|v| v.0),
        hint,
    )
}

pub fn resolve(query: &str, hits: &[Hit], hint: Option<Point>) -> Option<Hit> {
    visible_text(query, hits, hint)
        .cloned()
        .or_else(|| hint.map(|p| Hit::at(query, p)))
        .or_else(|| {
            let key = token(query);
            if key.is_empty() {
                None
            } else {
                unique(hits.iter().filter(|h| token(&h.label).contains(&key)), None).cloned()
            }
        })
}

pub fn landmarks(area: Rect, hits: &[Hit]) -> String {
    let mut v = hits
        .iter()
        .filter(|h| !h.label.trim().is_empty() && area.contains(h.rect.center()))
        .collect::<Vec<_>>();
    v.sort_by_key(|h| {
        (
            ((h.rect.center().y - area.y) / 16.) as i32,
            h.rect.center().x as i32,
        )
    });
    let mut cells = HashSet::new();
    v.into_iter()
        .filter_map(|h| {
            let (x, y) = area.relative(h.rect.center());
            if !cells.insert((y / 40, x / 44)) {
                return None;
            }
            let label = h.label.chars().take(88).collect::<String>();
            Some(format!("{x},{y} {label:?}"))
        })
        .take(55)
        .collect::<Vec<_>>()
        .join(" | ")
}

pub fn delta(before: &[u8], after: &[u8]) -> f64 {
    if before.is_empty() || before.len() != after.len() {
        return 1.;
    }
    before
        .iter()
        .zip(after)
        .filter(|(a, b)| a.abs_diff(**b) > 12)
        .count() as f64
        / before.len() as f64
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub area: Rect,
    pub sequence: u64,
    pub signature: Arc<[u8]>,
    pub jpeg: Arc<[u8]>,
    pub hits: Arc<[Hit]>,
}
impl Observation {
    /// A window's pixels and landmarks stay valid when only its origin
    /// changes. A resize may reflow the content and needs a fresh frame.
    pub fn translated(&self, area: Rect) -> Option<Self> {
        if area.w != self.area.w || area.h != self.area.h {
            return None;
        }
        let mut view = self.clone();
        if area != self.area {
            for h in Arc::make_mut(&mut view.hits) {
                h.rect = h.rect.shift(area.x - self.area.x, area.y - self.area.y);
            }
            view.area = area;
        }
        Some(view)
    }
    pub fn map(&self) -> String {
        landmarks(self.area, &self.hits)
    }
    pub fn differs(&self, prior: &Self) -> bool {
        self.area != prior.area || delta(&prior.signature, &self.signature) > 0.006
    }
}
