//! Exact CPU port of `clip.wgsl` plus the fast paths that matter on old CPUs.

use half::f16;

/// Infinite clip rectangle: no clipping at all.
pub const NO_CLIP: [f32; 4] = [-1e6, -1e6, 1e6, 1e6];

#[allow(clippy::excessive_precision)]
const CONTINUOUS_K: f32 = 1.52866483;
const FRAC_4_PI: f32 = 4.0 / core::f32::consts::PI;

#[inline]
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// Apple's continuous corner. Negative radii select this curve.
pub fn sd_continuous(p: [f32; 2], half: [f32; 2], r: f32) -> f32 {
    let e = CONTINUOUS_K * r;
    let q = [half[0] - p[0].abs(), half[1] - p[1].abs()];
    let v = [e - q[0], e - q[1]];
    if v[0] <= 0.0 || v[1] <= 0.0 {
        return (-q[0]).max(-q[1]);
    }
    let u = v[1].atan2(v[0]) * FRAC_4_PI - 1.0;
    let u2 = u * u;
    #[allow(clippy::excessive_precision)]
    let g = 1.14602295 + u2 * (-0.37573161 + u2 * (0.30796609 - 0.07724354 * u2));
    v[0].hypot(v[1]) - e * g
}

/// Signed distance to a rounded rectangle with four signed corner radii.
/// `radii`: top-left, top-right, bottom-right, bottom-left. Negative is continuous.
#[inline]
pub fn sd_rounded(p: [f32; 2], half: [f32; 2], radii: [f32; 4]) -> f32 {
    let r = if p[0] > 0.0 {
        if p[1] > 0.0 { radii[2] } else { radii[1] }
    } else if p[1] > 0.0 {
        radii[3]
    } else {
        radii[0]
    };
    if r < 0.0 {
        return sd_continuous(p, half, (-r).min(half[0].min(half[1])));
    }
    let r = r.min(half[0].min(half[1]));
    let qx = p[0].abs() - half[0] + r;
    let qy = p[1].abs() - half[1] + r;
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    qx.max(qy).min(0.0) + ax.hypot(ay) - r
}

/// Coverage `d` in from a soft edge. Zero fade is a hard antialiased edge.
#[inline]
pub fn ramp(d: f32, fade: f32) -> f32 {
    if fade == 0.0 {
        return clamp01(d + 0.5);
    }
    let x = clamp01(d / fade.abs());
    if fade < 0.0 {
        x
    } else {
        x * x * (3.0 - 2.0 * x)
    }
}

/// Decode packed per-corner radii: exact f32, tagged 7-bit mixed, or zeros.
#[inline]
pub fn unpack_clip_radii(w: u32) -> [f32; 4] {
    if w == 0 {
        return [0.0; 4];
    }
    if (w & 0x6000_0000) != 0x6000_0000 {
        return [f32::from_bits(w); 4];
    }
    let step = if (w & 0x1000_0000) != 0 { 2.0 } else { 0.5 };
    let sgn = if (w & 0x8000_0000) != 0 { -1.0 } else { 1.0 };
    [
        (w & 0x7f) as f32,
        ((w >> 7) & 0x7f) as f32,
        ((w >> 14) & 0x7f) as f32,
        ((w >> 21) & 0x7f) as f32,
    ]
    .map(|r| r * step * sgn)
}

/// Decode the four half-float fade widths and the four u8 origin offsets.
#[inline]
pub fn unpack_fade(packed: [u32; 4]) -> ([f32; 4], [f32; 4]) {
    let widths = [
        f16::from_bits(packed[0] as u16).to_f32(),
        f16::from_bits((packed[0] >> 16) as u16).to_f32(),
        f16::from_bits(packed[1] as u16).to_f32(),
        f16::from_bits((packed[1] >> 16) as u16).to_f32(),
    ];
    let offsets = [
        (packed[2] & 0xff) as f32 / 255.0,
        ((packed[2] >> 8) & 0xff) as f32 / 255.0,
        ((packed[2] >> 16) & 0xff) as f32 / 255.0,
        ((packed[2] >> 24) & 0xff) as f32 / 255.0,
    ];
    (widths, offsets)
}

/// Coverage at a window device-pixel position, exactly as `clip.wgsl`.
pub fn clip_alpha(p: [f32; 2], c: [f32; 4], packed: [u32; 4]) -> f32 {
    // Fast path: no clip, no fade. Nearly every unclipped primitive takes this.
    if c == NO_CLIP && packed == [0; 4] {
        return 1.0;
    }
    let hard = [p[0] - c[0], p[1] - c[1], c[2] - p[0], c[3] - p[1]];

    // Fast path: hard rectangular clip. The four smoothstep ramps collapse to one min.
    if packed[0] == 0 && packed[1] == 0 && packed[2] == 0 && packed[3] == 0 {
        return clamp01(hard[0].min(hard[1]).min(hard[2]).min(hard[3]) + 0.5);
    }

    // With only a rounded radius and no soft edges the rectangle is hard.
    let (widths, offsets) = unpack_fade(packed);
    let mut alpha = 1.0;
    for edge in 0..4 {
        let d = hard[edge];
        let w = widths[edge];
        let mut a = ramp(d, w);
        if offsets[edge] >= 1.0 {
            a = ramp(d, 0.0);
        } else if offsets[edge] > 0.0 {
            a = a.min(ramp(d + offsets[edge] * w.abs(), w));
        }
        alpha *= a;
        if alpha <= 0.0 {
            return 0.0;
        }
    }
    if packed[3] != 0 {
        let half = [(c[2] - c[0]) * 0.5, (c[3] - c[1]) * 0.5];
        let q = [p[0] - c[0] - half[0], p[1] - c[1] - half[1]];
        alpha *= clamp01(0.5 - sd_rounded(q, half, unpack_clip_radii(packed[3])));
    }
    alpha
}

/// A conservative device-pixel bounding box for a clip, including its fade.
///
/// A soft edge adds at most half a pixel of coverage past the hard edge, so one
/// pixel of slack is enough for culling.
#[inline]
pub fn clip_bounds(c: [f32; 4]) -> [f32; 4] {
    [c[0] - 1.0, c[1] - 1.0, c[2] + 1.0, c[3] + 1.0]
}

/// Integer device-pixel bounds of a plain rectangular clip.
///
/// Returns `Some([x0, y0, x1, y1])` covering every pixel that can receive
/// coverage from the clip: rounded outward with one pixel of slack, exactly like
/// [`clip_bounds`] but already integral, so a caller can clamp a rectangle
/// without going through `f32`. A rounded corner or a soft edge lives inside the
/// hard rectangle, so the same bounds stay conservative for those.
///
/// Returns `None` when there is nothing to clamp: [`NO_CLIP`], an empty or
/// inverted rectangle, or a non-finite edge.
#[inline]
pub(crate) fn rect_clip_bounds(c: [f32; 4]) -> Option<[i32; 4]> {
    if c == NO_CLIP {
        return None;
    }
    if !c.iter().all(|v| v.is_finite()) {
        return None;
    }
    if c[2] <= c[0] || c[3] <= c[1] {
        return None;
    }
    Some([
        i32::saturating_sub(c[0].floor() as i32, 1),
        i32::saturating_sub(c[1].floor() as i32, 1),
        i32::saturating_add(c[2].ceil() as i32, 1),
        i32::saturating_add(c[3].ceil() as i32, 1),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use half::f16;

    #[test]
    fn ramp_matches_shader_at_key_points() {
        assert_eq!(ramp(0.0, 0.0), 0.5);
        assert_eq!(ramp(4.0, -16.0), 0.25);
        assert_eq!(ramp(16.0, -16.0), 1.0);
        assert!((ramp(4.0, 16.0) - 0.15625).abs() < 1e-6);
        assert!((ramp(8.0, 16.0) - ramp(8.0, -16.0)).abs() < 1e-6);
    }

    #[test]
    fn rounded_signed_distance_hits_the_edge() {
        let h = [20.0, 10.0];
        assert!((sd_rounded([20.0, 0.0], h, [4.0; 4])).abs() < 1e-5);
        assert!((sd_rounded([24.0, 0.0], h, [4.0; 4]) - 4.0).abs() < 1e-5);
        assert!((sd_rounded([0.0, 0.0], h, [0.0; 4]) + 10.0).abs() < 1e-5);
        assert!(sd_continuous([19.0, 0.0], h, 4.0) < 0.0);
    }

    #[test]
    fn packed_radii_decode() {
        assert_eq!(unpack_clip_radii(0), [0.0; 4]);
        let bits = f32::to_bits(7.5);
        assert_eq!(unpack_clip_radii(bits), [7.5; 4]);
        let mixed = 0x6000_0000 | (4 << 7) | (8 << 14);
        let r = unpack_clip_radii(mixed);
        assert_eq!(r, [0.0, 2.0, 4.0, 0.0]);
        let cont = 0xe000_0000 | (8 << 7);
        assert_eq!(unpack_clip_radii(cont)[1], -4.0);
    }

    #[test]
    fn clip_fast_paths_and_actual_fade() {
        let clip = [0.0, 0.0, 100.0, 100.0];
        assert_eq!(clip_alpha([50.0, 50.0], NO_CLIP, [0; 4]), 1.0);
        assert_eq!(clip_alpha([10.0, 10.0], clip, [0; 4]), 1.0);
        assert_eq!(clip_alpha([-1.0, 10.0], clip, [0; 4]), 0.0);
        assert_eq!(clip_alpha([0.0, 10.0], clip, [0; 4]), 0.5);
        // Eight-pixel smoothstep at the left edge: a quarter in gives 0.15625.
        let fade = [f16::from_f32(8.0).to_bits() as u32, 0, 0, 0];
        let a = clip_alpha([2.0, 50.0], clip, fade);
        assert!((a - 0.15625).abs() < 1e-3, "{a}");
        // Negative fade ramps linearly.
        let fade = [f16::from_f32(-8.0).to_bits() as u32, 0, 0, 0];
        assert!((clip_alpha([2.0, 50.0], clip, fade) - 0.25).abs() < 1e-3);
    }

    #[test]
    fn rect_clip_bounds_rejects_what_it_cannot_clamp() {
        assert_eq!(rect_clip_bounds(NO_CLIP), None);
        assert_eq!(rect_clip_bounds([10.0, 10.0, 10.0, 10.0]), None);
        assert_eq!(rect_clip_bounds([20.0, 0.0, 4.0, 10.0]), None);
        assert_eq!(rect_clip_bounds([f32::NAN, 0.0, 10.0, 10.0]), None);
        assert_eq!(rect_clip_bounds([0.0, 0.0, f32::INFINITY, 10.0]), None);
    }

    #[test]
    fn rect_clip_bounds_rounds_outward_past_clip_bounds() {
        let c = [8.5, 8.25, 40.5, 39.75];
        assert_eq!(rect_clip_bounds(c), Some([7, 7, 42, 41]));
        let float = clip_bounds(c);
        let int = rect_clip_bounds(c).unwrap();
        assert!((int[0] as f32) <= float[0], "{int:?} {float:?}");
        assert!((int[1] as f32) <= float[1]);
        assert!((int[2] as f32) >= float[2]);
        assert!((int[3] as f32) >= float[3]);
        // Integral edges keep exactly the same one-pixel slack.
        assert_eq!(rect_clip_bounds([8.0, 8.0, 40.0, 40.0]), Some([7, 7, 41, 41]));
    }

    #[test]
    fn hard_clip_edges_are_proportional_at_fractional_coordinates() {
        // A hard window edge at a fractional coordinate gives the pixel it cuts
        // exactly the length of that pixel inside the window.
        let full = [0.0, 0.0, 100.0, 100.0];
        for (edge, x, want) in [(10.25f32, 10.5f32, 0.75f32), (10.75, 10.5, 0.25)] {
            let clip = [edge, full[1], full[2], full[3]];
            let got = clip_alpha([x, 50.0], clip, [0; 4]);
            assert!((got - want).abs() < 1e-6, "left edge {edge} at x={x}: {got}");
            assert_eq!(clip_alpha([x - 1.0, 50.0], clip, [0; 4]), 0.0);
            assert_eq!(clip_alpha([x + 1.0, 50.0], clip, [0; 4]), 1.0);
        }
        for (edge, x, want) in [(30.25f32, 30.5f32, 0.25f32), (30.75, 30.5, 0.75)] {
            let clip = [full[0], full[1], edge, full[3]];
            let got = clip_alpha([x, 50.0], clip, [0; 4]);
            assert!((got - want).abs() < 1e-6, "right edge {edge} at x={x}: {got}");
            assert_eq!(clip_alpha([x + 1.0, 50.0], clip, [0; 4]), 0.0);
            assert_eq!(clip_alpha([x - 1.0, 50.0], clip, [0; 4]), 1.0);
        }
        // The same ramp on the vertical edges.
        for (edge, y, want) in [(10.25f32, 10.5f32, 0.75f32), (10.75, 10.5, 0.25)] {
            let clip = [full[0], edge, full[2], full[3]];
            let got = clip_alpha([50.0, y], clip, [0; 4]);
            assert!((got - want).abs() < 1e-6, "top edge {edge} at y={y}: {got}");
        }
    }

    #[test]
    fn rounded_clip_and_unpack() {
        let clip = [0.0, 0.0, 100.0, 100.0];
        let radii = f32::to_bits(10.0);
        let a = clip_alpha([3.0, 3.0], clip, [0, 0, 0, radii]);
        assert!(a > 0.0 && a < 1.0, "{a}");
        let (w, o) = unpack_fade([f16::from_f32(4.0).to_bits() as u32, 0, 0, 0]);
        assert_eq!(w[0], 4.0);
        assert_eq!(o, [0.0; 4]);
    }
}
