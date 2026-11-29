//! The Windows 96-DPI legibility stage: thin vertical stems fitted to the pixel grid and
//! widened by a fraction of a pixel. It is not a CoreGraphics stage. CoreText's autohinter
//! (`hint.rs`) moves only y; its font smoothing (`dilate`) grows every edge keyed by the ink's
//! luminance. Neither puts a 1 px stem on one pixel column, which is what 96-DPI greyscale text
//! needs most: a stem split evenly across two columns reads as grey, not as a stroke.
//!
//! The stage reads the hinted device-space outline before flattening, finds the near-vertical
//! sides of the straight stems, checks that the ink between each pair is filled, and builds one
//! monotone piecewise-linear x map that moves every side onto the pixel grid. It runs before
//! flattening on purpose: a flattened curve is a run of short near-vertical lines, and one of
//! those landing between a stem's sides would read as a third side and break the pairing. A
//! monotone map can't add self-intersections, and because it moves every point of the glyph it
//! never tears a contour:
//! outside the outermost stems the glyph translates, between stems the map distributes the
//! correction. Stems keep their weight: a stem narrower than `1 + DARKEN` grows to that, so
//! fitting never thins a stroke, and the growth is split evenly between its two sides (a hard
//! 1 px core plus a 1/16 px shoulder instead of two half-covered columns).
//!
//! Only straight stems are fitted. A side must be at least `MIN_SPAN` tall and within
//! `MAX_SLOPE` of vertical, and only consecutive sides whose vertical runs overlap are paired:
//! diagonals, curves without a straight side, and bold stems wider than `MAX_W` are left alone.

use super::{Cmd, Path, Point};

/// Device px the stage runs at: 96-DPI UI text, where stem weights are one to one and a half
/// pixels. Larger text has stems of two pixels and more, which the map would only distort.
const MIN_PPEM: f64 = 7.0;
const MAX_PPEM: f64 = 18.0;
/// A side is a run of segments at least this tall (device px) and this close to vertical:
/// `|dx| <= MAX_SLOPE * |dy|`.
const MIN_SPAN: f64 = 1.5;
const MAX_SLOPE: f64 = 0.2;
/// Shorter segments are curve pieces and terminals, not stem sides.
const MIN_EDGE_DY: f64 = 0.7;
/// Sides whose x agree this closely are one edge line (a stem is at least `MIN_W` wide, so its
/// two sides never merge).
const EDGE_X: f64 = 0.35;
/// Stem widths the stage fits: thinner ones are hairlines the growth would double, wider ones
/// are bold stems (1.7 px and up in the Windows 7 UI faces at 11-14 px).
const MIN_W: f64 = 0.75;
const MAX_W: f64 = 1.5;
/// Extra stem width, in device px, split between the two sides. 1/8 px is the same order as
/// CoreText's dilation for dark ink (0.13 px at 11 px) and keeps the stem's core on one column.
const DARKEN: f64 = 0.125;

/// One stem: the detected sides of its cross-section and where the map moves them.
struct Stem {
    xl: f64,
    xr: f64,
    xl2: f64,
    xr2: f64,
}

/// One near-vertical run of the outline, its x a length-weighted mean.
struct Side {
    x: f64,
    lo: f64,
    hi: f64,
    len: f64,
}

/// The glyph path's x map: the `(from, to)` position of each stem side, left to right.
pub(crate) struct StemHint {
    points: Vec<(f64, f64)>,
}

impl StemHint {
    /// `x` through the map: slope 1 outside the outermost sides, linear between sides.
    pub(crate) fn x(&self, x: f64) -> f64 {
        let p = &self.points;
        if p.is_empty() {
            return x;
        }
        let i = p.partition_point(|&(from, _)| from <= x);
        if i == 0 {
            let (from, to) = p[0];
            return x + (to - from);
        }
        if i == p.len() {
            let (from, to) = p[i - 1];
            return x + (to - from);
        }
        let ((x0, y0), (x1, y1)) = (p[i - 1], p[i]);
        if (x1 - x0).abs() < 1e-9 { y1 } else { y0 + (x - x0) * (y1 - y0) / (x1 - x0) }
    }
}

/// `path`, in device px with its curves intact, with its thin stems fitted; None when it has
/// none. The caller flattens the result.
///
/// `flat` is the same path flattened: the winding test needs the curves, or a point above a
/// stem's straight side but inside its curve would read as outside the ink.
pub(crate) fn hint(path: &[Cmd], flat: &[Cmd], ppem: f64) -> Option<Path> {
    let hint = plan(path, flat, ppem)?;
    Some(path.iter().map(|c| c.map(|v| [hint.x(v[0]), v[1]])).collect())
}

/// The x map the stage would apply to `path` (and `flat`, its flattened form) at `ppem`, or
/// None when it has no thin stem.
fn plan(path: &[Cmd], flat: &[Cmd], ppem: f64) -> Option<StemHint> {
    if !ppem.is_finite() || !(MIN_PPEM..=MAX_PPEM).contains(&ppem) {
        return None;
    }
    let sides = sides(path);
    let mut stems: Vec<Stem> = Vec::new();
    let mut i = 0;
    while i + 1 < sides.len() {
        if let Some(stem) = stem(flat, &sides[i], &sides[i + 1]) {
            stems.push(stem);
            i += 2;
        } else {
            i += 1;
        }
    }
    let mut points: Vec<(f64, f64)> = Vec::new();
    for stem in stems {
        // Keep the map monotone: skip a stem whose fitted sides would cross the one before.
        if points.last().is_some_and(|&(_, last)| stem.xl2 <= last) {
            continue;
        }
        points.push((stem.xl, stem.xl2));
        points.push((stem.xr, stem.xr2));
    }
    (!points.is_empty()).then_some(StemHint { points })
}

/// The filled stem `a`..`b` is, when the sides are consecutive, close enough and overlap.
/// `flat` supplies the ink test (see `hint`).
fn stem(flat: &[Cmd], a: &Side, b: &Side) -> Option<Stem> {
    let w = b.x - a.x;
    if !(MIN_W..=MAX_W).contains(&w) {
        return None;
    }
    let (lo, hi) = (a.lo.max(b.lo), a.hi.min(b.hi));
    let overlap = hi - lo;
    if overlap < (a.hi - a.lo).min(b.hi - b.lo) * 0.6 {
        return None;
    }
    let mid = (a.x + b.x) * 0.5;
    for f in [0.25, 0.5, 0.75] {
        if !inside(flat, mid, lo + overlap * f) {
            return None;
        }
    }
    let target = w.max(1.0 + DARKEN);
    let core = (mid - 0.5).round();
    let grow = (target - 1.0) * 0.5;
    Some(Stem { xl: a.x, xr: b.x, xl2: core - grow, xr2: core + 1.0 + grow })
}

/// The near-vertical sides of `path`, clustered by x and left to right.
fn sides(path: &[Cmd]) -> Vec<Side> {
    let mut edges: Vec<Side> = Vec::new();
    let (mut cur, mut first) = ([0.0; 2], [0.0; 2]);
    let mut push = |a: Point, b: Point| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let (dx, dy) = (dx.abs(), dy.abs());
        if dy < MIN_EDGE_DY || dx > dy * MAX_SLOPE {
            return;
        }
        edges.push(Side { x: (a[0] + b[0]) * 0.5, lo: a[1].min(b[1]), hi: a[1].max(b[1]), len: dy });
    };
    for c in path {
        match *c {
            Cmd::Move(p) => {
                cur = p;
                first = p;
            }
            Cmd::Line(p) => {
                push(cur, p);
                cur = p;
            }
            Cmd::Close => {
                push(cur, first);
                cur = first;
            }
            // The stage runs before flattening: a curve is not a side, but the line after it starts
            // at the curve's end. Skipping the endpoint would read that line as a diagonal across
            // the curve.
            _ => {
                if let Some(p) = c.end() {
                    cur = p;
                }
            }
        }
    }
    edges.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut out: Vec<Side> = Vec::new();
    for e in edges {
        if let Some(last) = out.last_mut() && (e.x - last.x).abs() <= EDGE_X {
            let len = last.len + e.len;
            last.x = (last.x * last.len + e.x * e.len) / len;
            last.lo = last.lo.min(e.lo);
            last.hi = last.hi.max(e.hi);
            last.len = len;
        } else {
            out.push(e);
        }
    }
    // A side that is mostly gaps (two aligned terminals, a curve broken by a junction) is not
    // a stroke edge.
    out.retain(|s| s.hi - s.lo >= MIN_SPAN && s.len >= MIN_SPAN * 0.75);
    out
}

/// Whether `(x, y)` is inside `path`, by the nonzero winding rule (holes wind against their
/// contour and cancel).
fn inside(path: &[Cmd], x: f64, y: f64) -> bool {
    let mut winding = 0i32;
    let (mut cur, mut first) = ([0.0; 2], [0.0; 2]);
    let mut cross = |a: Point, b: Point| {
        if (a[1] <= y) == (b[1] <= y) {
            return;
        }
        let t = (y - a[1]) / (b[1] - a[1]);
        if (b[0] - a[0]) * t + a[0] > x {
            winding += if b[1] > a[1] { 1 } else { -1 };
        }
    };
    for c in path {
        match *c {
            Cmd::Move(p) => {
                cur = p;
                first = p;
            }
            Cmd::Line(p) => {
                cross(cur, p);
                cur = p;
            }
            Cmd::Close => {
                cross(cur, first);
                cur = first;
            }
            _ => {
                if let Some(p) = c.end() {
                    cur = p;
                }
            }
        }
    }
    winding != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::flatten;
    use swash::FontRef;
    use swash::scale::ScaleContext;

    const INTER: &[u8] = include_bytes!("../../../assets/Inter-Regular.ttf");

    /// A clockwise rectangle: its left side runs up, its right side down.
    fn rect(x0: f64, x1: f64, y0: f64, y1: f64) -> Path {
        vec![Cmd::Move([x0, y0]), Cmd::Line([x0, y1]), Cmd::Line([x1, y1]), Cmd::Line([x1, y0]), Cmd::Close]
    }

    /// `rect` with a counter-clockwise hole, so the nonzero rule leaves it empty.
    fn ring(x0: f64, x1: f64, hx0: f64, hx1: f64, y0: f64, y1: f64) -> Path {
        let mut path = rect(x0, x1, y0, y1);
        path.extend([Cmd::Move([hx0, y0]), Cmd::Line([hx1, y0]), Cmd::Line([hx1, y1]), Cmd::Line([hx0, y1]), Cmd::Close]);
        path
    }

    /// `path` planned the way `prepare_outline` plans it: sides from the curves, ink from the
    /// flattened path.
    fn planned(path: &Path, ppem: f64) -> Option<StemHint> {
        plan(path, &flatten(path), ppem)
    }

    /// `glyph`'s outline at `ppem`, moved `phase` device px right as placement does.
    fn outline(glyph: char, ppem: f64, phase: f64) -> Path {
        let font = FontRef::from_index(INTER, 0).expect("Inter");
        let mut cx = ScaleContext::new();
        let id = font.charmap().map(glyph);
        let path = super::super::design_outline(&mut cx, font, &[], id, ppem).expect("an outline");
        path.into_iter().map(|c| c.map(|v| [v[0] + phase, v[1]])).collect()
    }

    #[test]
    fn a_thin_stem_lands_on_one_pixel_column() {
        // 0.9 px wide, centred at 3.8: the core is column 3 and the 1/8 px growth is even.
        let h = planned(&rect(3.35, 4.25, 0.0, 8.0), 13.0).expect("a thin stem");
        let (left, right) = (h.x(3.35), h.x(4.25));
        assert!((left - 2.9375).abs() < 1e-9, "{left}");
        assert!((right - 4.0625).abs() < 1e-9, "{right}");
        assert!((right - left - 1.125).abs() < 1e-9, "weight kept and raised by 1/8 px");
        // The whole glyph keeps its shape outside the stem: slope 1, same shift.
        assert!((h.x(1.0) - (1.0 + left - 3.35)).abs() < 1e-9);
        assert!((h.x(9.0) - (9.0 + right - 4.25)).abs() < 1e-9);
    }

    #[test]
    fn the_hole_between_two_edges_is_not_a_stem() {
        // A 0.9 px counter inside a 6 px ring: the two inner sides are not filled ink.
        assert!(planned(&ring(1.0, 7.0, 3.35, 4.25, 0.0, 8.0), 13.0).is_none());
    }

    #[test]
    fn the_map_is_monotone_and_moves_points_by_at_most_half_a_pixel() {
        let mut path = rect(3.35, 4.25, 0.0, 8.0);
        path.extend(rect(6.35, 7.25, 0.0, 8.0));
        let h = planned(&path, 13.0).expect("two stems");
        let mut last = f64::NEG_INFINITY;
        for i in -200..=1000 {
            let x = i as f64 * 0.01;
            let y = h.x(x);
            assert!(y > last, "not monotone at {x}: {y} after {last}");
            assert!((y - x).abs() <= 0.5, "{x} moved to {y}");
            last = y;
        }
    }

    #[test]
    fn only_small_sizes_are_fitted() {
        let stem = rect(3.35, 4.25, 0.0, 8.0);
        for ppem in [6.0, 6.99, 18.01, 32.0, f64::NAN, f64::INFINITY] {
            assert!(planned(&stem, ppem).is_none(), "{ppem} ppem");
        }
        for ppem in [7.0, 11.0, 13.0, 14.0, 18.0] {
            assert!(planned(&stem, ppem).is_some(), "{ppem} ppem");
        }
    }

    #[test]
    fn bold_stems_are_left_alone() {
        // 1.7 px is what Inter Bold and Segoe UI Bold draw at these sizes.
        assert!(planned(&rect(3.0, 4.7, 0.0, 8.0), 13.0).is_none());
        // ... and so is a hairline the growth would double.
        assert!(planned(&rect(3.0, 3.6, 0.0, 8.0), 13.0).is_none());
    }

    #[test]
    fn diagonals_are_left_alone() {
        for glyph in ['v', 'x', 'w', 'A'] {
            for ppem in [11.0, 13.0] {
                assert!(planned(&outline(glyph, ppem, 0.35), ppem).is_none(), "{glyph} at {ppem}");
            }
        }
    }

    /// Every stem of a curved glyph is fitted, not just the first: the curve between two stems
    /// is not a stem side, and a flattened piece of it must not break the pairing.
    #[test]
    fn every_stem_of_a_curved_glyph_is_fitted() {
        for (glyph, stems) in [('H', 2), ('m', 3)] {
            for ppem in [11.0, 12.0, 13.0, 14.0] {
                let path = outline(glyph, ppem, 0.35);
                let h = planned(&path, ppem).unwrap_or_else(|| panic!("no stems for {glyph} at {ppem}"));
                assert_eq!(h.points.len(), stems * 2, "{glyph} at {ppem} px: {:?}", h.points);
            }
        }
    }

    #[test]
    fn inter_stems_are_found_at_every_ui_size_and_phase() {
        for ppem in [11.0, 12.0, 13.0, 14.0] {
            for phase in [0.0, 0.1, 0.25, 0.5, 0.75, 0.9] {
                let path = outline('I', ppem, phase);
                let h = planned(&path, ppem).unwrap_or_else(|| panic!("no stem for I at {ppem} px, phase {phase}"));
                let (left, right) = (h.points[0], h.points[1]);
                // The stem is centred on a pixel: its core column is whole, and the sides are
                // the same distance from that column's boundaries as the weight demands.
                let centre = (left.1 + right.1) * 0.5;
                assert!((centre - (centre - 0.5).round() - 0.5).abs() < 1e-9, "I at {ppem} px, phase {phase}: centre {centre}");
                let width = right.1 - left.1;
                assert!((width - (right.0 - left.0).max(1.125)).abs() < 1e-9, "I at {ppem} px: width {width}");
            }
        }
    }
}
