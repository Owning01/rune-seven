//! Named motion presets an app can use without inventing numbers.
//!
//! A preset is a name plus the [`Curve`] that goes with it: springs carry their perceptual
//! duration, [`Curve::Instant`] carries none. Pick by what the motion is *for*, not by how long
//! it should take; the numbers behind each name were tuned together with the shared tokens in
//! [`crate::tokens`] and SwiftUI's named springs.
//!
//! | preset | curve | duration | use it for |
//! |---|---|---|---|
//! | `instant` | `Curve::Instant` | 0 s | Feedback that must not lag the hand: a pointer-tracked row, a value that already moved. |
//! | `fast` | spring 0.25 s, bounce 0 | 250 ms | Small controls answering a click: indicators, checkbox marks, a width that leads. |
//! | `normal` | spring 0.30 s, bounce 0 | 300 ms | The default state change. Arrives and stops, no drama. |
//! | `slow` | spring 0.85 s, bounce 0 | 850 ms | Reveals and wipes the eye should follow. Never utility UI. |
//! | `gentle` | spring 0.50 s, bounce −0.3 (overdamped) | 500 ms | Content near the pointer or text that must not vibrate: softest landing, never overshoots. |
//! | `snappy` | spring 0.30 s, bounce 0.15 | 300 ms | A confirmation with a hint of overshoot: toggles, chips, send buttons. |
//! | `bouncy` | spring 0.50 s, bounce 0.30 | 500 ms | One-off, playful moments: empty states, stickers, a success pop. Never dense UI. |
//!
//! The duration listed is the *logical* duration ([`Curve::logical_duration`]): a spring's
//! perceptual duration, after which choreography cues, not its physical rest. Bounces above 0
//! overshoot the target on purpose; 0 is critically damped; below 0 is overdamped and approaches
//! without ever crossing.
//!
//! ```
//! use rune_motion::prelude::*;
//!
//! let mut store = AnimationStore::new();
//! let node = NodeId(1);
//! store.set(node, prop::OFFSET, Vec2::ZERO);
//! store.animate(node, prop::OFFSET, Vec2::new(0.0, 12.0), presets::FAST);
//! store.tick_at(0.01);
//! assert!(store.get(node, prop::OFFSET).is_some_and(|v| v.y > 0.0));
//! ```

use crate::curve::{Anim, Curve};
use crate::props::PropClass;
use crate::spring::Spring;
use crate::tokens as motion;

/// A named curve: what to animate on, and the name an app or a trace shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    /// The name used by [`ALL`] and [`Preset::by_name`], e.g. `"normal"`.
    pub name: &'static str,
    /// The curve the preset stands for.
    pub curve: Curve,
}

impl Preset {
    pub const fn new(name: &'static str, curve: Curve) -> Preset {
        Preset { name, curve }
    }

    /// Logical duration in seconds: a spring's perceptual duration, a tween's duration, 0 for
    /// [`Curve::Instant`]. This is when the motion reads as done, not when physics stops.
    pub fn duration(self) -> f32 {
        self.curve.logical_duration()
    }

    /// The spring behind this preset, when it is one (`instant` is not).
    pub fn spring(self) -> Option<Spring> {
        match self.curve {
            Curve::Spring(s) => Some(s),
            _ => None,
        }
    }

    /// The curve this preset becomes for a property of `class` under Reduce Motion: travel,
    /// scale, rotation, shape and blur land at once; opacity, colour and presence take the
    /// short crossfade; gestures are left alone. See [`PropClass::reduce`].
    pub fn reduced(self, class: PropClass) -> Curve {
        class.reduce(self.curve)
    }

    /// The preset with this name, or `None`.
    pub fn by_name(name: &str) -> Option<Preset> {
        ALL.iter().copied().find(|p| p.name == name)
    }
}

impl From<Preset> for Curve {
    fn from(p: Preset) -> Curve {
        p.curve
    }
}

impl From<Preset> for Anim {
    fn from(p: Preset) -> Anim {
        Anim::new(p.curve)
    }
}

/// No transition: lands in the frame it starts. For values the user's hand already moved and for
/// state that must never lag input.
pub const INSTANT: Preset = Preset::new("instant", Curve::Instant);
/// Small controls answering a click. The fastest spring that still softens the edge.
pub const FAST: Preset = Preset::new("fast", Curve::Spring(motion::SNAP));
/// The default state change. Bounce 0: arrives monotonically and stops.
pub const NORMAL: Preset = Preset::new("normal", Curve::Spring(motion::SETTLE));
/// Reveals and wipes the eye should follow. Utility UI should not use it.
pub const SLOW: Preset = Preset::new("slow", Curve::Spring(motion::DRIFT));
/// Overdamped: the softest landing, never overshoots. For text and content near the pointer.
pub const GENTLE: Preset = Preset::new("gentle", Curve::Spring(Spring::new(0.5, -0.3)));
/// A confirmation with a small overshoot. SwiftUI's `.snappy`, shortened to 0.3 s.
pub const SNAPPY: Preset = Preset::new("snappy", Curve::Spring(Spring::snappy(0.3, 0.0)));
/// Playful overshoot. SwiftUI's `.bouncy`; keep it to one-off moments.
pub const BOUNCY: Preset = Preset::new("bouncy", Curve::Spring(Spring::BOUNCY));

/// Every preset, in increasing order of energy: names are stable and unique.
pub const ALL: &[Preset] = &[INSTANT, FAST, NORMAL, SLOW, GENTLE, SNAPPY, BOUNCY];
