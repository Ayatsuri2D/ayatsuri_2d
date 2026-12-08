use super::*;
use ayatsuri_format::paramctrl as pc;
use ayatsuri_format::{Curve, CurveTarget, Interp, Key};

fn turn(f: Follow) -> f32 {
    match f {
        Follow::Turn(a) => a,
        other => panic!("not a turn: {other:?}"),
    }
}

fn moved(f: Follow) -> (u8, P2) {
    match f {
        Follow::Move(w, to) => (w, to),
        other => panic!("not a move: {other:?}"),
    }
}

#[test]
fn point_follows_point() {
    let f = follow(Shape::Point([0.0, 0.0]), Shape::Point([3.0, 4.0]), true);
    assert_eq!(moved(f), (0, [3.0, 4.0]));
}

#[test]
fn point_follows_the_line_of_a_direction() {
    let dir = Shape::Dir([0.0, 0.0], [2.0, 0.0]);
    // extended: the nearest point of the whole line, past the end
    let (w, to) = moved(follow(Shape::Point([5.0, 3.0]), dir, true));
    assert_eq!(w, 0);
    assert!(close(to[0], 5.0) && close(to[1], 0.0), "{to:?}");
    // not extended: kept to the segment, so it sticks to the end
    let (_, to) = moved(follow(Shape::Point([5.0, 3.0]), dir, false));
    assert!(close(to[0], 2.0) && close(to[1], 0.0), "{to:?}");
    // and before the start, to the start
    let (_, to) = moved(follow(Shape::Point([-4.0, 1.0]), dir, false));
    assert!(close(to[0], 0.0) && close(to[1], 0.0), "{to:?}");
    // inside the segment both agree
    let (_, a) = moved(follow(Shape::Point([1.0, 1.0]), dir, false));
    let (_, b) = moved(follow(Shape::Point([1.0, 1.0]), dir, true));
    assert_eq!(a, b);
}

#[test]
fn direction_turns_toward_a_point() {
    let me = Shape::Dir([0.0, 0.0], [1.0, 0.0]);
    let a = turn(follow(me, Shape::Point([0.5, 0.5]), true));
    assert!(close(a, core::f32::consts::FRAC_PI_4), "{a}");
    // not extended, a target past the end pulls the end onto it
    assert_eq!(moved(follow(me, Shape::Point([3.0, 1.0]), false)), (1, [3.0, 1.0]));
    // and one before the start pulls the start
    assert_eq!(moved(follow(me, Shape::Point([-2.0, 1.0]), false)), (0, [-2.0, 1.0]));
    // extended, the same targets only turn it
    assert!(turn(follow(me, Shape::Point([3.0, 1.0]), true)) > 0.0);
}

#[test]
fn direction_turns_the_short_way() {
    let me = Shape::Dir([0.0, 0.0], [1.0, 0.0]);
    let (s, c) = 170f32.to_radians().sin_cos();
    let up = turn(follow(me, Shape::Point([c, s]), true));
    assert!(close(up, 170f32.to_radians()), "{}", up.to_degrees());
    // just below the back: down round, never up past 180
    let down = turn(follow(me, Shape::Point([c, -s]), true));
    assert!(close(down, -170f32.to_radians()), "{}", down.to_degrees());
    // a direction already pointing at 350 degrees turns +20 to reach 10
    let (s0, c0) = 350f32.to_radians().sin_cos();
    let (s1, c1) = 10f32.to_radians().sin_cos();
    let a = turn(follow(Shape::Dir([0.0, 0.0], [c0, s0]), Shape::Point([c1, s1]), true));
    assert!(close(a, 20f32.to_radians()), "{}", a.to_degrees());
}

#[test]
fn direction_lines_up_with_a_direction() {
    let me = Shape::Dir([0.0, 0.0], [1.0, 0.0]);
    let a = turn(follow(me, Shape::Dir([5.0, 5.0], [5.0, 7.0]), true));
    assert!(close(a, core::f32::consts::FRAC_PI_2), "{a}");
    // pointing the other way: the short way round, 180 at most
    let b = turn(follow(me, Shape::Dir([0.0, 0.0], [-1.0, -0.01]), false));
    assert!(b.abs() <= core::f32::consts::PI && b < 0.0, "{b}");
}

#[test]
fn wrap_takes_the_short_way() {
    assert!(close(wrap_pi(3.0 * core::f32::consts::FRAC_PI_2), -core::f32::consts::FRAC_PI_2));
    assert!(close(wrap_pi(-3.0 * core::f32::consts::FRAC_PI_2), core::f32::consts::FRAC_PI_2));
    assert!(close(wrap_pi(core::f32::consts::PI), core::f32::consts::PI));
}

#[test]
fn a_follower_lands_on_its_target() {
    let mut p = Puppet::new(model());
    // the target sits on T with C and D at 0.4 and 0.2
    p.set_value(2, 0.4);
    p.set_value(3, 0.2);
    let mut follower = ctrl("f", "M", &["A", "B"]);
    follower.target = Some("t".into());
    let a = scene(vec![follower, ctrl("t", "T", &["C", "D"])]);
    let changed = track(&mut p, &a, 0.0);
    let target = position(&p, &resolve(p.model(), &centroid("T")).unwrap()).unwrap();
    let me = position(&p, &resolve(p.model(), &centroid("M")).unwrap()).unwrap();
    // T's centroid is out of reach to the right: M goes as far as it can
    assert!(changed.iter().any(|(i, _)| *i == 0));
    assert!(close(p.value(0), 1.0), "A = {}", p.value(0));
    assert!(me[0] < target[0]);
    // the target's own parameters stay
    assert!(close(p.value(2), 0.4));
}

#[test]
fn weight_blends_the_following_over_the_plain_values() {
    // T sits where M's centroid is at A = 0.5, B = 0.25
    let mut m = model();
    m.art_meshes[1] = mesh("T", 2, 3, sub(m_at(0.5, 0.25), [2.0 / 3.0, 2.0 / 3.0]));
    let mut follower = ctrl("f", "M", &["A", "B"]);
    follower.target = Some("t".into());
    let mut a = scene(vec![follower, ctrl("t", "T", &["C", "D"])]);
    let mut p = Puppet::new(m.clone());
    track(&mut p, &a, 0.0);
    assert!(close(p.value(0), 0.5) && close(p.value(1), 0.25), "{} {}", p.value(0), p.value(1));
    a.curves.push(Curve {
        target: CurveTarget::Model,
        id: pc::weight_curve_id("f"),
        keys: vec![Key { time: 0.0, value: 50.0, interp: Interp::Linear }],
        ..Curve::default()
    });
    let mut p = Puppet::new(m.clone());
    track(&mut p, &a, 0.0);
    assert!(close(p.value(0), 0.25) && close(p.value(1), 0.125), "{} {}", p.value(0), p.value(1));
    if let Some(k) = a.curves.last_mut().and_then(|c| c.keys.first_mut()) {
        k.value = 0.0;
    }
    let mut p = Puppet::new(m);
    assert!(track(&mut p, &a, 0.0).is_empty());
}

#[test]
fn an_invalid_unit_does_not_follow() {
    let mut follower = ctrl("f", "M", &["A", "B"]);
    follower.target = Some("t".into());
    let mut a = scene(vec![follower, ctrl("t", "T", &["C", "D"])]);
    sync_units(&mut a);
    for u in &mut a.controller_units {
        u.valid = false;
    }
    let mut p = Puppet::new(model());
    assert!(track(&mut p, &a, 0.0).is_empty());
}
