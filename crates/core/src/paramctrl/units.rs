//! Calculation units: controllers sharing parameters are solved
//! together, and the scene orders the units.

use ayatsuri_format::Animation;
use ayatsuri_format::paramctrl::{CalcUnit, ParamController};

/// Controllers solved together: those sharing a parameter, when automatic
/// grouping is on for them; one with it off is solved alone. Each group
/// lists controller indices, in scene order; groups come in the order of
/// their first controller.
pub fn groups(ctrls: &[ParamController]) -> Vec<Vec<usize>> {
    let n = ctrls.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        let mut hops = 0;
        while let Some(&up) = parent.get(i) {
            if up == i || hops > parent.len() {
                break;
            }
            let grand = parent.get(up).copied().unwrap_or(up);
            if let Some(x) = parent.get_mut(i) {
                *x = grand;
            }
            i = up;
            hops += 1;
        }
        i
    }
    for i in 0..n {
        for j in (i + 1)..n {
            let (Some(a), Some(b)) = (ctrls.get(i), ctrls.get(j)) else { continue };
            if !a.auto_unit || !b.auto_unit {
                continue;
            }
            if a.params.iter().any(|p| b.params.contains(p)) {
                let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                if ri != rj
                    && let Some(x) = parent.get_mut(rj.max(ri))
                {
                    *x = ri.min(rj);
                }
            }
        }
    }
    let mut out: Vec<(usize, Vec<usize>)> = Vec::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        match out.iter_mut().find(|(root, _)| *root == r) {
            Some((_, g)) => g.push(i),
            None => out.push((r, vec![i])),
        }
    }
    out.into_iter().map(|(_, g)| g).collect()
}

/// Bring the scene's unit list in line with its controllers: each group
/// takes the place (and Valid) of the kept unit it shares most controllers
/// with; new groups go last, units left with none go.
pub fn sync_units(anim: &mut Animation) {
    let groups: Vec<Vec<String>> = groups(&anim.controllers)
        .into_iter()
        .map(|g| {
            g.into_iter().filter_map(|i| anim.controllers.get(i).map(|c| c.id.clone())).collect()
        })
        .collect();
    let mut taken = vec![false; groups.len()];
    let mut out: Vec<CalcUnit> = Vec::new();
    for u in &anim.controller_units {
        let best = groups
            .iter()
            .enumerate()
            .filter(|(gi, _)| !taken.get(*gi).copied().unwrap_or(true))
            .map(|(gi, g)| (gi, g.iter().filter(|id| u.controllers.contains(id)).count()))
            .filter(|(_, n)| *n > 0)
            .max_by_key(|(gi, n)| (*n, usize::MAX - gi));
        if let Some((gi, _)) = best
            && let Some(g) = groups.get(gi)
        {
            if let Some(t) = taken.get_mut(gi) {
                *t = true;
            }
            out.push(CalcUnit { controllers: g.clone(), valid: u.valid });
        }
    }
    for (gi, g) in groups.iter().enumerate() {
        if !taken.get(gi).copied().unwrap_or(true) {
            out.push(CalcUnit { controllers: g.clone(), valid: true });
        }
    }
    anim.controller_units = out;
}

/// The position of the unit holding controller `id`.
pub fn unit_of(anim: &Animation, id: &str) -> Option<usize> {
    anim.controller_units.iter().position(|u| u.controllers.iter().any(|c| c == id))
}

/// A unit's controllers that follow a target, by index.
fn followers(anim: &Animation, u: &CalcUnit) -> Vec<usize> {
    u.controllers
        .iter()
        .filter_map(|id| anim.controllers.iter().position(|c| &c.id == id))
        .filter(|&i| anim.controllers.get(i).is_some_and(|c| c.target.is_some()))
        .collect()
}

/// The parameters a unit's following can change.
fn unit_params(anim: &Animation, u: &CalcUnit) -> Vec<String> {
    let mut out: Vec<String> = followers(anim, u)
        .into_iter()
        .filter_map(|i| anim.controllers.get(i))
        .flat_map(|c| c.params.iter().cloned())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Unit `x` needs unit `y` solved first: one of its followers targets a
/// controller of `y`, and `y` moves something.
fn depends(anim: &Animation, x: usize, y: usize) -> bool {
    let (Some(ux), Some(uy)) = (anim.controller_units.get(x), anim.controller_units.get(y)) else {
        return false;
    };
    if x == y || !uy.valid || followers(anim, uy).is_empty() {
        return false;
    }
    followers(anim, ux)
        .into_iter()
        .filter_map(|i| anim.controllers.get(i))
        .any(|c| c.target.as_deref().is_some_and(|t| uy.controllers.iter().any(|id| id == t)))
}

/// `from` depends on `to` through any chain of units.
fn reaches(anim: &Animation, from: usize, to: usize) -> bool {
    let n = anim.controller_units.len();
    let mut seen = vec![false; n];
    let mut stack = vec![from];
    while let Some(x) = stack.pop() {
        for y in 0..n {
            if depends(anim, x, y) && !seen.get(y).copied().unwrap_or(true) {
                if y == to {
                    return true;
                }
                if let Some(s) = seen.get_mut(y) {
                    *s = true;
                }
                stack.push(y);
            }
        }
    }
    false
}

/// Why a unit's result may not be what was meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintKind {
    /// A later unit writes one of its parameters over its result.
    Overwritten,
    /// A controller it follows is moved by a unit solved after it.
    TargetLater,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hint {
    pub kind: HintKind,
    /// The other unit, by position.
    pub other: usize,
    /// Reordering the units would clear it (green); otherwise red.
    pub fixable: bool,
}

/// The hints of each unit, in the scene's unit order.
pub fn hints(anim: &Animation) -> Vec<Vec<Hint>> {
    let units = &anim.controller_units;
    let params: Vec<Vec<String>> = units.iter().map(|u| unit_params(anim, u)).collect();
    let mut out = vec![Vec::new(); units.len()];
    for (i, u) in units.iter().enumerate() {
        if !u.valid {
            continue;
        }
        let Some(mine) = params.get(i) else { continue };
        let hs = out.get_mut(i);
        let Some(hs) = hs else { continue };
        for (j, v) in units.iter().enumerate().skip(i + 1) {
            if !v.valid {
                continue;
            }
            if params.get(j).is_some_and(|theirs| theirs.iter().any(|p| mine.contains(p))) {
                hs.push(Hint { kind: HintKind::Overwritten, other: j, fixable: false });
            }
            if depends(anim, i, j) {
                hs.push(Hint {
                    kind: HintKind::TargetLater,
                    other: j,
                    fixable: !reaches(anim, j, i),
                });
            }
        }
    }
    out
}

/// Reorder the units so each comes after the units its targets need, as
/// far as that can be done, otherwise keeping the order they have.
pub fn auto_order(anim: &mut Animation) {
    let n = anim.controller_units.len();
    let mut placed = vec![false; n];
    let mut order = Vec::with_capacity(n);
    while order.len() < n {
        let ready = (0..n).find(|&x| {
            !placed.get(x).copied().unwrap_or(true)
                && (0..n).all(|y| {
                    placed.get(y).copied().unwrap_or(true) || y == x || !depends(anim, x, y)
                })
        });
        // a cycle: the earliest left goes next
        let next = ready.or_else(|| (0..n).find(|&x| !placed.get(x).copied().unwrap_or(true)));
        let Some(x) = next else { break };
        if let Some(p) = placed.get_mut(x) {
            *p = true;
        }
        order.push(x);
    }
    let old = core::mem::take(&mut anim.controller_units);
    anim.controller_units = order.into_iter().filter_map(|i| old.get(i).cloned()).collect();
}
