use super::{
    actions::{Guide, Shape, Step, Verb, token},
    geometry::{Point, Rect},
    layout::{Canvas, Layout},
    sight::{self, Hit, Observation},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Card {
    pub id: u64,
    pub shape: Shape,
    pub title: String,
    pub caption: String,
    pub number: Option<usize>,
    pub layout: Layout,
    #[serde(skip)]
    pub hit: Hit,
}
#[derive(Default, Debug)]
pub struct Ink {
    pub cards: Vec<Card>,
    counter: u64,
}
#[derive(Debug, Clone, Copy)]
pub struct Stage {
    pub display: Rect,
    pub panel: Rect,
    pub window: Option<Rect>,
    pub bound: bool,
    pub practice: bool,
}
impl Default for Stage {
    fn default() -> Self {
        Self {
            display: Rect::new(0., 0., 1440., 900.),
            panel: Rect::default(),
            window: None,
            bound: false,
            practice: false,
        }
    }
}
fn width(text: &str, size: f64) -> f64 {
    text.chars()
        .map(|ch| if ch.is_ascii() { size * 0.59 } else { size })
        .sum()
}
pub fn measure(title: &str, caption: &str, number: Option<usize>) -> (f64, f64) {
    let pad = if number.is_some() { 54. } else { 28. };
    let heading = width(title, 14.);
    if caption.is_empty() {
        return ((heading.ceil() + pad).clamp(58., 280.), 36.);
    }
    let font = if title.is_empty() { 15. } else { 13. };
    let w = heading
        .max((width(caption, font) + 4.).min(232.))
        .clamp(122., 248.)
        .ceil();
    let lines = caption
        .lines()
        .map(|s| (width(s, font) / (w - font)).ceil().max(1.))
        .sum::<f64>();
    (
        w + pad,
        ((font + 6.) * lines).min(340.) + if title.is_empty() { 22. } else { 44. },
    )
}
impl Ink {
    pub fn clear(&mut self) {
        self.cards.clear();
    }
    pub fn remove(&mut self, id: u64) {
        self.cards.retain(|card| card.id != id);
    }
    fn find(&self, query: &str, observation: &Observation, hint: Option<Point>) -> Option<Hit> {
        let text = token(query);
        let names = [
            "一", "二", "三", "四", "五", "六", "七", "八", "九", "十", "十一", "十二",
        ];
        let matched = self.cards.iter().find(|c| {
            c.number.is_some_and(|n| {
                let zh = names.get(n.saturating_sub(1)).copied().unwrap_or("");
                [
                    n.to_string(),
                    format!("第{n}个"),
                    format!("第{zh}个"),
                    format!("标注{n}"),
                    format!("#{n}"),
                ]
                .contains(&text)
            })
        });
        if let Some(card) = matched {
            return sight::resolve(
                &card.hit.label,
                &observation.hits,
                Some(card.hit.rect.center()),
            );
        }
        sight::resolve(query, &observation.hits, hint)
    }
    pub fn points(
        &self,
        step: &Step,
        observation: &Observation,
    ) -> Result<(Option<Point>, Option<Point>)> {
        let hint = step.start(observation.area);
        if matches!(step.action, Verb::Type | Verb::Key) {
            return Ok((None, None));
        }
        if step.action == Verb::Scroll {
            return Ok((Some(hint.unwrap_or(observation.area.center())), None));
        }
        let (from, to) = if step.action == Verb::Drag {
            step.text.split_once('到').unwrap_or((&step.text, ""))
        } else {
            (step.text.as_str(), "")
        };
        let source = self
            .find(from, observation, hint)
            .context("目标在当前画面中不可见。")?;
        let target = if step.action == Verb::Drag {
            Some(
                self.find(to, observation, step.end(observation.area))
                    .context("拖动终点不可见。")?
                    .rect
                    .center(),
            )
        } else {
            None
        };
        Ok((Some(source.rect.center()), target))
    }
    pub fn apply(&mut self, guide: &Guide, frame: &Observation, stage: Stage) -> Result<()> {
        guide.validate()?;
        let numbers = guide.items.len() > 1 || (!guide.replace && !self.cards.is_empty());
        let mut marks = Vec::new();
        for mark in &guide.items {
            let hint = mark
                .x
                .zip(mark.y)
                .and_then(|(x, y)| frame.area.locate(x, y));
            let mut hit = if mark.shape == Shape::Note {
                Hit::at("", hint.unwrap_or(frame.area.center()))
            } else {
                self.find(&mark.target, frame, hint)
                    .context("没有找到标注位置。")?
            };
            if hit.rect.w <= 2. && mark.shape != Shape::Note {
                hit.rect = hit.rect.expand(12., 10.);
            }
            marks.push((mark, hit));
        }
        let area = if stage.bound {
            stage
                .display
                .intersect(frame.area)
                .context("选中的窗口已经离开屏幕。")?
        } else {
            stage.display
        };
        ensure!(area.w > 40. && area.h > 40., "当前窗口没有足够的标注空间。");
        if guide.replace {
            self.clear();
        }
        let mut order = self
            .cards
            .iter()
            .filter_map(|c| c.number)
            .max()
            .unwrap_or_default();
        for (mark, hit) in marks {
            let caption = mark.caption.trim().chars().take(180).collect::<String>();
            let title = if mark.shape == Shape::Note
                || (!caption.is_empty()
                    && (mark.target.chars().count() > 22 || token(&caption) == token(&mark.target)))
            {
                String::new()
            } else if mark.target.trim().is_empty() {
                "这里".into()
            } else {
                mark.target.trim().chars().take(40).collect()
            };
            let layout = Layout::pending(hit.rect);
            if self.cards.len() >= 12 {
                self.cards.remove(0);
            }
            self.counter = self.counter.wrapping_add(1);
            order += 1;
            self.cards.push(Card {
                id: self.counter,
                shape: mark.shape,
                title,
                caption,
                number: numbers.then_some(order),
                layout,
                hit,
            });
        }
        self.arrange(&frame.hits, stage, area, frame.area);
        Ok(())
    }
    pub fn reposition(&mut self, old: Rect, new: Rect, hits: &[Hit], stage: Stage) {
        for c in &mut self.cards {
            c.hit.rect = c.hit.rect.shift(new.x - old.x, new.y - old.y);
        }
        self.arrange(hits, stage, stage.display, new);
    }
    fn arrange(&mut self, hits: &[Hit], stage: Stage, area: Rect, shared: Rect) {
        let words = hits.iter().map(|h| h.rect).collect::<Vec<_>>();
        let mut avoid = vec![stage.panel];
        if stage.practice {
            avoid.extend_from_slice(&words);
            let bottom = shared.bottom() + 12.;
            avoid.push(Rect::new(shared.x + 8., bottom, 251., 34.));
            avoid.push(Rect::new(shared.right() - 100., bottom, 96., 34.));
        }
        avoid.extend(self.cards.iter().map(|c| c.hit.rect));
        for c in &mut self.cards {
            let (w, h) = measure(&c.title, &c.caption, c.number);
            let canvas = Canvas {
                screen: area,
                avoid: &avoid,
                words: &words,
                window: if stage.bound { None } else { stage.window },
            };
            let layout = canvas.place(c.hit.rect, w, h);
            avoid.push(layout.card);
            if c.shape != Shape::Note {
                // Leave a little separation between successive leaders.
                for i in 1..=18 {
                    let p = layout.path_point(f64::from(i) / 18.);
                    avoid.push(Rect::new(p.x - 4., p.y - 4., 8., 8.));
                }
            }
            c.layout = layout;
        }
    }
}
