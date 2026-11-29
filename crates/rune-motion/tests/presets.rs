//! The named presets: what each one means, how long it takes, and that it does what it says.

use rune_motion::prelude::*;
use rune_motion::{Preset, Prop, PropClass, REDUCED_FADE, presets};

fn step(spring: Spring, samples: usize) -> Vec<f32> {
    (0..=samples).map(|i| spring.sample(0.0, 0.0, 1.0, i as f32 / 200.0).0).collect()
}

#[test]
fn the_seven_presets_have_stable_names_and_lookup_by_name() {
    let names: Vec<&str> = presets::ALL.iter().map(|p| p.name).collect();
    assert_eq!(names, ["instant", "fast", "normal", "slow", "gentle", "snappy", "bouncy"]);
    for p in presets::ALL {
        assert_eq!(Preset::by_name(p.name), Some(*p), "{}", p.name);
    }
    assert_eq!(Preset::by_name("wobbly"), None);
}

#[test]
fn each_preset_carries_the_duration_and_curve_its_name_promises() {
    let expected = [
        (presets::INSTANT, 0.0, None),
        (presets::FAST, 0.25, Some(Spring::new(0.25, 0.0))),
        (presets::NORMAL, 0.30, Some(Spring::new(0.30, 0.0))),
        (presets::SLOW, 0.85, Some(Spring::new(0.85, 0.0))),
        (presets::GENTLE, 0.50, Some(Spring::new(0.50, -0.3))),
        (presets::SNAPPY, 0.30, Some(Spring::snappy(0.3, 0.0))),
        (presets::BOUNCY, 0.50, Some(Spring::BOUNCY)),
    ];
    for (preset, duration, spring) in expected {
        assert_eq!(preset.duration(), duration, "{}", preset.name);
        assert_eq!(preset.spring(), spring, "{}", preset.name);
        if let Some(s) = spring {
            assert_eq!(preset.curve, Curve::Spring(s));
            assert_eq!(preset.duration(), s.duration, "logical duration is the spring's");
        } else {
            assert_eq!(preset.curve, Curve::Instant);
        }
    }
    // The shared tokens and SwiftUI's named springs are the numbers, not new inventions.
    assert_eq!(presets::FAST.curve, Curve::Spring(motion::SNAP));
    assert_eq!(presets::NORMAL.curve, Curve::Spring(motion::SETTLE));
    assert_eq!(presets::SLOW.curve, Curve::Spring(motion::DRIFT));
}

#[test]
fn a_preset_lands_within_twice_its_named_duration() {
    for p in presets::ALL {
        let Some(s) = p.spring() else {
            continue;
        };
        let x = s.sample(0.0, 0.0, 1.0, 2.0 * p.duration()).0;
        assert!((x - 1.0).abs() < 0.01, "{} at 2x its duration: {x}", p.name);
    }
}

#[test]
fn only_the_bouncy_presets_overshoot_and_gentle_never_does() {
    let peak = |p: Preset| p.spring().map_or(0.0, |s| step(s, 400).into_iter().fold(0.0f32, f32::max));
    for p in [presets::FAST, presets::NORMAL, presets::SLOW, presets::GENTLE] {
        let Some(spring) = p.spring() else { panic!("{} should be a spring", p.name) };
        let mut prev = 0.0;
        for x in step(spring, 400) {
            assert!(x >= prev - 1e-6, "{} went backwards: {prev} -> {x}", p.name);
            assert!(x <= 1.0 + 1e-6, "{} overshot at bounce {}: {x}", p.name, spring.bounce);
            prev = x;
        }
    }
    assert!(peak(presets::SNAPPY) > 1.0, "snappy has bounce 0.15");
    assert!(peak(presets::BOUNCY) > peak(presets::SNAPPY), "bouncy out-bounces snappy");
}

#[test]
fn presets_are_accepted_directly_by_animate_and_the_store_moves_on_them() {
    const Y: Prop<f32> = Prop::custom(64, PropClass::Spatial);
    let mut store = AnimationStore::new();
    let node = NodeId(1);
    store.set(node, Y, 0.0);
    store.animate(node, Y, 100.0, presets::NORMAL);
    store.tick_at(0.05);
    let Some(mid) = store.get(node, Y) else { panic!("value") };
    assert!(mid > 0.0 && mid < 100.0, "{mid}");
    store.tick_at(2.0);
    assert_eq!(store.get(node, Y), Some(100.0));

    store.set(node, Y, 0.0);
    store.animate(node, Y, 100.0, presets::INSTANT);
    store.tick_at(3.0);
    assert_eq!(store.get(node, Y), Some(100.0), "instant lands in the frame it starts");
}

#[test]
fn reduce_motion_maps_every_preset_by_property_class() {
    for p in presets::ALL {
        assert_eq!(p.reduced(PropClass::Spatial), Curve::Instant, "{} travel lands", p.name);
        assert_eq!(p.reduced(PropClass::Scale), Curve::Instant, "{} scale lands", p.name);
        assert_eq!(p.reduced(PropClass::Blur), Curve::Instant, "{} blur lands", p.name);
        let fade = p.reduced(PropClass::Opacity);
        if p.curve == Curve::Instant {
            assert_eq!(fade, Curve::Instant);
        } else {
            assert_eq!(fade, REDUCED_FADE, "{} fades", p.name);
        }
        assert_eq!(p.reduced(PropClass::Gesture), p.curve, "{} gestures are untouched", p.name);
    }
}
