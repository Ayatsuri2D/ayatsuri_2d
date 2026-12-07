// The palettes' eye column: one toggle per row, and Cubism's drag painting.
//
// Pressing an eye flips that row. Holding the button and moving over other
// rows' eyes gives each of them the state the first press made, once per
// drag. The state is the editor's own view state (`part_shown`,
// `mesh_shown`, `deformer_shown` on the session), never the model.

use super::*;

/// What an eye in a palette row stands for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum EyeKey {
    Part(usize),
    Mesh(usize),
    Deformer(usize),
    /// A bone folder of the Deformer palette: its bones, all at once.
    Folder(usize),
}

/// One drag across the eye column: the state the first press chose and the
/// rows that already took it.
struct Stroke {
    show: bool,
    done: std::collections::HashSet<EyeKey>,
}

/// The eye column of one palette. `begin` and `end` bracket a frame; each
/// row calls `row` with its eye.
#[derive(Default)]
pub(super) struct EyePaint {
    stroke: Option<Stroke>,
    /// The pointer at the end of the last frame, so a quick drag still
    /// reaches the rows it skipped between two frames.
    last: Option<Pos2>,
    /// Which palette this column belongs to. A mesh has a row in both the
    /// Parts and the Deformer palette; with one widget id for both, egui
    /// keeps only the later rect and the other eye never gets the click.
    palette: &'static str,
}

/// The pointer as the eye column needs it for one frame.
#[derive(Clone, Copy, Default)]
pub(super) struct EyePointer {
    /// The primary button went down this frame.
    pub pressed: bool,
    /// The primary button is held.
    pub down: bool,
    pub pos: Option<Pos2>,
}

impl EyePointer {
    pub(super) fn read(ui: &Ui) -> Self {
        ui.input(|i| EyePointer {
            pressed: i.pointer.primary_pressed(),
            down: i.pointer.primary_down(),
            pos: i.pointer.interact_pos(),
        })
    }
}

impl EyePaint {
    pub(super) fn new(palette: &'static str) -> Self {
        EyePaint { palette, ..Default::default() }
    }

    /// Start of a frame: a drag whose button came up ends here.
    pub(super) fn begin(&mut self, ptr: EyePointer) {
        if !ptr.down && !ptr.pressed {
            self.stroke = None;
        }
    }

    /// End of a frame: remember where the pointer was.
    pub(super) fn end(&mut self, ptr: EyePointer) {
        self.last = ptr.pos;
        if !ptr.down && !ptr.pressed {
            self.stroke = None;
        }
    }

    /// True while a drag across the eyes is going on.
    pub(super) fn painting(&self) -> bool {
        self.stroke.is_some()
    }

    /// One row's eye. `pressed_here` is a press that landed on this eye,
    /// `over` that the pointer crossed it this frame. Returns the state to
    /// give the row, if it changes.
    pub(super) fn row(
        &mut self,
        key: EyeKey,
        current: bool,
        pressed_here: bool,
        over: bool,
    ) -> Option<bool> {
        if pressed_here {
            // the first press decides for the whole drag
            let show = !current;
            let mut done = std::collections::HashSet::new();
            done.insert(key);
            self.stroke = Some(Stroke { show, done });
            return Some(show);
        }
        let stroke = self.stroke.as_mut()?;
        if !over || !stroke.done.insert(key) {
            return None;
        }
        (stroke.show != current).then_some(stroke.show)
    }

    /// Draw a row's eye, read the pointer on it and return the state to
    /// give the row, if it changes.
    pub(super) fn eye(
        &mut self,
        ui: &Ui,
        rect: Rect,
        key: EyeKey,
        own: bool,
        effective: bool,
        ptr: EyePointer,
    ) -> Option<bool> {
        paint_eye(ui, rect, own, effective);
        // click_and_drag so a drag from the eye stays with the eye column
        // instead of picking the row up for drag and drop
        let id = egui::Id::new(("palette-eye", self.palette, key));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let pressed_here =
            ptr.pressed && resp.hovered() && ptr.pos.is_some_and(|p| rect.contains(p));
        let over = ptr.down && ptr.pos.is_some_and(|p| crosses(rect, self.last.unwrap_or(p), p));
        if self.painting() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        self.row(key, own, pressed_here, over)
    }
}

/// Whether the pointer's path this frame, `a` to `b`, passes over `eye`:
/// its height span meets the eye's rows and it ends in the eye column.
fn crosses(eye: Rect, a: Pos2, b: Pos2) -> bool {
    let (lo, hi) = (a.y.min(b.y), a.y.max(b.y));
    let column = eye.x_range().expand(eye.width());
    lo <= eye.max.y && hi >= eye.min.y && column.contains(b.x)
}

/// A row's eye state as the session holds it. A bone folder is shown while
/// any of its bones is.
pub(super) fn eye_state(s: &Session, key: EyeKey) -> bool {
    match key {
        EyeKey::Part(i) => s.part_shown.get(i).copied().unwrap_or(true),
        EyeKey::Mesh(i) => s.mesh_shown.get(i).copied().unwrap_or(true),
        EyeKey::Deformer(i) => s.deformer_shown.get(i).copied().unwrap_or(true),
        EyeKey::Folder(fi) => {
            folder_bones(s, fi).iter().any(|&b| s.deformer_shown.get(b).copied().unwrap_or(true))
        }
    }
}

/// Give a row's eye a state: the session's view flag and the puppet's
/// drawing follow. Not an undo step, as the eyes never were.
pub(super) fn set_eye(s: &mut Session, key: EyeKey, on: bool) {
    match key {
        EyeKey::Part(i) => {
            if let Some(f) = s.part_shown.get_mut(i) {
                *f = on;
            }
            s.puppet.set_part_opacity(i, if on { 1.0 } else { 0.0 });
        }
        EyeKey::Mesh(i) => {
            if let Some(f) = s.mesh_shown.get_mut(i) {
                *f = on;
            }
            s.puppet.set_mesh_visible(i, on);
        }
        EyeKey::Deformer(i) => {
            if let Some(f) = s.deformer_shown.get_mut(i) {
                *f = on;
            }
            s.puppet.set_deformer_visible(i, on);
        }
        EyeKey::Folder(fi) => {
            for b in folder_bones(s, fi) {
                set_eye(s, EyeKey::Deformer(b), on);
            }
        }
    }
    s.dirty = true;
}

/// The bones a bone folder holds, children included.
fn folder_bones(s: &Session, fi: usize) -> Vec<usize> {
    let roots = s.bone_folders.get(fi).map(|f| f.bones.clone()).unwrap_or_default();
    bone_palette::chain_bones(s.puppet.model(), &roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let ctx = egui::Context::default();
        Session::create(&ctx, "t".into(), String::new(), Model::new()).unwrap()
    }

    #[test]
    fn the_first_press_decides_and_each_row_takes_it_once() {
        let mut p = EyePaint::default();
        // pressing a shown eye hides it, so the drag hides
        assert_eq!(p.row(EyeKey::Mesh(0), true, true, true), Some(false));
        // a shown row passed over is hidden, a hidden one stays as it is
        assert_eq!(p.row(EyeKey::Mesh(1), true, false, true), Some(false));
        assert_eq!(p.row(EyeKey::Part(0), false, false, true), None);
        // passing back over a row does not flip it again
        assert_eq!(p.row(EyeKey::Mesh(1), false, false, true), None);
        assert_eq!(p.row(EyeKey::Mesh(0), false, false, true), None);
        // a row the pointer did not reach is left alone
        assert_eq!(p.row(EyeKey::Mesh(2), true, false, false), None);
        // the button comes up: the drag is over
        p.end(EyePointer { pressed: false, down: false, pos: None });
        assert!(!p.painting());
        assert_eq!(p.row(EyeKey::Mesh(2), true, false, true), None);
    }

    #[test]
    fn pressing_a_hidden_eye_shows_everything_dragged_over() {
        let mut p = EyePaint::default();
        assert_eq!(p.row(EyeKey::Deformer(3), false, true, true), Some(true));
        assert_eq!(p.row(EyeKey::Mesh(0), false, false, true), Some(true));
        assert_eq!(p.row(EyeKey::Mesh(1), true, false, true), None);
        assert_eq!(p.row(EyeKey::Folder(0), false, false, true), Some(true));
    }

    #[test]
    fn a_new_press_starts_a_new_drag() {
        let mut p = EyePaint::default();
        p.row(EyeKey::Mesh(0), true, true, true);
        p.row(EyeKey::Mesh(1), true, false, true);
        assert_eq!(p.row(EyeKey::Mesh(1), false, true, true), Some(true));
        assert_eq!(p.row(EyeKey::Mesh(0), false, false, true), Some(true));
    }

    #[test]
    fn a_quick_drag_reaches_the_rows_between_two_frames() {
        let eye = Rect::from_min_size(pos2(0.0, 40.0), vec2(18.0, 16.0));
        assert!(crosses(eye, pos2(9.0, 10.0), pos2(9.0, 90.0)));
        assert!(crosses(eye, pos2(9.0, 90.0), pos2(9.0, 10.0)));
        assert!(!crosses(eye, pos2(9.0, 60.0), pos2(9.0, 90.0)));
        // far off the eye column, as when dragging across the names
        assert!(!crosses(eye, pos2(200.0, 10.0), pos2(200.0, 90.0)));
    }

    #[test]
    fn nested_rows_each_have_an_eye_that_works() {
        let mut s = session();
        assert!(s.edit(|m| {
            use ayatsuri_core::palette::new_part;
            let outer = new_part(m, "Outer", None, 500.0, &[]);
            let inner = new_part(m, "Inner", Some(outer), 500.0, &[]);
            new_part(m, "Deeper", Some(inner), 500.0, &[]);
            true
        }));
        s.part_shown.resize(s.puppet.model().parts.len(), true);
        let rows = ayatsuri_core::palette::rows(s.puppet.model());
        assert!(rows.iter().any(|&(_, depth)| depth > 1), "a row sits two groups deep");
        let mut p = EyePaint::default();
        let mut first = true;
        for (row, _) in rows {
            let key = match row {
                PRow::Part(i) => EyeKey::Part(i),
                PRow::Mesh(mi) => EyeKey::Mesh(mi),
            };
            let now = eye_state(&s, key);
            if let Some(on) = p.row(key, now, first, true) {
                set_eye(&mut s, key, on);
            }
            first = false;
        }
        assert!(s.part_shown.iter().all(|on| !on), "every row, nested or not, was hidden");
    }
}
