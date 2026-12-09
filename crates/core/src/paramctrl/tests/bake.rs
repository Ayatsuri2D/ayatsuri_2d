use super::*;
use ayatsuri_format::paramctrl as pc;
use ayatsuri_format::{Curve, CurveTarget, Interp, Key};

#[test]
fn baking_keys_the_following_and_drops_the_controllers() {
    let mut m = model();
    m.art_meshes[1] = mesh("T", 2, 3, sub(m_at(0.0, 0.0), [2.0 / 3.0, 2.0 / 3.0]));
    let mut follower = ctrl("f", "M", &["A", "B"]);
    follower.target = Some("t".into());
    let mut a = scene(vec![follower, ctrl("t", "T", &["C", "D"])]);
    // the target walks along C from 0 to 1 over the scene
    a.curves.push(Curve {
        target: CurveTarget::Parameter,
        id: "C".into(),
        keys: vec![
            Key { time: 0.0, value: 0.0, interp: Interp::Linear },
            Key { time: 1.0, value: 1.0, interp: Interp::Linear },
        ],
        ..Curve::default()
    });
    a.curves.push(Curve {
        target: CurveTarget::Model,
        id: pc::weight_curve_id("f"),
        keys: vec![Key { time: 0.0, value: 100.0, interp: Interp::Linear }],
        ..Curve::default()
    });
    let mut p = Puppet::new(m.clone());
    let baked = bake(&mut p, &a);
    assert!(baked.controllers.is_empty() && baked.controller_units.is_empty());
    assert!(!baked.curves.iter().any(pc::is_weight_curve));
    let ca = crate::anim::param_curve(&baked, "A").expect("A keyed");
    // a straight walk needs few keys, and plays the following back
    assert!(ca.keys.len() < 11, "{}", ca.keys.len());
    for f in 0..=10 {
        let t = f as f32 / 10.0;
        let mut q = Puppet::new(m.clone());
        for (i, v) in plain_values(&m, &a, t).iter().enumerate() {
            q.set_value(i, *v);
        }
        track(&mut q, &a, t);
        let v = crate::anim::sample(&baked, ca, t).unwrap();
        assert!((v - q.value(0)).abs() < 2e-3, "frame {f}: {v} vs {}", q.value(0));
    }
}
