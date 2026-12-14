//! Brush math shared by the Deform Brush and Brush Selection: the brush's
//! shape, its falloff, and what the Expansion and warp shaping brushes do to
//! a point. Screen space throughout (pixels, y down), no egui state.

use egui::{Pos2, Vec2, pos2, vec2};

/// Which Deform Brush is in hand, chosen in Tool Details as in Cubism.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DeformKind {
    /// Paint to push points along the stroke.
    #[default]
    Push,
    /// Hold to swell what's under the brush; with Shift, to shrink it.
    Expand,
    /// Relax a warp deformer's division points into an even grid.
    Shape,
}

impl DeformKind {
    pub const ALL: [DeformKind; 3] = [DeformKind::Push, DeformKind::Expand, DeformKind::Shape];
}

/// Each Deform Brush kind's own settings, as Cubism keeps them apart.
#[derive(Clone, Copy, Default, Debug)]
pub struct KindSettings {
    push: Settings,
    expand: Settings,
    shape: Settings,
}

impl KindSettings {
    pub fn of(&mut self, kind: DeformKind) -> &mut Settings {
        match kind {
            DeformKind::Push => &mut self.push,
            DeformKind::Expand => &mut self.expand,
            DeformKind::Shape => &mut self.shape,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shape {
    #[default]
    Circle,
    Square,
    Line,
}

impl Shape {
    pub const ALL: [Shape; 3] = [Shape::Circle, Shape::Square, Shape::Line];
}

/// A line brush is this thin across, as a share of its half length.
pub const LINE_WIDTH: f32 = 0.15;

/// Held at full weight, the Expansion brush moves points this many brush
/// radii a second.
pub const EXPAND_RATE: f32 = 0.8;

/// Held at full weight, the shaping brush closes the gap to the smooth grid
/// at this rate: each frame takes rate x frame time of what is left, so it
/// eases in rather than snapping.
pub const RELAX_RATE: f32 = 6.0;

/// One brush's settings; each Deform Brush kind keeps its own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    /// Radius in screen pixels (half the side for a square, half the
    /// length for a line).
    pub size: f32,
    pub strength: f32,
    /// Share of the radius that moves fully before the fade starts.
    pub hardness: f32,
    pub shape: Shape,
    /// Degrees, clockwise on screen; only squares and lines turn.
    pub angle: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { size: 40.0, strength: 0.7, hardness: 0.3, shape: Shape::Circle, angle: 0.0 }
    }
}

/// `d` (a point minus the brush centre) in the brush's own frame: x along
/// the angle, y across it.
fn local(d: Vec2, angle_deg: f32) -> Vec2 {
    let (s, c) = angle_deg.to_radians().sin_cos();
    vec2(d.x * c + d.y * s, -d.x * s + d.y * c)
}

/// How far out a point sits, as a share of the radius: 1 is the brush's
/// edge. A square measures by its larger side distance (Chebyshev), a line
/// mostly across its thin width.
pub fn reach(d: Vec2, r: f32, shape: Shape, angle_deg: f32) -> f32 {
    let r = r.max(1e-4);
    match shape {
        Shape::Circle => d.length() / r,
        Shape::Square => {
            let l = local(d, angle_deg);
            l.x.abs().max(l.y.abs()) / r
        }
        Shape::Line => {
            let l = local(d, angle_deg);
            l.x.abs().max(l.y.abs() / LINE_WIDTH) / r
        }
    }
}

/// The brush's pull at `t` (distance over radius): full inside the hard
/// core, then a smooth fade to nothing at the edge.
pub fn falloff(t: f32, hardness: f32) -> f32 {
    if t >= 1.0 {
        0.0
    } else if t <= hardness {
        1.0
    } else {
        let u = (1.0 - t) / (1.0 - hardness).max(1e-4);
        u * u * (3.0 - 2.0 * u)
    }
}

/// The Expansion brush's move for a point at `p` this frame: away from the
/// centre by `step` times its weight, or toward it when contracting, never
/// past the centre. A point on the centre has no way out and stays.
pub fn expand_step(p: Pos2, centre: Pos2, weight: f32, step: f32, contract: bool) -> Vec2 {
    let d = p - centre;
    let len = d.length();
    if len < 1e-4 || weight <= 0.0 {
        return Vec2::ZERO;
    }
    let mv = step * weight;
    if contract { -d / len * mv.min(len) } else { d / len * mv }
}

/// Where each division point of a (rows+1) x (cols+1) row-major warp grid
/// would sit if it were smooth: inner points at the middle of their four
/// neighbours, edge points at the middle of their two along the edge. The
/// corners hold the grid in place, as handles.
pub fn relax_targets(pts: &[Pos2], rows: usize, cols: usize) -> Vec<Pos2> {
    let stride = cols + 1;
    if pts.len() != (rows + 1) * stride {
        return pts.to_vec();
    }
    let at = |r: usize, c: usize| pts.get(r * stride + c).copied().unwrap_or(Pos2::ZERO);
    let mid = |a: Pos2, b: Pos2| pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    let mut out = pts.to_vec();
    for r in 0..=rows {
        for c in 0..=cols {
            let (edge_r, edge_c) = (r == 0 || r == rows, c == 0 || c == cols);
            let target = match (edge_r, edge_c) {
                (true, true) => continue,
                (true, false) => mid(at(r, c - 1), at(r, c + 1)),
                (false, true) => mid(at(r - 1, c), at(r + 1, c)),
                (false, false) => {
                    let (a, b) = (at(r - 1, c), at(r + 1, c));
                    let (e, f) = (at(r, c - 1), at(r, c + 1));
                    pos2((a.x + b.x + e.x + f.x) * 0.25, (a.y + b.y + e.y + f.y) * 0.25)
                }
            };
            if let Some(o) = out.get_mut(r * stride + c) {
                *o = target;
            }
        }
    }
    out
}

/// The brush's outline on screen: a square's or a line's four corners, or
/// None for a circle (drawn as one).
pub fn outline(at: Pos2, r: f32, shape: Shape, angle_deg: f32) -> Option<[Pos2; 4]> {
    let (hx, hy) = match shape {
        Shape::Circle => return None,
        Shape::Square => (r, r),
        Shape::Line => (r, r * LINE_WIDTH),
    };
    let (s, c) = angle_deg.to_radians().sin_cos();
    let turn = |x: f32, y: f32| at + vec2(x * c - y * s, x * s + y * c);
    Some([turn(-hx, -hy), turn(hx, -hy), turn(hx, hy), turn(-hx, hy)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn a_circle_measures_straight_distance() {
        assert!(close(reach(vec2(3.0, 4.0), 10.0, Shape::Circle, 33.0), 0.5));
    }

    #[test]
    fn a_square_measures_its_larger_side_and_turns_with_its_angle() {
        // the corner of an upright square is still on its edge
        assert!(close(reach(vec2(10.0, 10.0), 10.0, Shape::Square, 0.0), 1.0));
        assert!(close(reach(vec2(5.0, -2.0), 10.0, Shape::Square, 0.0), 0.5));
        // turned 45 degrees, that corner now pokes out past the edge
        let t = reach(vec2(10.0, 10.0), 10.0, Shape::Square, 45.0);
        assert!(close(t, 2f32.sqrt()));
        // and a point straight out along the diagonal sits inside
        assert!(close(reach(vec2(5.0, 5.0), 10.0, Shape::Square, 45.0), 2f32.sqrt() / 2.0));
    }

    #[test]
    fn a_line_is_thin_across_and_long_along_its_angle() {
        // along the line: the full radius
        assert!(close(reach(vec2(8.0, 0.0), 10.0, Shape::Line, 0.0), 0.8));
        // across it: only LINE_WIDTH of the radius
        assert!(close(reach(vec2(0.0, 1.5), 10.0, Shape::Line, 0.0), 1.0));
        assert!(reach(vec2(0.0, 3.0), 10.0, Shape::Line, 0.0) > 1.0);
        // turned upright, the same points swap roles
        assert!(close(reach(vec2(0.0, 8.0), 10.0, Shape::Line, 90.0), 0.8));
        assert!(reach(vec2(3.0, 0.0), 10.0, Shape::Line, 90.0) > 1.0);
    }

    #[test]
    fn the_falloff_is_full_in_the_core_and_gone_at_the_edge() {
        assert_eq!(falloff(0.2, 0.3), 1.0);
        assert_eq!(falloff(1.0, 0.3), 0.0);
        assert_eq!(falloff(1.5, 0.0), 0.0);
        let mid = falloff(0.65, 0.3);
        assert!(mid > 0.0 && mid < 1.0);
        assert!(falloff(0.5, 0.3) > falloff(0.8, 0.3));
        // the hardest brush still fades in the last sliver
        assert_eq!(falloff(0.94, 0.95), 1.0);
        assert!(falloff(0.99, 0.95) < 1.0);
    }

    #[test]
    fn expansion_pushes_out_and_contraction_stops_at_the_centre() {
        let c = pos2(0.0, 0.0);
        let out = expand_step(pos2(3.0, 4.0), c, 0.5, 10.0, false);
        assert!(close(out.x, 3.0) && close(out.y, 4.0));
        let back = expand_step(pos2(3.0, 4.0), c, 0.5, 2.0, true);
        assert!(close(back.x, -0.6) && close(back.y, -0.8));
        // a big step can't throw a point through the middle
        let all = expand_step(pos2(3.0, 4.0), c, 1.0, 100.0, true);
        assert!(close(all.x, -3.0) && close(all.y, -4.0));
        assert_eq!(expand_step(c, c, 1.0, 5.0, false), Vec2::ZERO);
        assert_eq!(expand_step(pos2(1.0, 0.0), c, 0.0, 5.0, false), Vec2::ZERO);
    }

    #[test]
    fn relaxing_an_even_grid_leaves_it_alone() {
        let pts: Vec<Pos2> = (0..3)
            .flat_map(|r| (0..4).map(move |c| pos2(c as f32 * 10.0, r as f32 * 5.0)))
            .collect();
        assert_eq!(relax_targets(&pts, 2, 3), pts);
    }

    #[test]
    fn a_collapsed_point_is_pulled_back_between_its_neighbours() {
        let mut pts: Vec<Pos2> = (0..3)
            .flat_map(|r| (0..3).map(move |c| pos2(c as f32 * 10.0, r as f32 * 10.0)))
            .collect();
        // the middle point fell onto a corner, an edge point drifted off its edge
        pts[4] = pos2(0.0, 0.0);
        pts[1] = pos2(10.0, 7.0);
        let t = relax_targets(&pts, 2, 2);
        // the middle averages its four neighbours (with the drifted one)
        assert!(close(t[4].x, 10.0) && close(t[4].y, (7.0 + 20.0 + 10.0 + 10.0) / 4.0));
        // the top edge point goes back to the middle of its edge
        assert!(close(t[1].x, 10.0) && close(t[1].y, 0.0));
        // corners never move
        for i in [0, 2, 6, 8] {
            assert_eq!(t[i], pts[i]);
        }
    }

    #[test]
    fn a_grid_of_the_wrong_size_is_left_as_it_is() {
        let pts = vec![pos2(1.0, 2.0), pos2(3.0, 4.0)];
        assert_eq!(relax_targets(&pts, 2, 2), pts);
    }

    #[test]
    fn the_outline_turns_with_the_angle() {
        assert!(outline(pos2(0.0, 0.0), 5.0, Shape::Circle, 0.0).is_none());
        let sq = outline(pos2(0.0, 0.0), 5.0, Shape::Square, 0.0).unwrap_or_default();
        assert_eq!(sq[2], pos2(5.0, 5.0));
        let ln = outline(pos2(0.0, 0.0), 10.0, Shape::Line, 90.0).unwrap_or_default();
        // upright: the long side runs down the screen
        assert!(close(ln[2].y, 10.0) && close(ln[2].x, -1.5));
        // each outline corner is on the brush's edge by its own measure
        for p in ln {
            assert!(close(reach(p.to_vec2(), 10.0, Shape::Line, 90.0), 1.0));
        }
    }
}
