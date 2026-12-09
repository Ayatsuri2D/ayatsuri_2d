use super::*;

/// `scene`, its units made.
fn unit_scene(ctrls: Vec<ParamController>) -> Animation {
    let mut a = scene(ctrls);
    sync_units(&mut a);
    a
}

fn ids(a: &Animation) -> Vec<Vec<&str>> {
    a.controller_units.iter().map(|u| u.controllers.iter().map(String::as_str).collect()).collect()
}

#[test]
fn controllers_sharing_a_parameter_share_a_unit() {
    let mut lone = ctrl("d", "M", &["A"]);
    lone.auto_unit = false;
    let a = unit_scene(vec![
        ctrl("a", "M", &["A", "B"]),
        ctrl("b", "T", &["C"]),
        ctrl("c", "M", &["B"]),
        lone,
        ctrl("e", "T", &["C", "D"]),
    ]);
    assert_eq!(ids(&a), vec![vec!["a", "c"], vec!["b", "e"], vec!["d"]]);
}

#[test]
fn syncing_keeps_order_and_valid() {
    let mut a = unit_scene(vec![ctrl("a", "M", &["A"]), ctrl("b", "T", &["C"])]);
    a.controller_units.swap(0, 1);
    a.controller_units[1].valid = false;
    // a third controller joins a's unit, a fourth makes a new one
    a.controllers.push(ctrl("c", "M", &["A", "B"]));
    a.controllers.push(ctrl("d", "T", &["D"]));
    sync_units(&mut a);
    assert_eq!(ids(&a), vec![vec!["b"], vec!["a", "c"], vec!["d"]]);
    assert!(!a.controller_units[1].valid);
    // a controller removed takes its unit with it
    a.controllers.retain(|c| c.id != "b");
    sync_units(&mut a);
    assert_eq!(ids(&a), vec![vec!["a", "c"], vec!["d"]]);
}

#[test]
fn hints_say_what_the_order_does() {
    // f follows t, but t's unit (which follows u) is solved after f's
    let mut f = ctrl("f", "M", &["A"]);
    f.target = Some("t".into());
    let mut t = ctrl("t", "T", &["C"]);
    t.target = Some("u".into());
    let u = ctrl("u", "M", &["B"]);
    let mut a = unit_scene(vec![f, t, u]);
    assert_eq!(ids(&a), vec![vec!["f"], vec!["t"], vec!["u"]]);
    let h = hints(&a);
    assert_eq!(h[0], vec![Hint { kind: HintKind::TargetLater, other: 1, fixable: true }]);
    assert!(h[1].is_empty());
    auto_order(&mut a);
    assert_eq!(ids(&a), vec![vec!["t"], vec!["f"], vec!["u"]]);
    assert!(hints(&a).iter().all(Vec::is_empty));
}

#[test]
fn a_cycle_cannot_be_fixed_by_order() {
    let mut f = ctrl("f", "M", &["A"]);
    f.target = Some("t".into());
    let mut t = ctrl("t", "T", &["C"]);
    t.target = Some("f".into());
    let mut a = unit_scene(vec![f, t]);
    let h = hints(&a);
    assert_eq!(h[0], vec![Hint { kind: HintKind::TargetLater, other: 1, fixable: false }]);
    auto_order(&mut a);
    assert_eq!(ids(&a).len(), 2);
}

#[test]
fn a_later_unit_writing_the_same_parameter_is_flagged() {
    let mut f = ctrl("f", "M", &["A"]);
    f.target = Some("t".into());
    f.auto_unit = false;
    let mut g = ctrl("g", "M", &["A", "B"]);
    g.target = Some("t".into());
    g.auto_unit = false;
    let a = unit_scene(vec![f, g, ctrl("t", "T", &["C"])]);
    let h = hints(&a);
    assert_eq!(h[0], vec![Hint { kind: HintKind::Overwritten, other: 1, fixable: false }]);
    assert!(h[1].is_empty());
}
