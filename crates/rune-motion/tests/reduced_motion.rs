//! Reduce Motion: the setting must land motion on its final state, never leave it travelling.

use rune_motion::prelude::*;
use rune_motion::{MotionEvent, Phase, Prop, PropClass, presets};

const X: Prop<f32> = Prop::custom(64, PropClass::Spatial);

#[test]
fn turning_reduced_motion_on_lands_running_work_in_the_same_frame() {
    let mut s = AnimationStore::new();
    let n = NodeId(1);
    s.set(n, prop::OFFSET, Vec2::ZERO);
    s.set(n, X, 0.0);
    s.set(n, prop::OPACITY, 0.0);
    s.animate(n, prop::OFFSET, Vec2::new(100.0, 0.0), motion::DRIFT);
    s.animate(n, prop::OPACITY, 1.0, motion::DRIFT);
    s.animate(n, X, 50.0, motion::DRIFT.delay(0.4));
    s.tick_at(0.1);
    let Some(offset) = s.get(n, prop::OFFSET) else { panic!("offset track") };
    assert!(offset.x > 0.0, "travel is in flight");
    assert_eq!(s.get(n, X), Some(0.0), "the delayed spring hasn't started");
    assert!(s.running());
    assert!(s.events().is_empty());

    s.set_reduced_motion(true);
    s.tick_at(0.1);
    assert_eq!(s.get(n, prop::OFFSET), Some(Vec2::new(100.0, 0.0)), "travel lands at its target");
    assert_eq!(s.get(n, prop::OPACITY), Some(1.0), "the fade lands too when it was already running");
    assert_eq!(s.get(n, X), Some(50.0), "a delayed target is applied, not dropped");
    assert!(!s.running());
    assert!(!s.is_animating(n, prop::OFFSET));
    let settled = s.events().iter().filter(|e| matches!(e, MotionEvent::Settled { .. })).count();
    assert_eq!(settled, 3, "every landed track reports Settled: {:?}", s.events());
}

#[test]
fn landing_on_reduced_motion_completes_a_running_token_as_finished() {
    let mut s = AnimationStore::new();
    let n = NodeId(1);
    s.set(n, X, 0.0);
    s.animate(n, X, 10.0, motion::DRIFT.completion(7));
    s.tick_at(0.05);
    s.set_reduced_motion(true);
    s.tick_at(0.05);
    assert!(
        s.events().iter().any(|e| matches!(
            e,
            MotionEvent::Completed { token: 7, node, finished: true, .. } if *node == n
        )),
        "landing is a completion, not a cancellation: {:?}",
        s.events()
    );
}

#[test]
fn turning_reduced_motion_off_restores_spring_motion() {
    let mut s = AnimationStore::new();
    let n = NodeId(1);
    s.set_reduced_motion(true);
    s.set(n, prop::OFFSET, Vec2::ZERO);
    s.animate(n, prop::OFFSET, Vec2::new(100.0, 0.0), motion::GLIDE);
    s.tick_at(0.0);
    assert_eq!(s.get(n, prop::OFFSET), Some(Vec2::new(100.0, 0.0)), "reduced: lands at once");

    s.set_reduced_motion(false);
    s.set(n, prop::OFFSET, Vec2::ZERO);
    s.animate(n, prop::OFFSET, Vec2::new(100.0, 0.0), motion::GLIDE);
    s.tick_at(0.08);
    let Some(mid) = s.get(n, prop::OFFSET) else { panic!("offset track") };
    assert!(mid.x > 0.0 && mid.x < 100.0, "reduced off: a real spring again: {mid:?}");
}

#[test]
fn a_live_scene_lands_its_presence_when_reduced_motion_turns_on() {
    let mut s = Scene::new();
    s.insert(NodeId(1), NodeSpec::new(Rect::new(0.0, 0.0, 10.0, 10.0)), Mount::Initial);
    s.frame_at(0.0);
    let id = NodeId(2);
    s.insert(id, NodeSpec::new(Rect::new(0.0, 0.0, 100.0, 40.0)), Mount::Animated);
    s.frame_at(0.0);
    let Some(entering) = s.presented(id) else { panic!("the entering node is presented") };
    assert_eq!(entering.phase, Phase::Entering);
    assert!(entering.opacity < 1.0, "it is mid-entrance");

    s.set_reduced_motion(true);
    let animating = s.frame_at(0.0).animating;
    let Some(landed) = s.presented(id) else { panic!("still presented") };
    assert_eq!(landed.phase, Phase::Present, "the entrance finished");
    assert_eq!(landed.opacity, 1.0);
    assert!(!animating, "nothing is left animating");
}

#[test]
fn an_animated_value_in_reduced_motion_lands_new_targets_in_the_same_frame() {
    let mut a = Animated::new(Vec2::ZERO);
    a.animate_to(Vec2::new(100.0, 0.0), motion::GLIDE, 0.0);
    assert_spring_is_in_flight(&a);
    a.set_reduced_motion(true);
    assert!(a.is_reduced_motion());
    assert_eq!(a.sample(0.0), Vec2::new(100.0, 0.0), "the running travel collapsed to its target");
    assert_eq!(a.velocity(0.0), Vec2::ZERO);

    a.animate_to(Vec2::new(-40.0, 5.0), motion::GLIDE, 0.5);
    assert_eq!(a.sample(0.5), Vec2::new(-40.0, 5.0), "a new target lands at once");
    assert_eq!(a.velocity(0.5), Vec2::ZERO);
    assert!(a.is_settled(0.5));

    a.set_reduced_motion(false);
    a.animate_to(Vec2::ZERO, motion::GLIDE, 0.5);
    let mid = a.sample(0.6);
    assert!(mid.x > -40.0 && mid.x < 0.0, "reduced off: it springs again: {mid:?}");
}

fn assert_spring_is_in_flight(a: &Animated<Vec2>) {
    let mid = a.sample(0.05);
    assert!(mid.x > 0.0 && mid.x < 100.0, "the spring is in flight: {mid:?}");
}

#[test]
fn presets_follow_reduced_motion_through_the_store() {
    let mut s = AnimationStore::new();
    let n = NodeId(1);
    s.set_reduced_motion(true);
    s.set(n, X, 0.0);
    s.set(n, prop::OPACITY, 0.0);
    s.animate(n, X, 1.0, presets::BOUNCY);
    s.animate(n, prop::OPACITY, 1.0, presets::BOUNCY);
    s.tick_at(0.0);
    assert_eq!(s.get(n, X), Some(1.0), "spatial: the target in the frame it starts");
    let Some(o) = s.get(n, prop::OPACITY) else { panic!("opacity track") };
    assert!(o < 0.2, "opacity: the short fade, not a jump: {o}");
    s.tick_at(0.18);
    assert_eq!(s.get(n, prop::OPACITY), Some(1.0));
}
