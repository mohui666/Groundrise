//! Map each model operation onto the current surface. Native input dispatches
//! off the UI thread and is cancelled when its ticket is dropped.
use super::{App, Motion, Pointer, Work};
use crate::{
    core::{
        actions::{Operation, Verb},
        geometry::Point,
        sight::Observation,
    },
    platform::{self, Cancel, Input},
};
use anyhow::{Context, Result, bail};
use crossbeam_channel::{TryRecvError, bounded};
use std::{thread, time::Duration};
impl App {
    pub(super) fn place(&mut self, p: Point, press: bool, system: bool) {
        let prior = self
            .pointer
            .as_ref()
            .map_or_else(|| p.shift(-24., 18.), |v| v.point);
        self.motion = Some(Motion {
            from: prior,
            to: p,
            start: self.engine.now,
            span: Duration::from_millis([155, 95, 60][self.settings.speed as usize]),
        });
        self.pointer = Some(Pointer {
            point: prior,
            pressed: press,
            system,
        });
        self.pointer_until = None;
    }
    pub(super) fn execute(
        &mut self,
        ticket: u64,
        op: Operation,
        frame: &Observation,
    ) -> Result<()> {
        if !self.engine.accepting(ticket) {
            return Ok(());
        }
        // Use the live window origin even if the model began its response
        // on another display. A resized window is observed again in-place.
        let moved;
        let frame = if let Some(window) = &self.selected
            && window.bounds != frame.area
        {
            let Some(view) = frame.translated(window.bounds) else {
                return self
                    .engine
                    .applied(ticket, Err(anyhow::anyhow!("窗口大小已改变。")));
            };
            moved = view;
            &moved
        } else {
            frame
        };
        if let Operation::Guide(guide) = op {
            let mut current = frame.clone();
            if self.practice {
                current.area = self.surface.album;
                current.hits = self.album.hits(current.area).into();
            }
            let result = self.ink.apply(&guide, &current, self.stage(current.area));
            self.generation += 1;
            return self.engine.applied(ticket, result);
        }
        let Operation::Input(step) = op else {
            return Ok(());
        };
        let (point, end) = match self.ink.points(&step, frame) {
            Ok(p) => p,
            Err(e) => return self.engine.applied(ticket, Err(e)),
        };
        let start = if self.practice {
            point.map(|p| {
                p.shift(
                    self.surface.album.x - frame.area.x,
                    self.surface.album.y - frame.area.y,
                )
            })
        } else {
            point
        };
        self.clear();
        if let Some(p) = start {
            let system = self.settings.system && !self.practice;
            self.place(p, false, system);
            if !self.practice
                && self.surface.panel.contains(p)
                && (system || self.selected.is_none())
            {
                self.relocate = Some(if p.x < self.surface.display.center().x {
                    2
                } else {
                    0
                });
            }
            if step.action == Verb::Move && !system {
                return self.engine.applied(ticket, Ok(()));
            }
        }
        let cancel = Cancel::default();
        let task = Input {
            step,
            start,
            end,
            window: self.selected.clone(),
            system: self.settings.system && !self.practice,
            speed: self.settings.speed as usize,
            cancel: cancel.clone(),
            owner: self.owner,
        };
        let delay = if start.is_some() && !task.system {
            [150, 90, 48][task.speed]
        } else {
            0
        };
        self.work = Some(Work {
            ticket,
            cancel,
            task: Some(task),
            start_at: self.engine.now + Duration::from_millis(delay),
            reply: None,
        });
        Ok(())
    }
    pub(super) fn dispatch(&mut self) -> Result<()> {
        let Some(work) = self.work.as_mut() else {
            return Ok(());
        };
        if !self.engine.accepting(work.ticket) {
            self.work = None;
            return Ok(());
        }
        let ticket = work.ticket;
        let complete = if let Some(rx) = work.reply.as_ref() {
            match rx.try_recv() {
                Ok(v) => v,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => bail!("输入设备已断开。"),
            }
        } else {
            if self.engine.now < work.start_at {
                return Ok(());
            }
            let task = work.task.take().context("输入设备尚未就绪。")?;
            if let Some(cursor) = &mut self.pointer {
                cursor.pressed = true;
            }
            if self.practice {
                let area = self.surface.album;
                if task.step.action == Verb::Click {
                    self.practice_frame = None;
                    self.album.tap(task.point()?, area)
                } else {
                    Err(anyhow::anyhow!("练习相册只支持移动、点击和标注。"))
                }
            } else {
                let (tx, rx) = bounded(1);
                work.reply = Some(rx);
                thread::Builder::new()
                    .name("gr-input".into())
                    .spawn(move || {
                        if !task.cancel.stopped() {
                            drop(tx.send(platform::perform(&task)));
                        }
                    })?;
                return Ok(());
            }
        };
        self.work = None;
        self.pointer_until = Some(self.engine.now + Duration::from_millis(130));
        self.engine.applied(ticket, complete)
    }
}
