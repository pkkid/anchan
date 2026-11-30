//! The crop tool: drag, move and resize a crop, then Enter applies it.
//!
//! The tool draws nothing in the document, so [`Context::style`] carries its options instead
//! ([`CropOptions`]): the target (`shot`, the screenshot in source pixels, or `image`, the
//! framed export), an aspect preset, where the export lies on the canvas for the image target,
//! and window edges to snap to.
//!
//! - **Drag** on empty canvas (or anywhere while nothing is cropped) draws a new crop; Shift
//!   makes it square when there is no aspect preset. Inside the crop a drag moves it; its
//!   corner brackets and edges resize it, with the opposite corner or edge fixed.
//! - **Constraints.** The crop stays inside the area, keeps the aspect preset (shrinking to the
//!   largest fit, as `snap.crop.set` does), snaps its moving edges to the area's edges and
//!   center lines and to the window edges within 8 screen px, and lands on whole pixels.
//! - **Enter** applies the pending crop with `snap.crop.set { target, rect }` (in
//!   target pixels; for the image target relative to the export's top left). An unchanged crop
//!   sends nothing. Arrows nudge the crop by 1 px (Shift: 10 px). Esc cancels a drag, then
//!   drops the pending crop. Reset is `snap.crop.reset`, sent by the UI.
//! - **Display.** A [`DisplayItem::CropDim`] over the area keeps the pending crop (else the
//!   document's, else everything); the UI dims the rest to 65% black and draws corner
//!   brackets on it. While dragging, rule-of-thirds [`GuideKind::Thirds`] lines cross the crop
//!   and [`GuideKind::Snap`] lines show the edges it snapped to.
//!
//! The canvas does not lay out the frame, so the image target needs `area`: the export's
//! box in canvas coordinates, at one unit per export pixel. Without it the image target does
//! nothing.

use serde::Deserialize;
use serde_json::json;
use shade_core::{PixelRect, Point, Rect};
use shade_doc::{Aspect, CropTarget};

use crate::display::{DisplayItem, DisplayList, Guide, GuideKind};
use crate::handles;
use crate::hit::{distance, rect_of};
use crate::input::{DRAG_THRESHOLD_PX, Key, Modifiers};
use crate::snapping::clamped;
use crate::tool::{Command, Context, Tool, ToolCx, ToolId};
use crate::tools::parse_style;

/// The crop tool's options, from [`Context::style`].
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CropOptions {
    /// What to crop; the screenshot by default.
    #[serde(default)]
    pub target: Option<CropTarget>,
    /// An aspect preset (`"16:9"`); `auto` or none for free.
    #[serde(default)]
    pub aspect: Option<Aspect>,
    /// For the image target: the export's box in canvas coordinates. The shot target always
    /// uses the source image.
    #[serde(default)]
    pub area: Option<Rect>,
    /// Window bounds in canvas coordinates whose edges the crop snaps to.
    #[serde(default)]
    pub windows: Vec<Rect>,
}

/// The options resolved against the document.
#[derive(Debug, Clone)]
struct Setup {
    target: CropTarget,
    ratio: Option<(u32, u32)>,
    area: Rect,
    /// The document's crop, in canvas coordinates.
    current: Option<Rect>,
    xs: Vec<f64>,
    ys: Vec<f64>,
}

impl Setup {
    fn of(ctx: &Context<'_>) -> Option<Setup> {
        let opts: CropOptions = parse_style(ctx).unwrap_or_default();
        let target = opts.target.unwrap_or(CropTarget::Shot);
        let area = match target {
            CropTarget::Shot => ctx.image_bounds(),
            CropTarget::Image => opts.area?,
        };
        if area.width() <= 0.0 || area.height() <= 0.0 {
            return None;
        }
        let current = ctx.doc.crop().get(target).and_then(|r| {
            let r = r.to_rect().ok()?;
            Some(match target {
                CropTarget::Shot => r,
                CropTarget::Image => {
                    rect_of(r.x() + area.x(), r.y() + area.y(), r.width(), r.height())
                }
            })
            // An image crop can outlast a smaller frame; only what is inside counts.
            .and_then(|r| r.intersect(area))
        });
        let ratio = match opts.aspect {
            Some(Aspect::Ratio { width, height }) => Some((width, height)),
            _ => None,
        };
        let mut xs = vec![area.x(), area.x() + area.width() / 2.0, area.right()];
        let mut ys = vec![area.y(), area.y() + area.height() / 2.0, area.bottom()];
        for w in &opts.windows {
            xs.extend([w.x(), w.right()]);
            ys.extend([w.y(), w.bottom()]);
        }
        // Lines outside the area would pull the crop out of it.
        xs.retain(|x| (area.x()..=area.right()).contains(x));
        ys.retain(|y| (area.y()..=area.bottom()).contains(y));
        Some(Setup {
            target,
            ratio,
            area,
            current,
            xs,
            ys,
        })
    }

    fn ratio(&self) -> Option<f64> {
        self.ratio.map(|(w, h)| f64::from(w) / f64::from(h))
    }

    /// `r` in target pixels.
    fn to_target(&self, r: Rect) -> PixelRect {
        let r = match self.target {
            CropTarget::Shot => r,
            CropTarget::Image => rect_of(
                r.x() - self.area.x(),
                r.y() - self.area.y(),
                r.width(),
                r.height(),
            ),
        };
        r.to_pixel_rect()
    }

    /// The point clamped into the area.
    fn inside(&self, p: Point) -> Point {
        clamped(
            p.x().clamp(self.area.x(), self.area.right()),
            p.y().clamp(self.area.y(), self.area.bottom()),
        )
    }
}

/// Which part of the crop a drag holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    /// A new crop from the press.
    New,
    /// The whole crop.
    Move(Rect),
    /// A corner, with the opposite corner fixed.
    Corner(Point),
    /// An edge of the crop as it was.
    Edge(Side, Rect),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone)]
struct CropDrag {
    grab: Grab,
    anchor: Point,
    moved: bool,
    rect: Option<Rect>,
    guides: Vec<Guide>,
}

/// The crop tool.
#[derive(Debug, Clone, Default)]
pub struct Crop {
    /// The crop being set up, in canvas coordinates, not yet applied.
    pending: Option<Rect>,
    drag: Option<CropDrag>,
}

/// The nearest line to `v` within `reach`.
fn snap_to(v: f64, lines: &[f64], reach: f64) -> Option<f64> {
    lines
        .iter()
        .copied()
        .filter(|l| (l - v).abs() <= reach)
        .min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()))
}

/// `r` with its edges rounded to whole pixels; `None` when nothing is left.
/// Rounded on the pixel grid that starts at `origin` (the target's top left), and at `ratio`
/// shrunk to the same centred fit `snap.crop.set` makes, so what shows is what applies.
fn whole(r: Rect, origin: Point, ratio: Option<(u32, u32)>) -> Option<Rect> {
    let (ox, oy) = (origin.x(), origin.y());
    let (x0, y0) = ((r.x() - ox).round(), (r.y() - oy).round());
    let (mut w, mut h) = (
        (r.right() - ox).round() - x0,
        (r.bottom() - oy).round() - y0,
    );
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (mut x, mut y) = (x0, y0);
    if let Some((rw, rh)) = ratio {
        let (rw, rh) = (f64::from(rw.max(1)), f64::from(rh.max(1)));
        let (nw, nh) = if w * rh > h * rw {
            ((h * rw / rh).floor().max(1.0), h)
        } else {
            (w, (w * rh / rw).floor().max(1.0))
        };
        x += ((w - nw) / 2.0).floor();
        y += ((h - nh) / 2.0).floor();
        (w, h) = (nw, nh);
    }
    Some(rect_of(x + ox, y + oy, w, h))
}

/// `v` clamped so a span of `len` from it stays in `lo..=hi` (at `lo` when it cannot).
fn fit(v: f64, len: f64, lo: f64, hi: f64) -> f64 {
    v.clamp(lo, (hi - len).max(lo))
}

/// A rectangle from `fixed` toward `to`, kept inside `area`, square or at `ratio` (shrinking
/// to the largest fit).
fn anchored(fixed: Point, to: Point, area: Rect, ratio: Option<f64>, square: bool) -> Rect {
    let (sx, sy) = (to.x() >= fixed.x(), to.y() >= fixed.y());
    let max_w = if sx {
        area.right() - fixed.x()
    } else {
        fixed.x() - area.x()
    };
    let max_h = if sy {
        area.bottom() - fixed.y()
    } else {
        fixed.y() - area.y()
    };
    let mut w = (to.x() - fixed.x()).abs().min(max_w).max(0.0);
    let mut h = (to.y() - fixed.y()).abs().min(max_h).max(0.0);
    match ratio {
        Some(r) => {
            if w > h * r {
                w = h * r;
            } else {
                h = w / r;
            }
        }
        None if square => {
            let s = w.max(h).min(max_w).min(max_h);
            (w, h) = (s, s);
        }
        None => {}
    }
    let x = if sx { fixed.x() } else { fixed.x() - w };
    let y = if sy { fixed.y() } else { fixed.y() - h };
    rect_of(x, y, w, h)
}

impl Crop {
    /// The crop waiting for Enter, in canvas coordinates.
    pub fn pending(&self) -> Option<Rect> {
        self.pending
    }

    /// What the crop keeps right now: the drag, the pending crop, the document's crop.
    fn keep(&self, s: &Setup) -> Option<Rect> {
        self.drag
            .as_ref()
            .filter(|d| d.moved)
            .and_then(|d| d.rect)
            .or(self.pending)
            .or(s.current)
    }

    /// The grab for a press at `p`.
    fn grab(&self, ctx: &Context<'_>, s: &Setup, p: Point) -> Grab {
        let Some(r) = self.pending.or(s.current) else {
            return Grab::New;
        };
        let reach = handles::reach(ctx.view);
        let corners = [
            (Point::new(r.x(), r.y()), Point::new(r.right(), r.bottom())),
            (Point::new(r.right(), r.y()), Point::new(r.x(), r.bottom())),
            (Point::new(r.x(), r.bottom()), Point::new(r.right(), r.y())),
            (Point::new(r.right(), r.bottom()), Point::new(r.x(), r.y())),
        ];
        for (corner, opposite) in corners {
            if let (Ok(c), Ok(o)) = (corner, opposite)
                && distance(c, p) <= reach
            {
                return Grab::Corner(o);
            }
        }
        let in_x = p.x() >= r.x() - reach && p.x() <= r.right() + reach;
        let in_y = p.y() >= r.y() - reach && p.y() <= r.bottom() + reach;
        let near = |a: f64, b: f64| (a - b).abs() <= reach;
        if in_y && near(p.x(), r.x()) {
            return Grab::Edge(Side::Left, r);
        }
        if in_y && near(p.x(), r.right()) {
            return Grab::Edge(Side::Right, r);
        }
        if in_x && near(p.y(), r.y()) {
            return Grab::Edge(Side::Top, r);
        }
        if in_x && near(p.y(), r.bottom()) {
            return Grab::Edge(Side::Bottom, r);
        }
        if r.contains(p) {
            Grab::Move(r)
        } else {
            Grab::New
        }
    }

    fn update(&mut self, ctx: &Context<'_>, p: Point, mods: Modifiers) {
        let Some(s) = Setup::of(ctx) else {
            return;
        };
        let Some(d) = self.drag.as_mut() else {
            return;
        };
        if distance(d.anchor, p) > ctx.view.doc_len(DRAG_THRESHOLD_PX) {
            d.moved = true;
        }
        let reach = ctx.snap_distance();
        let mut guides = Vec::new();
        let mut snap_x = |v: f64, guides: &mut Vec<Guide>| match snap_to(v, &s.xs, reach) {
            Some(x) => {
                guides.push(vline(x, s.area));
                x
            }
            None => v,
        };
        let snap_y = |v: f64, guides: &mut Vec<Guide>| match snap_to(v, &s.ys, reach) {
            Some(y) => {
                guides.push(hline(y, s.area));
                y
            }
            None => v,
        };
        let ratio = s.ratio();
        let square = mods.shift && ratio.is_none();
        let rect = match d.grab {
            Grab::New => {
                let from = clamped(
                    snap_x(d.anchor.x(), &mut guides),
                    snap_y(d.anchor.y(), &mut guides),
                );
                let to = clamped(snap_x(p.x(), &mut guides), snap_y(p.y(), &mut guides));
                anchored(s.inside(from), s.inside(to), s.area, ratio, square)
            }
            Grab::Corner(fixed) => {
                let to = clamped(snap_x(p.x(), &mut guides), snap_y(p.y(), &mut guides));
                anchored(fixed, s.inside(to), s.area, ratio, square)
            }
            Grab::Move(start) => {
                let (dx, dy) = (p.x() - d.anchor.x(), p.y() - d.anchor.y());
                let (w, h) = (start.width(), start.height());
                let a = s.area;
                let x = fit(start.x() + dx, w, a.x(), a.right());
                let y = fit(start.y() + dy, h, a.y(), a.bottom());
                let (sx, gx) = snap_span(x, w, &s.xs, reach);
                let (sy, gy) = snap_span(y, h, &s.ys, reach);
                // A snap that would leave the area is not taken.
                let (x, gx) = if fit(sx, w, a.x(), a.right()) == sx {
                    (sx, gx)
                } else {
                    (x, None)
                };
                let (y, gy) = if fit(sy, h, a.y(), a.bottom()) == sy {
                    (sy, gy)
                } else {
                    (y, None)
                };
                guides.extend(gx.map(|v| vline(v, a)));
                guides.extend(gy.map(|v| hline(v, a)));
                rect_of(x, y, w, h)
            }
            Grab::Edge(side, start) => {
                let p = s.inside(p);
                edge(side, start, p, &s, ratio, &mut snap_x, &snap_y, &mut guides)
            }
        };
        // A move keeps the crop's size; only drawing and resizing take the aspect fit.
        let fit_ratio = match d.grab {
            Grab::Move(_) => None,
            _ => s.ratio,
        };
        d.rect = whole(rect, s.area.origin(), fit_ratio);
        d.guides = guides;
    }

    /// Sends the pending crop; true when there was one.
    fn apply(&mut self, cx: &mut ToolCx<'_, '_>) -> bool {
        let Some(rect) = self.pending.take() else {
            return false;
        };
        let Some(s) = Setup::of(cx.ctx) else {
            return true;
        };
        let px = s.to_target(rect);
        if s.current.map(|c| s.to_target(c)) == Some(px) {
            return true;
        }
        // The drag already made the aspect fit; sending `aspect` would fit it again.
        cx.emit(Command::new(
            "snap.crop.set",
            json!({ "target": s.target, "rect": px }),
        ));
        true
    }

    fn nudge(&mut self, ctx: &Context<'_>, dx: f64, dy: f64) -> bool {
        let Some(s) = Setup::of(ctx) else {
            return false;
        };
        let Some(r) = self.pending.or(s.current) else {
            return false;
        };
        let x = fit(r.x() + dx, r.width(), s.area.x(), s.area.right());
        let y = fit(r.y() + dy, r.height(), s.area.y(), s.area.bottom());
        self.pending = Some(rect_of(x, y, r.width(), r.height()));
        true
    }
}

/// A span starting at `x` of length `len`, moved so its start, middle or end lands on the
/// nearest line within `reach`; the line it snapped to, if any.
fn snap_span(x: f64, len: f64, lines: &[f64], reach: f64) -> (f64, Option<f64>) {
    let mut best: Option<(f64, f64)> = None;
    for at in [x, x + len / 2.0, x + len] {
        if let Some(l) = snap_to(at, lines, reach) {
            let off = l - at;
            if best.is_none_or(|(b, _)| off.abs() < b.abs()) {
                best = Some((off, l));
            }
        }
    }
    match best {
        Some((off, l)) => (x + off, Some(l)),
        None => (x, None),
    }
}

/// The crop with one edge of `start` moved to `p`. With a ratio, the other side follows,
/// centered on the crop, shrinking to fit the area.
#[allow(clippy::too_many_arguments)]
fn edge(
    side: Side,
    start: Rect,
    p: Point,
    s: &Setup,
    ratio: Option<f64>,
    snap_x: &mut impl FnMut(f64, &mut Vec<Guide>) -> f64,
    snap_y: &impl Fn(f64, &mut Vec<Guide>) -> f64,
    guides: &mut Vec<Guide>,
) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (start.x(), start.y(), start.right(), start.bottom());
    match side {
        Side::Left => x0 = snap_x(p.x(), guides).min(x1),
        Side::Right => x1 = snap_x(p.x(), guides).max(x0),
        Side::Top => y0 = snap_y(p.y(), guides).min(y1),
        Side::Bottom => y1 = snap_y(p.y(), guides).max(y0),
    }
    let Some(r) = ratio else {
        return rect_of(x0, y0, x1 - x0, y1 - y0);
    };
    let a = s.area;
    if matches!(side, Side::Left | Side::Right) {
        let cy = (y0 + y1) / 2.0;
        let max_h = 2.0 * (cy - a.y()).min(a.bottom() - cy);
        let mut w = x1 - x0;
        let h = (w / r).min(max_h);
        w = h * r;
        if side == Side::Left {
            x0 = x1 - w;
        } else {
            x1 = x0 + w;
        }
        rect_of(x0, cy - h / 2.0, x1 - x0, h)
    } else {
        let cx = (x0 + x1) / 2.0;
        let max_w = 2.0 * (cx - a.x()).min(a.right() - cx);
        let mut h = y1 - y0;
        let w = (h * r).min(max_w);
        h = w / r;
        if side == Side::Top {
            y0 = y1 - h;
        } else {
            y1 = y0 + h;
        }
        rect_of(cx - w / 2.0, y0, w, y1 - y0)
    }
}

fn vline(x: f64, area: Rect) -> Guide {
    Guide {
        from: clamped(x, area.y()),
        to: clamped(x, area.bottom()),
        kind: GuideKind::Snap,
    }
}

fn hline(y: f64, area: Rect) -> Guide {
    Guide {
        from: clamped(area.x(), y),
        to: clamped(area.right(), y),
        kind: GuideKind::Snap,
    }
}

/// The four rule-of-thirds lines across `r`.
pub fn thirds(r: Rect) -> [Guide; 4] {
    let g = |from: Point, to: Point| Guide {
        from,
        to,
        kind: GuideKind::Thirds,
    };
    let (w3, h3) = (r.width() / 3.0, r.height() / 3.0);
    [
        g(clamped(r.x() + w3, r.y()), clamped(r.x() + w3, r.bottom())),
        g(
            clamped(r.x() + 2.0 * w3, r.y()),
            clamped(r.x() + 2.0 * w3, r.bottom()),
        ),
        g(clamped(r.x(), r.y() + h3), clamped(r.right(), r.y() + h3)),
        g(
            clamped(r.x(), r.y() + 2.0 * h3),
            clamped(r.right(), r.y() + 2.0 * h3),
        ),
    ]
}

impl Tool for Crop {
    fn id(&self) -> ToolId {
        ToolId::Crop
    }

    fn pointer_down(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, _: Modifiers) {
        let Some(s) = Setup::of(cx.ctx) else {
            return;
        };
        self.drag = Some(CropDrag {
            grab: self.grab(cx.ctx, &s, p),
            anchor: p,
            moved: false,
            rect: None,
            guides: Vec::new(),
        });
    }

    fn drag(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.update(cx.ctx, p, mods);
    }

    fn pointer_up(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, mods: Modifiers) {
        self.update(cx.ctx, p, mods);
        if let Some(d) = self.drag.take()
            && d.moved
            && let Some(r) = d.rect
        {
            self.pending = Some(r);
        }
    }

    fn cancel(&mut self, _: &mut ToolCx<'_, '_>) {
        self.drag = None;
    }

    fn key(&mut self, cx: &mut ToolCx<'_, '_>, key: Key, mods: Modifiers) -> bool {
        if self.drag.is_some() || mods.ctrl || mods.alt {
            return false;
        }
        let step = if mods.shift { 10.0 } else { 1.0 };
        match key {
            Key::Enter => self.apply(cx),
            Key::Left => self.nudge(cx.ctx, -step, 0.0),
            Key::Right => self.nudge(cx.ctx, step, 0.0),
            Key::Up => self.nudge(cx.ctx, 0.0, -step),
            Key::Down => self.nudge(cx.ctx, 0.0, step),
            _ => false,
        }
    }

    fn escape(&mut self, _: &mut ToolCx<'_, '_>) -> bool {
        self.pending.take().is_some()
    }

    fn display(&self, ctx: &Context<'_>, out: &mut DisplayList) {
        let Some(s) = Setup::of(ctx) else {
            return;
        };
        let keep = self.keep(&s).unwrap_or(s.area);
        out.push(DisplayItem::CropDim {
            bounds: s.area,
            keep,
        });
        if let Some(d) = self.drag.as_ref().filter(|d| d.moved && d.rect.is_some()) {
            for g in thirds(keep) {
                out.push(DisplayItem::Guide(g));
            }
            for g in &d.guides {
                out.push(DisplayItem::Guide(*g));
            }
        }
    }
}
