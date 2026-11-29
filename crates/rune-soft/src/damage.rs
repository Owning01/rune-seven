//! Frame-to-frame damage tracking.
//!
//! Each instance is hashed by value. A frame whose stream and clear colour are
//! byte-identical to the previous one reports `None`: the caller can then skip
//! rasterization and presentation entirely. A changed instance contributes its
//! bounding box, intersected with the viewport, to the dirty set.
//!
//! Up to `MAX_DIRTY_RECTS` disjoint rectangles are tracked so a host can blit
//! only the regions that actually changed. Rectangles merge when they touch or
//! when a merged box is no larger than its two parts, and the whole set
//! collapses to its bounding box once it covers most of the viewport.

use crate::{DirtyRect, SoftInstance};

/// Most disjoint dirty rectangles kept before collapsing to one bounding box.
pub const MAX_DIRTY_RECTS: usize = 4;

/// Placeholder that fills the unused slots of the rectangle array.
const EMPTY_RECT: DirtyRect = DirtyRect { x: 0, y: 0, w: 0, h: 0 };

/// Collapse the set to its bounding box once it covers more than `3/5` of the
/// viewport. Four overlapping blits cost more than one large one at that point.
const COVER_NUM: u64 = 3;
const COVER_DEN: u64 = 5;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[inline]
fn hash_bytes(bytes: &[u8], seed: u64) -> u64 {
    let mut h = seed;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(FNV_PRIME);
    }
    h
}

#[inline]
fn hash_instance(i: &SoftInstance) -> u64 {
    hash_bytes(bytemuck::bytes_of(i), FNV_OFFSET)
}

#[inline]
fn rect_area(r: DirtyRect) -> u64 {
    u64::from(r.w) * u64::from(r.h)
}

/// Smallest rectangle containing both inputs.
#[inline]
fn union(a: DirtyRect, b: DirtyRect) -> DirtyRect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let right = a.x.saturating_add(a.w).max(b.x.saturating_add(b.w));
    let bottom = a.y.saturating_add(a.h).max(b.y.saturating_add(b.h));
    DirtyRect { x, y, w: right - x, h: bottom - y }
}

/// True when the two rectangles overlap or share an edge.
#[inline]
fn touches(a: DirtyRect, b: DirtyRect) -> bool {
    a.x <= b.x.saturating_add(b.w)
        && b.x <= a.x.saturating_add(a.w)
        && a.y <= b.y.saturating_add(b.h)
        && b.y <= a.y.saturating_add(a.h)
}

/// Merging is free when the boxes touch, and still worth it when the merged box
/// is no larger than the two separate blits it replaces.
#[inline]
fn should_merge(a: DirtyRect, b: DirtyRect) -> bool {
    touches(a, b) || rect_area(union(a, b)) <= rect_area(a).saturating_add(rect_area(b))
}

/// Tracks the previous instance stream and computes the union of changed boxes.
#[derive(Clone, Debug)]
pub struct DamageTracker {
    hashes: Vec<u64>,
    scene_hash: u64,
    rects: [DirtyRect; MAX_DIRTY_RECTS],
    rect_count: usize,
    width: u32,
    height: u32,
    has_prev: bool,
    invalid: bool,
}

impl Default for DamageTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl DamageTracker {
    pub fn new() -> Self {
        Self {
            hashes: Vec::new(),
            scene_hash: 0,
            rects: [EMPTY_RECT; MAX_DIRTY_RECTS],
            rect_count: 0,
            width: 0,
            height: 0,
            has_prev: false,
            invalid: true,
        }
    }

    /// Force a full redraw on the next `update`.
    pub fn invalidate(&mut self) {
        self.invalid = true;
    }

    /// Forget the previous frame completely.
    pub fn reset(&mut self) {
        self.hashes.clear();
        self.scene_hash = 0;
        self.rect_count = 0;
        self.has_prev = false;
        self.invalid = true;
    }

    /// The bounding union of the dirty rectangles of the last `update`.
    pub fn dirty(&self) -> Option<DirtyRect> {
        self.union()
    }

    /// The disjoint dirty rectangles of the last `update`, in discovery order.
    ///
    /// Empty when the frame was identical to the previous one. Their bounding
    /// union always equals [`DamageTracker::dirty`].
    pub fn dirty_rects(&self) -> &[DirtyRect] {
        &self.rects[..self.rect_count]
    }

    /// Hash one instance stream. Exposed for tools and tests.
    pub fn hash_stream(instances: &[SoftInstance], seed: u64) -> u64 {
        let mut h = seed;
        for i in instances {
            h = hash_instance(i) ^ h.wrapping_mul(FNV_PRIME);
        }
        h
    }

    /// Compare `instances` with the previous frame and return the dirty rectangle.
    ///
    /// `None` means the frame is identical and no rasterization is needed.
    pub fn update(
        &mut self,
        instances: &[SoftInstance],
        clear: [f32; 4],
        width: u32,
        height: u32,
    ) -> Option<DirtyRect> {
        let scene = Self::hash_stream(instances, FNV_OFFSET)
            ^ hash_bytes(bytemuck::cast_slice(&clear), FNV_PRIME)
            ^ u64::from(width) << 32
            ^ u64::from(height);

        if self.has_prev && !self.invalid && scene == self.scene_hash {
            self.rect_count = 0;
            return None;
        }

        let identical_count = self.has_prev
            && !self.invalid
            && self.hashes.len() == instances.len()
            && self.width == width
            && self.height == height;

        self.rect_count = 0;
        self.width = width;
        self.height = height;
        let viewport = u64::from(width) * u64::from(height);
        let full = DirtyRect { x: 0, y: 0, w: width, h: height };

        if !identical_count {
            self.push(full, viewport);
        } else {
            for (index, inst) in instances.iter().enumerate() {
                if self.hashes[index] == hash_instance(inst) {
                    continue;
                }
                let b = crate::raster::instance_bounds(inst, width, height);
                if let Some(r) = dirty_from_bounds(b, width, height) {
                    self.push(r, viewport);
                }
            }
            if self.rect_count == 0 {
                // Only the clear colour changed. The whole frame must be repainted.
                self.push(full, viewport);
            }
        }

        self.hashes.clear();
        self.hashes.reserve(instances.len());
        for i in instances {
            self.hashes.push(hash_instance(i));
        }
        self.scene_hash = scene;
        self.has_prev = true;
        self.invalid = false;
        self.dirty()
    }

    /// Bounding union of the tracked rectangles.
    fn union(&self) -> Option<DirtyRect> {
        let mut it = self.rects[..self.rect_count].iter().copied();
        let first = it.next()?;
        Some(it.fold(first, union))
    }

    /// Insert one changed box, merging it into the tracked set.
    fn push(&mut self, rect: DirtyRect, viewport: u64) {
        if rect.w == 0 || rect.h == 0 {
            return;
        }
        let mut pending = rect;
        let mut at = 0;
        while at < self.rect_count {
            if should_merge(self.rects[at], pending) {
                pending = union(self.rects[at], pending);
                self.rect_count -= 1;
                self.rects[at] = self.rects[self.rect_count];
                at = 0;
            } else {
                at += 1;
            }
        }
        if self.rect_count >= MAX_DIRTY_RECTS {
            // Out of slots: one bounding box is still correct, just coarser.
            for slot in &self.rects[..self.rect_count] {
                pending = union(*slot, pending);
            }
            self.rect_count = 0;
        }
        self.rects[self.rect_count] = pending;
        self.rect_count += 1;
        self.collapse_if_covered(viewport);
    }

    /// Four rectangles worth of blits are worse than one when the tracked set
    /// already covers most of the viewport.
    fn collapse_if_covered(&mut self, viewport: u64) {
        if self.rect_count < 2 {
            return;
        }
        let covered: u64 = self.rects[..self.rect_count].iter().map(|r| rect_area(*r)).sum();
        if covered.saturating_mul(COVER_DEN) <= viewport.saturating_mul(COVER_NUM) {
            return;
        }
        if let Some(bounds) = self.union() {
            self.rects[0] = bounds;
            self.rect_count = 1;
        }
    }
}

#[inline]
fn dirty_from_bounds(b: [i32; 4], width: u32, height: u32) -> Option<DirtyRect> {
    // Clamp in signed space: casting a negative edge to `u32` would wrap to a
    // huge value and damage the whole row or column.
    let x0 = i64::from(b[0]).clamp(0, i64::from(width));
    let y0 = i64::from(b[1]).clamp(0, i64::from(height));
    let x1 = i64::from(b[2]).clamp(0, i64::from(width));
    let y1 = i64::from(b[3]).clamp(0, i64::from(height));
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    Some(DirtyRect {
        x: x0 as u32,
        y: y0 as u32,
        w: (x1 - x0) as u32,
        h: (y1 - y0) as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_CLIP: [f32; 4] = [-1e6, -1e6, 1e6, 1e6];

    fn inst(x: f32, y: f32) -> SoftInstance {
        SoftInstance {
            rect: [x, y, 10.0, 10.0],
            params: [0.0, 0.0, 0.0, 0.0],
            fill: [1.0, 1.0, 1.0, 1.0],
            clip: NO_CLIP,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// Same box as `inst`, different hash.
    fn tinted(x: f32, y: f32) -> SoftInstance {
        let mut i = inst(x, y);
        i.fill[0] = 0.25;
        i
    }

    fn rect(x: u32, y: u32, w: u32, h: u32) -> DirtyRect {
        DirtyRect { x, y, w, h }
    }

    #[test]
    fn identical_frame_is_free() {
        let mut d = DamageTracker::new();
        let instances = [inst(10.0, 10.0)];
        let first = d.update(&instances, [0.0; 4], 100, 100);
        assert_eq!(first, Some(rect(0, 0, 100, 100)));
        assert_eq!(d.update(&instances, [0.0; 4], 100, 100), None);
        assert!(d.dirty_rects().is_empty());
    }

    #[test]
    fn one_changed_instance_only_dirties_its_box() {
        let mut d = DamageTracker::new();
        let a = [inst(10.0, 10.0), inst(50.0, 50.0)];
        d.update(&a, [0.0; 4], 100, 100);
        let b = [inst(10.0, 10.0), inst(60.0, 50.0)];
        let dirty = d.update(&b, [0.0; 4], 100, 100);
        assert_eq!(dirty, Some(rect(59, 49, 12, 12)));
        assert_eq!(d.dirty_rects(), [rect(59, 49, 12, 12)].as_slice());
    }

    #[test]
    fn clear_change_and_invalidate_force_full_damage() {
        let mut d = DamageTracker::new();
        let a = [inst(10.0, 10.0)];
        d.update(&a, [0.0; 4], 100, 100);
        assert!(d.update(&a, [0.1, 0.0, 0.0, 1.0], 100, 100).is_some());
        d.update(&a, [0.0; 4], 100, 100);
        d.invalidate();
        assert_eq!(d.update(&a, [0.0; 4], 100, 100), Some(rect(0, 0, 100, 100)));
    }

    #[test]
    fn opposite_corners_keep_two_disjoint_rects() {
        let mut d = DamageTracker::new();
        let first = [inst(0.0, 0.0), inst(90.0, 90.0)];
        assert_eq!(d.update(&first, [0.0; 4], 100, 100), Some(rect(0, 0, 100, 100)));
        let changed = [tinted(0.0, 0.0), tinted(90.0, 90.0)];
        assert_eq!(d.update(&changed, [0.0; 4], 100, 100), Some(rect(0, 0, 100, 100)));

        let rects = d.dirty_rects();
        assert_eq!(rects.len(), 2, "{rects:?}");
        assert_eq!(rects[0], rect(0, 0, 11, 11));
        assert_eq!(rects[1], rect(89, 89, 11, 11));
        // One bounding box would cost 10_000 pixels; the two boxes cost 242.
        let total: u64 = rects.iter().map(|r| rect_area(*r)).sum();
        assert_eq!(total, 242);
        // The compatibility view is still the exact union.
        assert_eq!(d.dirty(), Some(union(rects[0], rects[1])));
    }

    #[test]
    fn overlapping_changes_merge_into_one_rect() {
        let mut d = DamageTracker::new();
        let first = [inst(10.0, 10.0), inst(20.0, 10.0)];
        d.update(&first, [0.0; 4], 100, 100);
        let changed = [tinted(10.0, 10.0), tinted(20.0, 10.0)];
        assert_eq!(d.update(&changed, [0.0; 4], 100, 100), Some(rect(9, 9, 22, 12)));
        assert_eq!(d.dirty_rects(), [rect(9, 9, 22, 12)].as_slice());
    }

    #[test]
    fn adjacent_changes_merge_into_one_rect() {
        let mut d = DamageTracker::new();
        // Boxes (9,9,12,12) and (21,9,12,12): they share the column x = 21.
        let first = [inst(10.0, 10.0), inst(22.0, 10.0)];
        d.update(&first, [0.0; 4], 100, 100);
        let changed = [tinted(10.0, 10.0), tinted(22.0, 10.0)];
        let dirty = d.update(&changed, [0.0; 4], 100, 100);
        assert_eq!(d.dirty_rects().len(), 1, "{:?}", d.dirty_rects());
        assert_eq!(dirty, Some(rect(9, 9, 24, 12)));
    }

    #[test]
    fn more_than_four_changes_collapse_to_one_box() {
        let mut d = DamageTracker::new();
        let xs = [0.0, 20.0, 40.0, 60.0, 80.0];
        let first: Vec<_> = xs.iter().map(|x| inst(*x, 0.0)).collect();
        d.update(&first, [0.0; 4], 100, 100);
        let changed: Vec<_> = xs.iter().map(|x| tinted(*x, 0.0)).collect();
        let dirty = d.update(&changed, [0.0; 4], 100, 100);
        assert_eq!(d.dirty_rects().len(), 1, "{:?}", d.dirty_rects());
        assert_eq!(dirty, Some(rect(0, 0, 91, 11)));
    }

    #[test]
    fn coverage_over_sixty_percent_collapses_to_the_bounding_box() {
        let mut d = DamageTracker::new();
        let viewport = 100 * 100;
        d.push(rect(0, 0, 62, 49), viewport);
        assert_eq!(d.dirty_rects().len(), 1);
        // 62*49 each: 6_076 pixels, just over 60% of a 100x100 viewport.
        d.push(rect(0, 51, 62, 49), viewport);
        assert_eq!(d.dirty_rects(), [rect(0, 0, 62, 100)].as_slice());
    }

    #[test]
    fn invalidate_and_reset_clear_the_tracked_rects() {
        let mut d = DamageTracker::new();
        let first = [inst(0.0, 0.0), inst(90.0, 90.0)];
        d.update(&first, [0.0; 4], 100, 100);
        let changed = [tinted(0.0, 0.0), tinted(90.0, 90.0)];
        d.update(&changed, [0.0; 4], 100, 100);
        assert_eq!(d.dirty_rects().len(), 2);

        d.invalidate();
        assert_eq!(d.update(&changed, [0.0; 4], 100, 100), Some(rect(0, 0, 100, 100)));
        assert_eq!(d.dirty_rects(), [rect(0, 0, 100, 100)].as_slice());

        d.reset();
        assert!(d.dirty_rects().is_empty());
        assert_eq!(d.dirty(), None);
    }

    #[test]
    fn offscreen_changes_do_not_wrap_into_the_whole_viewport() {
        let mut d = DamageTracker::new();
        let first = [inst(-40.0, -40.0), inst(50.0, 50.0)];
        assert_eq!(d.update(&first, [0.0; 4], 100, 100), Some(rect(0, 0, 100, 100)));
        let changed = [tinted(-40.0, -40.0), tinted(50.0, 50.0)];
        // A negative edge used to wrap to `u32::MAX` and damage everything.
        assert_eq!(d.update(&changed, [0.0; 4], 100, 100), Some(rect(49, 49, 12, 12)));
        assert_eq!(d.dirty_rects(), [rect(49, 49, 12, 12)].as_slice());
    }
}
