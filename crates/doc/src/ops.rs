//! [`Op`]: every change to a document, applied by [`Document::apply`], which returns the op
//! that undoes it.
//!
//! `apply` checks the op against the document first and leaves the document untouched when it
//! fails, so a refused op never half-applies. The returned inverse restores the document
//! exactly (bit for bit, not "close enough"): moves undo by restoring the old annotations
//! rather than moving back, so float rounding cannot drift. Applying the inverse returns the
//! original op's effect undone, and its own inverse redoes it.

use std::collections::HashSet;

use anchan_core::geometry::PixelRect;
use anchan_core::{AnnotationId, Error};

use crate::annotation::Annotation;
use crate::document::{CropTarget, Document, MAX_ANNOTATIONS, Rotation};
use crate::frame::{Aspect, Background, Border, Shadow};
use crate::style::{Percent, Px};

/// How deeply batches may nest.
pub const MAX_BATCH_DEPTH: usize = 8;

/// One change to a document.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// Insert `annotation` at `index` (0 is the bottom). Its id must be unused.
    Add {
        /// Position, `0..=len`.
        index: usize,
        /// The new annotation.
        annotation: Annotation,
    },
    /// Replace the annotation with the same id. Its kind must not change.
    Update {
        /// The new value.
        annotation: Annotation,
    },
    /// Move the annotations `ids` by `(dx, dy)` source pixels.
    Move {
        /// Which annotations; unique and present.
        ids: Vec<AnnotationId>,
        /// Horizontal offset.
        dx: f64,
        /// Vertical offset.
        dy: f64,
    },
    /// Remove the annotations `ids`.
    Delete {
        /// Which annotations; unique and present.
        ids: Vec<AnnotationId>,
    },
    /// Restack the annotations `ids`, keeping their relative order.
    Reorder {
        /// Which annotations; unique and present.
        ids: Vec<AnnotationId>,
        /// Where they go.
        to: ReorderTo,
    },
    /// Put every annotation in exactly this order, bottom to top. `order` must be a
    /// permutation of the current ids. The inverse of a reorder.
    Arrange {
        /// Every id, bottom to top.
        order: Vec<AnnotationId>,
    },
    /// Remove every annotation.
    Clear,
    /// Set one frame setting.
    SetFrame(FrameField),
    /// Set or reset (`None`) one crop.
    Crop {
        /// Which crop.
        target: CropTarget,
        /// The new crop.
        rect: Option<PixelRect>,
    },
    /// Rotate clockwise by `quarter_turns` (any integer, taken modulo 4).
    Rotate {
        /// Quarter turns; negative is counter-clockwise.
        quarter_turns: i32,
    },
    /// Several ops as one step, applied in order. All apply, or none do.
    Batch(Vec<Op>),
}

/// Where a reorder moves annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReorderTo {
    /// To the top, above everything else.
    Front,
    /// To the bottom.
    Back,
    /// Up one step past the next unselected annotation.
    Forward,
    /// Down one step past the previous unselected annotation.
    Backward,
    /// So the first of them sits at this index among the others (clamped to the end).
    Index(usize),
}

/// One frame setting, for [`Op::SetFrame`].
#[derive(Debug, Clone, PartialEq)]
pub enum FrameField {
    /// The background.
    Background(Background),
    /// Padding, percent of the screenshot's shorter side.
    Padding(Percent),
    /// Corner radius.
    Radius(Px),
    /// Drop shadow.
    Shadow(Shadow),
    /// Border.
    Border(Border),
    /// Aspect ratio.
    Aspect(Aspect),
    /// Auto balance margins.
    Balance(bool),
}

impl Document {
    /// Applies `op` and returns its inverse. On error the document is unchanged.
    pub fn apply(&mut self, op: Op) -> Result<Op, Error> {
        self.apply_at(op, 0)
    }

    fn apply_at(&mut self, op: Op, depth: usize) -> Result<Op, Error> {
        match op {
            Op::Add { index, annotation } => self.add(index, annotation),
            Op::Update { annotation } => self.update(annotation),
            Op::Move { ids, dx, dy } => self.move_by(&ids, dx, dy),
            Op::Delete { ids } => self.delete(&ids),
            Op::Reorder { ids, to } => self.reorder(&ids, to),
            Op::Arrange { order } => self.arrange(&order),
            Op::Clear => {
                let old = std::mem::take(&mut self.annotations);
                Ok(Op::Batch(readd(old.into_iter().enumerate())))
            }
            Op::SetFrame(field) => Ok(Op::SetFrame(self.set_frame(field))),
            Op::Crop { target, rect } => {
                self.check_crop(target, rect)?;
                let old = std::mem::replace(self.crop.slot(target), rect);
                Ok(Op::Crop { target, rect: old })
            }
            Op::Rotate { quarter_turns } => {
                let turns = quarter_turns.rem_euclid(4);
                let now = i32::from(self.rotation.quarter_turns());
                self.rotation = Rotation::from_quarter_turns(now + turns);
                Ok(Op::Rotate {
                    quarter_turns: (4 - turns) % 4,
                })
            }
            Op::Batch(ops) => self.batch(ops, depth),
        }
    }

    fn add(&mut self, index: usize, annotation: Annotation) -> Result<Op, Error> {
        if index > self.annotations.len() {
            return Err(Error::bad_params(format!(
                "index {index} is past the end ({} annotations)",
                self.annotations.len()
            )));
        }
        if self.annotations.len() >= MAX_ANNOTATIONS {
            return Err(Error::bad_params(format!(
                "a document holds at most {MAX_ANNOTATIONS} annotations"
            )));
        }
        if self.annotation(annotation.id).is_some() {
            return Err(Error::bad_params(format!(
                "annotation {} already exists",
                annotation.id
            )));
        }
        let id = annotation.id;
        self.annotations.insert(index, annotation);
        Ok(Op::Delete { ids: vec![id] })
    }

    fn update(&mut self, annotation: Annotation) -> Result<Op, Error> {
        let i = self.find(annotation.id)?;
        let slot = &mut self.annotations[i];
        if slot.shape.kind() != annotation.shape.kind() {
            return Err(Error::bad_params(format!(
                "annotation {} is a {:?}; an update cannot change its kind",
                annotation.id,
                slot.shape.kind()
            )));
        }
        let old = std::mem::replace(slot, annotation);
        Ok(Op::Update { annotation: old })
    }

    fn move_by(&mut self, ids: &[AnnotationId], dx: f64, dy: f64) -> Result<Op, Error> {
        let at = self.find_all(ids)?;
        let mut moved = Vec::with_capacity(at.len());
        for &i in &at {
            let a = &self.annotations[i];
            let shape = a
                .shape
                .translated(dx, dy)
                .map_err(|e| Error::bad_params(format!("cannot move annotation {}: {e}", a.id)))?;
            moved.push(shape);
        }
        let mut undo = Vec::with_capacity(at.len());
        for (i, shape) in at.into_iter().zip(moved) {
            let old = std::mem::replace(&mut self.annotations[i].shape, shape);
            undo.push(Op::Update {
                annotation: Annotation {
                    id: self.annotations[i].id,
                    shape: old,
                },
            });
        }
        Ok(Op::Batch(undo))
    }

    fn delete(&mut self, ids: &[AnnotationId]) -> Result<Op, Error> {
        self.find_all(ids)?;
        let gone: HashSet<AnnotationId> = ids.iter().copied().collect();
        let mut removed = Vec::with_capacity(ids.len());
        let mut kept = Vec::with_capacity(self.annotations.len() - ids.len());
        for (i, a) in std::mem::take(&mut self.annotations)
            .into_iter()
            .enumerate()
        {
            if gone.contains(&a.id) {
                removed.push((i, a));
            } else {
                kept.push(a);
            }
        }
        self.annotations = kept;
        // Re-inserting at the old indexes in ascending order rebuilds the exact old stack.
        Ok(Op::Batch(readd(removed.into_iter())))
    }

    fn reorder(&mut self, ids: &[AnnotationId], to: ReorderTo) -> Result<Op, Error> {
        self.find_all(ids)?;
        let old = self.order();
        let picked: HashSet<AnnotationId> = ids.iter().copied().collect();
        let all = std::mem::take(&mut self.annotations);
        self.annotations = restack(all, &picked, to);
        Ok(Op::Arrange { order: old })
    }

    fn arrange(&mut self, order: &[AnnotationId]) -> Result<Op, Error> {
        if order.len() != self.annotations.len() {
            return Err(Error::bad_params(
                "an arrangement must list every annotation once",
            ));
        }
        if order.is_empty() {
            return Ok(Op::Arrange { order: Vec::new() });
        }
        let at = self.find_all(order)?;
        let old = self.order();
        let mut slots: Vec<Option<Annotation>> = std::mem::take(&mut self.annotations)
            .into_iter()
            .map(Some)
            .collect();
        // find_all proved every index is in range and distinct, so each take finds a value.
        self.annotations = at.into_iter().filter_map(|i| slots[i].take()).collect();
        Ok(Op::Arrange { order: old })
    }

    fn set_frame(&mut self, field: FrameField) -> FrameField {
        let f = &mut self.frame;
        match field {
            FrameField::Background(v) => {
                FrameField::Background(std::mem::replace(&mut f.background, v))
            }
            FrameField::Padding(v) => FrameField::Padding(std::mem::replace(&mut f.padding, v)),
            FrameField::Radius(v) => FrameField::Radius(std::mem::replace(&mut f.radius, v)),
            FrameField::Shadow(v) => FrameField::Shadow(std::mem::replace(&mut f.shadow, v)),
            FrameField::Border(v) => FrameField::Border(std::mem::replace(&mut f.border, v)),
            FrameField::Aspect(v) => FrameField::Aspect(std::mem::replace(&mut f.aspect, v)),
            FrameField::Balance(v) => FrameField::Balance(std::mem::replace(&mut f.balance, v)),
        }
    }

    fn batch(&mut self, ops: Vec<Op>, depth: usize) -> Result<Op, Error> {
        if depth >= MAX_BATCH_DEPTH {
            return Err(Error::bad_params(format!(
                "batches nest at most {MAX_BATCH_DEPTH} deep"
            )));
        }
        // Work on a copy so a failure part way leaves `self` untouched. Cloning is cheap: the
        // image is shared and annotations are small.
        let mut work = self.clone();
        let mut undo = Vec::with_capacity(ops.len());
        for op in ops {
            undo.push(work.apply_at(op, depth + 1)?);
        }
        *self = work;
        // Undo runs the inverses last to first. Splicing batch inverses in (their own order
        // kept) keeps every inverse one flat batch, so it never hits the nesting limit.
        let flat = undo
            .into_iter()
            .rev()
            .flat_map(|op| match op {
                Op::Batch(ops) => ops,
                op => vec![op],
            })
            .collect();
        Ok(Op::Batch(flat))
    }

    fn order(&self) -> Vec<AnnotationId> {
        self.annotations.iter().map(|a| a.id).collect()
    }

    fn find(&self, id: AnnotationId) -> Result<usize, Error> {
        self.index_of(id)
            .ok_or_else(|| Error::not_found(format!("no annotation {id}")))
    }

    /// The indexes of `ids`, which must be non-empty, unique and present.
    fn find_all(&self, ids: &[AnnotationId]) -> Result<Vec<usize>, Error> {
        if ids.is_empty() {
            return Err(Error::bad_params("no annotations given"));
        }
        let mut seen = HashSet::with_capacity(ids.len());
        ids.iter()
            .map(|&id| {
                if !seen.insert(id) {
                    return Err(Error::bad_params(format!(
                        "annotation {id} is listed twice"
                    )));
                }
                self.find(id)
            })
            .collect()
    }
}

/// Adds that put `(index, annotation)` pairs back, in the order given.
fn readd(items: impl Iterator<Item = (usize, Annotation)>) -> Vec<Op> {
    items
        .map(|(index, annotation)| Op::Add { index, annotation })
        .collect()
}

/// `all` with the `picked` annotations moved as `to` says, relative order kept.
fn restack(all: Vec<Annotation>, picked: &HashSet<AnnotationId>, to: ReorderTo) -> Vec<Annotation> {
    let is_picked = |a: &Annotation| picked.contains(&a.id);
    match to {
        ReorderTo::Front | ReorderTo::Back | ReorderTo::Index(_) => {
            let (sel, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(is_picked);
            let at = match to {
                ReorderTo::Back => 0,
                ReorderTo::Index(i) => i.min(rest.len()),
                _ => rest.len(),
            };
            let mut out = rest;
            out.splice(at..at, sel);
            out
        }
        ReorderTo::Forward => {
            let mut out = all;
            // Walk top-down so a picked run moves up as a block past one unpicked neighbour.
            for i in (0..out.len().saturating_sub(1)).rev() {
                if is_picked(&out[i]) && !is_picked(&out[i + 1]) {
                    out.swap(i, i + 1);
                }
            }
            out
        }
        ReorderTo::Backward => {
            let mut out = all;
            for i in 1..out.len() {
                if is_picked(&out[i]) && !is_picked(&out[i - 1]) {
                    out.swap(i, i - 1);
                }
            }
            out
        }
    }
}
