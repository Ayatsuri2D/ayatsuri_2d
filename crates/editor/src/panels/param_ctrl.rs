// Parameter controllers in the Animation workspace: the tool and its Tool
// Details, drawing and dragging them on the view, the Inspector section,
// the Animation menu's items, their dialogs, and following targets every
// frame.
//
// Methods of `EditorUi`; the state lives in `PcState` on it.

use super::*;
use ayatsuri_core::paramctrl as pcc;
use ayatsuri_format::paramctrl::{self as pcf, CalcUnit, CtrlPoint, ParamController};

/// Screen radius of a controller point.
const HANDLE_R: f32 = 6.0;
/// The colours new controllers take in turn.
const COLORS: [[u8; 3]; 8] = [
    [0xe0, 0x40, 0x40],
    [0x40, 0x90, 0xe8],
    [0x40, 0xb8, 0x60],
    [0xe0, 0x90, 0x20],
    [0xb0, 0x50, 0xd8],
    [0x20, 0xb8, 0xb8],
    [0xd8, 0x50, 0x98],
    [0x90, 0x90, 0x30],
];
const LOCKED: Color32 = Color32::from_rgb(0x90, 0x90, 0x90);

/// What the Parameter Controller tool does on the view (Tool Details).
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum PcMode {
    /// Pick controllers; dragging one moves where it sits on its mesh.
    #[default]
    Select,
    AddPoint,
    AddDirection,
    Delete,
    /// Drag from a controller onto the one it should follow.
    EditTarget,
}

/// What a drag on a controller point does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Grab {
    /// Solve its parameters toward the cursor and key them.
    Solve,
    /// Move the point over its mesh.
    Move,
    /// Draw a target arrow.
    Target,
}

struct PcDrag {
    id: String,
    handle: pcc::Handle,
    grab: Grab,
}

/// One thing done to the scene's controllers, gathered while the session
/// is held and run after.
#[derive(Clone, Debug)]
pub(super) enum PcCmd {
    Select(Vec<String>),
    Toggle(String),
    Delete(Vec<String>),
    /// Lock the ones given, or unlock them when all are locked.
    Lock(Vec<String>),
    SetTarget(String, Option<String>),
    Add(CtrlPoint, Option<CtrlPoint>),
    Flip,
    Split,
    Join,
    Copy,
    Paste,
    Export,
    Import,
}

/// The tracking last applied to the live puppet, and frames kept for
/// playback.
#[derive(Default)]
struct TrackCache {
    /// Every parameter as following last left it: when the values still
    /// match, nothing moved them since and there is nothing to redo.
    out: Vec<f32>,
    /// The plain values that following started from, and the frame.
    input: Vec<f32>,
    frame: Option<i64>,
    /// The parameters following moved last time; auto key leaves them be.
    moved: Vec<usize>,
    /// Frame: (values in, values out).
    frames: std::collections::HashMap<i64, (Vec<f32>, Vec<f32>)>,
    /// The scene the frames were made for, as it was.
    scene: Option<(usize, ayatsuri_format::Animation)>,
}

pub(super) struct PcState {
    pub(super) mode: PcMode,
    /// Tool Details' Display rotation deformer.
    rotation: bool,
    /// Picked controllers of the scene on show, by id.
    pub(super) selected: Vec<String>,
    drag: Option<PcDrag>,
    /// Add direction: the start point and where the drag began.
    new_dir: Option<(CtrlPoint, Pos2)>,
    /// Edit target dropped on several controllers: which to choose from.
    target_pick: Option<(String, Vec<String>, Pos2)>,
    scratch: pcc::Scratch,
    /// Follow target: apply the following to the view.
    pub(super) follow: bool,
    /// Show or hide controllers on the view.
    shown: bool,
    pub(super) display_dlg: bool,
    pub(super) units_dlg: bool,
    units_track: bool,
    units_row: Option<usize>,
    /// Bake dialog: Some(duplicate the scene first).
    pub(super) bake_dlg: Option<bool>,
    /// Controllers read from a file for a scene that has some already.
    import_ask: Option<(Vec<ParamController>, Vec<CalcUnit>)>,
    clip: Vec<ParamController>,
    /// Parameters whose meshes light up this frame (picking parameters).
    highlight: Vec<usize>,
    /// The model the controllers were last restored against.
    model_seen: u64,
    was_playing: bool,
    track: TrackCache,
    /// The tool was in hand last frame: picking it with no controllers
    /// in the scene starts in Add single-point, so a first click places one.
    tool_was_on: bool,
}

impl Default for PcState {
    fn default() -> Self {
        Self {
            mode: PcMode::Select,
            tool_was_on: false,
            rotation: false,
            selected: Vec::new(),
            drag: None,
            new_dir: None,
            target_pick: None,
            scratch: pcc::Scratch::default(),
            follow: false,
            shown: true,
            display_dlg: false,
            units_dlg: false,
            units_track: false,
            units_row: None,
            bake_dlg: None,
            import_ask: None,
            clip: Vec::new(),
            highlight: Vec::new(),
            model_seen: 0,
            was_playing: false,
            track: TrackCache::default(),
        }
    }
}

impl PcState {
    /// Following moved this parameter last frame (auto key skips it).
    pub(super) fn follows(&self, pi: usize) -> bool {
        self.follow && self.track.moved.contains(&pi)
    }

    /// Controllers were copied and can be pasted.
    pub(super) fn has_clip(&self) -> bool {
        !self.clip.is_empty()
    }

    /// The values without last frame's following: a parameter following
    /// moved, and nothing else has touched since, goes back to where it
    /// started, so the weight always blends over the plain value.
    fn plain(&self, now: &[f32]) -> Vec<f32> {
        let mut out = now.to_vec();
        for &i in &self.track.moved {
            if now.get(i) == self.track.out.get(i)
                && let (Some(x), Some(v)) = (out.get_mut(i), self.track.input.get(i))
            {
                *x = *v;
            }
        }
        out
    }
}

/// The scene on show (not a composition), by index.
fn scene_of(s: &Session) -> Option<usize> {
    if s.current_comp.is_some() {
        return None;
    }
    s.current_anim.filter(|&i| i < s.animations.len())
}

fn color32([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The parameters a new controller starts with: those keying its mesh
/// itself, else those of the nearest deformer above it that is keyed (a
/// mesh often sits in an unkeyed warp under the one that moves it).
fn starting_params(model: &ayatsuri_format::Model, mesh: usize) -> Vec<String> {
    let Some(m) = model.art_meshes.get(mesh) else { return Vec::new() };
    let mut ids: Vec<u32> = m.binding.axes.iter().map(|a| a.parameter).collect();
    ids.extend(m.blend_shapes.iter().map(|b| b.parameter));
    let mut at = m.parent_deformer;
    for _ in 0..model.deformers.len() {
        if !ids.is_empty() {
            break;
        }
        let Some(d) = at.and_then(|d| model.deformers.get(d as usize)) else { break };
        ids.extend(d.binding.axes.iter().map(|a| a.parameter));
        at = d.parent_deformer;
    }
    let mut out: Vec<String> = Vec::new();
    for i in ids {
        if let Some(p) = model.parameters.get(i as usize)
            && !out.contains(&p.id)
        {
            out.push(p.id.clone());
        }
    }
    out
}

/// Whether every one of `params` is a physics output, so a drag on them
/// is undone by physics on the next frame.
fn physics_only(model: &ayatsuri_format::Model, params: &[String]) -> bool {
    let Some(rig) = &model.physics else { return false };
    !params.is_empty()
        && params.iter().all(|p| rig.groups.iter().any(|g| g.outputs.iter().any(|o| &o.param == p)))
}

/// Where a controller's points are drawn now; None for a point whose mesh
/// is gone, or hidden when there is no `hidden` puppet (one evaluating
/// every mesh) to place it by.
fn screen_points(
    live: &ayatsuri_core::Puppet,
    hidden: Option<&ayatsuri_core::Puppet>,
    drawn: &[bool],
    c: &ParamController,
    to_screen: &dyn Fn(f32, f32) -> Pos2,
) -> (Option<Pos2>, Option<Pos2>) {
    let at = |pt: &CtrlPoint| {
        let a = pcc::resolve(live.model(), pt)?;
        let by = if drawn.get(a.mesh).copied().unwrap_or(false) { live } else { hidden? };
        let p = pcc::position(by, &a)?;
        Some(to_screen(p[0], p[1]))
    };
    (at(&c.start), c.end.as_ref().and_then(at))
}

/// An arrow from `a` to `b`.
fn arrow(p: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    p.line_segment([a, b], stroke);
    let d = b - a;
    let l = d.length();
    if l < 1.0 {
        return;
    }
    let u = d / l;
    let n = vec2(-u.y, u.x);
    let tip = b;
    let back = tip - u * 9.0;
    p.add(egui::Shape::convex_polygon(
        vec![tip, back + n * 4.5, back - n * 4.5],
        stroke.color,
        Stroke::NONE,
    ));
}

impl EditorUi {
    /// Follow target is on: renders and exports show the following too.
    pub(crate) fn pc_follow(&self) -> bool {
        self.pc.follow
    }

    // ---- edits ----------------------------------------------------------------

    /// Change the scene on show as one undo step (steps sharing `merge`
    /// while the pointer is down fold together), then bring its units in
    /// line. False when there is no scene.
    fn pc_edit(
        &mut self,
        merge: Option<&'static str>,
        f: impl FnOnce(&mut ayatsuri_format::Animation, &ayatsuri_format::Model),
    ) -> bool {
        let Some(s) = &mut self.session else { return false };
        let Some(ai) = scene_of(s) else { return false };
        let model = s.puppet.model();
        let Some(a) = s.animations.get_mut(ai) else { return false };
        self.timeline.remember(ai, a, merge);
        f(a, model);
        pcc::sync_units(a);
        s.modified = true;
        self.anim_applied = f32::NAN;
        true
    }

    pub(super) fn pc_run(&mut self, cmd: PcCmd) {
        match cmd {
            PcCmd::Select(ids) => self.pc.selected = ids,
            PcCmd::Toggle(id) => match self.pc.selected.iter().position(|x| *x == id) {
                Some(i) => {
                    self.pc.selected.remove(i);
                }
                None => self.pc.selected.push(id),
            },
            PcCmd::Delete(ids) => {
                if ids.is_empty() {
                    return;
                }
                self.pc_edit(None, |a, _| {
                    a.controllers.retain(|c| !ids.contains(&c.id));
                    for c in &mut a.controllers {
                        if c.target.as_ref().is_some_and(|t| ids.contains(t)) {
                            c.target = None;
                        }
                    }
                    a.curves.retain(|c| {
                        pcf::weight_curve_of(c).is_none_or(|w| !ids.iter().any(|i| i == w))
                    });
                });
                self.pc.selected.retain(|x| !ids.contains(x));
                log::info!("deleted {} parameter controller(s)", ids.len());
            }
            PcCmd::Lock(ids) => {
                self.pc_edit(None, |a, _| {
                    let all =
                        a.controllers.iter().filter(|c| ids.contains(&c.id)).all(|c| c.locked);
                    for c in &mut a.controllers {
                        if ids.contains(&c.id) {
                            c.locked = !all;
                        }
                    }
                });
                // a locked controller cannot stay picked
                if let Some(a) = self.session.as_ref().and_then(|s| s.animations.get(scene_of(s)?))
                {
                    self.pc
                        .selected
                        .retain(|id| a.controllers.iter().any(|c| &c.id == id && !c.locked));
                }
            }
            PcCmd::SetTarget(id, target) => {
                let target = target.filter(|t| *t != id);
                self.pc_edit(None, |a, _| {
                    if let Some(c) = a.controllers.iter_mut().find(|c| c.id == id) {
                        c.target = target;
                    }
                });
            }
            PcCmd::Add(start, end) => {
                let mut new_id = String::new();
                let name = self.session.as_ref().map(|s| {
                    let mi = s.puppet.model().art_meshes.iter().position(|m| m.id == start.mesh);
                    mi.map(|i| s.mesh_name(i)).unwrap_or_default()
                });
                let name = name.unwrap_or_default();
                self.pc_edit(None, |a, model| {
                    let mi = model.art_meshes.iter().position(|m| m.id == start.mesh);
                    let mut params = mi.map(|i| starting_params(model, i)).unwrap_or_default();
                    if let Some(e) = &end
                        && let Some(ei) = model.art_meshes.iter().position(|m| m.id == e.mesh)
                    {
                        for p in starting_params(model, ei) {
                            if !params.contains(&p) {
                                params.push(p);
                            }
                        }
                    }
                    new_id = pcf::free_id(&a.controllers);
                    let color = COLORS.get(a.controllers.len() % COLORS.len()).copied();
                    a.controllers.push(ParamController {
                        id: new_id.clone(),
                        name,
                        color: color.unwrap_or([0xe0, 0x40, 0x40]),
                        start,
                        end,
                        params,
                        ..ParamController::default()
                    });
                });
                if !new_id.is_empty() {
                    log::info!("added parameter controller {new_id}");
                    self.pc.selected = vec![new_id];
                    self.layout.activate(crate::dock::PanelKind::Inspector);
                }
            }
            PcCmd::Flip => {
                let ids = self.pc.selected.clone();
                self.pc_edit(None, |a, _| {
                    for c in a.controllers.iter_mut().filter(|c| ids.contains(&c.id)) {
                        pcc::flip(c);
                    }
                });
            }
            PcCmd::Split => {
                let ids = self.pc.selected.clone();
                let mut made = Vec::new();
                self.pc_edit(None, |a, _| {
                    for id in &ids {
                        let Some(i) = a.controllers.iter().position(|c| &c.id == id) else {
                            continue;
                        };
                        let Some(c) = a.controllers.get(i).cloned() else { continue };
                        // the start keeps the id (and so its targets and weight)
                        let second = pcf::free_id(&a.controllers);
                        let Some([first, end]) = pcc::split(&c, [c.id.clone(), second]) else {
                            continue;
                        };
                        made.push(end.id.clone());
                        if let Some(slot) = a.controllers.get_mut(i) {
                            *slot = first;
                        }
                        a.controllers.insert(i + 1, end);
                    }
                });
                self.pc.selected.extend(made);
            }
            PcCmd::Join => {
                let ids = self.pc.selected.clone();
                let mut joined = None;
                self.pc_edit(None, |a, _| {
                    let [Some(ia), Some(ib)] = [0, 1].map(|k| {
                        ids.get(k).and_then(|id| a.controllers.iter().position(|c| &c.id == id))
                    }) else {
                        return;
                    };
                    let (Some(ca), Some(cb)) = (a.controllers.get(ia), a.controllers.get(ib))
                    else {
                        return;
                    };
                    let Some(j) = pcc::join(ca, cb) else { return };
                    let gone = cb.id.clone();
                    joined = Some(j.id.clone());
                    if let Some(slot) = a.controllers.get_mut(ia) {
                        *slot = j;
                    }
                    a.controllers.retain(|c| c.id != gone);
                    let keep = joined.clone();
                    for c in &mut a.controllers {
                        if c.target.as_deref() == Some(gone.as_str()) {
                            c.target = keep.clone();
                        }
                    }
                    a.curves.retain(|c| pcf::weight_curve_of(c) != Some(gone.as_str()));
                });
                match joined {
                    Some(id) => self.pc.selected = vec![id],
                    None => set_notice(
                        &mut self.notice,
                        crate::i18n::tr("Pick two single-point controllers to convert."),
                    ),
                }
            }
            PcCmd::Copy => {
                let Some(s) = &self.session else { return };
                let Some(a) = scene_of(s).and_then(|ai| s.animations.get(ai)) else { return };
                let sel = &self.pc.selected;
                self.pc.clip = a
                    .controllers
                    .iter()
                    .filter(|c| sel.is_empty() || sel.contains(&c.id))
                    .cloned()
                    .collect();
                log::info!("copied {} parameter controller(s)", self.pc.clip.len());
            }
            PcCmd::Paste => {
                let clip = self.pc.clip.clone();
                if clip.is_empty() {
                    return;
                }
                let mut pasted = Vec::new();
                self.pc_edit(None, |a, model| {
                    pasted = add_controllers(a, model, clip);
                });
                if !pasted.is_empty() {
                    log::info!("pasted {} parameter controller(s)", pasted.len());
                    self.pc.selected = pasted;
                }
            }
            PcCmd::Export => {
                let Some(s) = &self.session else { return };
                let Some(a) = scene_of(s).and_then(|ai| s.animations.get(ai)) else { return };
                let name = format!("{}.paramctrl3.json", a.name);
                self.pick_async(PickFor::ExportControllers, move || {
                    rfd::FileDialog::new()
                        .add_filter(crate::i18n::tr("Parameter controllers"), &["json"])
                        .set_file_name(name)
                        .save_file()
                });
            }
            PcCmd::Import => {
                self.pick_async(PickFor::ImportControllers, || {
                    rfd::FileDialog::new()
                        .add_filter(crate::i18n::tr("Parameter controllers"), &["json"])
                        .pick_file()
                });
            }
        }
    }

    /// Write the scene's controllers to a picked .paramctrl3.json.
    pub(super) fn pc_export_to(&mut self, path: &std::path::Path) {
        let Some(s) = &self.session else { return };
        let Some(a) = scene_of(s).and_then(|ai| s.animations.get(ai)) else { return };
        let bytes =
            ayatsuri_import::to_paramctrl3(&a.controllers, &a.controller_units, s.puppet.model());
        match std::fs::write(path, bytes) {
            Ok(()) => {
                log::info!("{} controller(s) exported to {}", a.controllers.len(), path.display())
            }
            Err(e) => log::error!("controller export: {e}"),
        }
    }

    /// Read a picked .paramctrl3.json; a scene with controllers asks how.
    pub(super) fn pc_import_from(&mut self, path: &std::path::Path) {
        let Some(s) = &self.session else { return };
        let read = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| {
            ayatsuri_import::from_paramctrl3(&b, s.puppet.model()).map_err(|e| e.to_string())
        });
        let (ctrls, units) = match read {
            Ok(x) => x,
            Err(e) => {
                log::error!("controller import: {e}");
                set_notice(
                    &mut self.notice,
                    crate::i18n::tr("That file holds no parameter controllers."),
                );
                return;
            }
        };
        let has = self
            .session
            .as_ref()
            .and_then(|s| s.animations.get(scene_of(s)?))
            .is_some_and(|a| !a.controllers.is_empty());
        if has {
            self.pc.import_ask = Some((ctrls, units));
        } else {
            self.pc_import(ctrls, units, true);
        }
    }

    fn pc_import(&mut self, ctrls: Vec<ParamController>, units: Vec<CalcUnit>, replace: bool) {
        let n = ctrls.len();
        self.pc_edit(None, |a, model| {
            if replace {
                a.curves.retain(|c| !pcf::is_weight_curve(c));
                a.controllers = ctrls;
                a.controller_units = units;
                pcc::restore(a, model);
            } else {
                add_controllers(a, model, ctrls);
            }
        });
        self.pc.selected.clear();
        log::info!("imported {n} parameter controller(s)");
    }

    // ---- following, every frame --------------------------------------------------

    /// Run after the scene is sampled: put controllers back after a model
    /// change, and with Follow target on apply the following to the view,
    /// from the cache when the frame was solved before.
    pub(super) fn pc_follow_frame(&mut self) {
        let playing = self.anim_playing;
        let started = playing && !self.pc.was_playing;
        self.pc.was_playing = playing;
        let Some(s) = &mut self.session else { return };
        if s.puppet.id() != self.pc.model_seen {
            self.pc.model_seen = s.puppet.id();
            let model = s.puppet.model();
            let mut moved = 0;
            for a in &mut s.animations {
                if pcc::restore(a, model) {
                    moved += 1;
                }
            }
            if moved > 0 {
                log::info!(
                    "parameter controllers put back on the changed model in {moved} scene(s)"
                );
            }
            self.pc.track = TrackCache::default();
        }
        let n = s.puppet.model().parameters.len();
        let now: Vec<f32> = (0..n).map(|i| s.puppet.value(i)).collect();
        let following = scene_of(s)
            .and_then(|ai| s.animations.get(ai))
            .is_some_and(|a| a.controllers.iter().any(|c| c.target.is_some()));
        if !self.pc.follow || !following {
            // following off: what it moved goes back to the plain values
            if !self.pc.track.moved.is_empty() {
                for (i, v) in self.pc.plain(&now).iter().enumerate() {
                    s.puppet.set_value(i, *v);
                }
                s.dirty = true;
            }
            self.pc.track.moved.clear();
            self.pc.track.out.clear();
            return;
        }
        let Some(ai) = scene_of(s) else { return };
        let Some(anim) = s.animations.get(ai) else { return };
        // frames solved for another version of the scene are stale
        let fresh = self.pc.track.scene.as_ref().is_some_and(|(i, a)| *i == ai && a == anim);
        if !fresh {
            self.pc.track.frames.clear();
            self.pc.track.scene = Some((ai, anim.clone()));
            self.pc.track.frame = None;
        }
        let fps = if anim.fps > 0.0 { anim.fps } else { 30.0 };
        let plain = self.pc.plain(&now);
        if started && self.prefs.pctrl.precalc {
            // Calculate collectively before playback: every frame of the
            // play range now, from the values playback will sample
            let (w0, w1) = anim.work_area.unwrap_or((0.0, anim.duration));
            let base = plain.clone();
            let model = s.puppet.model().clone();
            let scratch = self.pc.scratch.of(&s.puppet);
            let f0 = (w0 * fps).round() as i64;
            let f1 = (w1 * fps).round() as i64;
            for f in f0..=f1 {
                let t = f as f32 / fps;
                let mut input = base.clone();
                for (i, p) in model.parameters.iter().enumerate() {
                    if let Some(v) = ayatsuri_core::anim::param_curve(anim, &p.id)
                        .and_then(|c| ayatsuri_core::anim::sample(anim, c, t))
                        && let Some(x) = input.get_mut(i)
                    {
                        *x = v;
                    }
                }
                for (i, v) in input.iter().enumerate() {
                    scratch.set_value(i, *v);
                }
                pcc::track(scratch, anim, t);
                let out = (0..n).map(|i| scratch.value(i)).collect();
                self.pc.track.frames.insert(f, (input, out));
            }
            log::info!("following solved for {} frame(s) before playback", f1 - f0 + 1);
        }
        let frame = (self.anim_time * fps).round() as i64;
        if now == self.pc.track.out && self.pc.track.frame == Some(frame) {
            return;
        }
        let out = match self.pc.track.frames.get(&frame) {
            Some((input, out)) if *input == plain => out.clone(),
            _ => {
                let scratch = self.pc.scratch.of(&s.puppet);
                for (i, v) in plain.iter().enumerate() {
                    scratch.set_value(i, *v);
                }
                pcc::track(scratch, anim, self.anim_time);
                let out: Vec<f32> = (0..n).map(|i| scratch.value(i)).collect();
                self.pc.track.frames.insert(frame, (plain.clone(), out.clone()));
                out
            }
        };
        self.pc.track.moved = (0..n).filter(|&i| out.get(i) != plain.get(i)).collect();
        for (i, v) in out.iter().enumerate() {
            s.puppet.set_value(i, *v);
        }
        s.dirty = true;
        self.pc.track.out = out;
        self.pc.track.input = plain;
        self.pc.track.frame = Some(frame);
    }

    // ---- the view ----------------------------------------------------------------

    /// Controllers on the view: drawn, picked, dragged, added and deleted.
    /// True when the pointer is busy with one, so the selection tool under
    /// it leaves the meshes alone.
    pub(super) fn pc_canvas(&mut self, ui: &mut Ui, cx: &viewport::Scene) -> bool {
        let anim_ws = self.workspace == Workspace::Animation;
        if !anim_ws && self.tool == Tool::ParamController {
            self.tool = Tool::Arrow;
        }
        let Some(s) = &mut self.session else { return false };
        let Some(ai) = scene_of(s).filter(|_| anim_ws && self.mesh_edit.is_none()) else {
            self.pc.drag = None;
            self.pc.new_dir = None;
            // a click with the tool and no scene to put a controller in
            if anim_ws
                && self.tool == Tool::ParamController
                && self.mesh_edit.is_none()
                && cx.resp.clicked()
            {
                set_notice(
                    &mut self.notice,
                    crate::i18n::tr("Open or create a scene on the Timeline to add controllers."),
                );
            }
            return false;
        };
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let c = cx.c;
        let to_model = |p: Pos2| -> [f32; 2] {
            [
                ((p.x - cx.origin.x) / cx.scale - c.origin_x) / c.pixels_per_unit,
                ((p.y - cx.origin.y) / cx.scale - c.origin_y) / c.pixels_per_unit,
            ]
        };
        let vp = cx.vp;
        let pal = theme::pal();
        let Some(anim) = s.animations.get(ai) else { return false };
        let ctrls = anim.controllers.clone();
        self.pc.selected.retain(|id| ctrls.iter().any(|c| &c.id == id));
        let tool_on = self.tool == Tool::ParamController;
        if tool_on && !self.pc.tool_was_on && ctrls.is_empty() && self.pc.mode == PcMode::Select {
            self.pc.mode = PcMode::AddPoint;
        }
        self.pc.tool_was_on = tool_on;
        let view_on = self.pc.shown && (!self.anim_playing || self.prefs.pctrl.playback);
        let mut drawn = vec![false; s.puppet.model().art_meshes.len()];
        for d in s.puppet.drawables() {
            if let Some(x) = drawn.get_mut(d.mesh) {
                *x = true;
            }
        }
        // Display controller even while track is hidden: controllers on
        // meshes the eye hides are placed by the scratch puppet, which
        // evaluates every mesh
        let off_view = ctrls.iter().any(|k| {
            k.points().any(|pt| {
                pcc::resolve(s.puppet.model(), pt)
                    .is_some_and(|a| !drawn.get(a.mesh).copied().unwrap_or(false))
            })
        });
        let hidden = if self.prefs.pctrl.hidden_track && off_view {
            let p = self.pc.scratch.of(&s.puppet);
            p.update();
            Some(&*p)
        } else {
            None
        };
        let pts: Vec<(Option<Pos2>, Option<Pos2>)> =
            ctrls.iter().map(|k| screen_points(&s.puppet, hidden, &drawn, k, &to_screen)).collect();
        let mut cmds: Vec<PcCmd> = Vec::new();
        let mut busy = false;

        // Display rotation deformer: the model's rotation deformers, as the
        // tool draws them for reference
        if tool_on && self.pc.rotation {
            let ink = pal.rotation_red;
            for (di, d) in s.puppet.model().deformers.iter().enumerate() {
                if d.kind.rotation().is_none() {
                    continue;
                }
                let Some(r) = s.puppet.rotation_state(di) else { continue };
                let o = to_screen(r.origin.x, r.origin.y);
                let (sn, cs) = (r.angle - 90.0).to_radians().sin_cos();
                vp.circle_stroke(o, 5.0, Stroke::new(1.5, ink));
                vp.line_segment([o, o + vec2(cs, sn) * 40.0], Stroke::new(1.5, ink));
            }
        }

        // highlight the meshes the hovered, picked or being-picked
        // parameters move
        let hover_id = ui.ctx().data(|d| d.get_temp::<String>(egui::Id::new("pc-hover")));
        let mut light: Vec<usize> = std::mem::take(&mut self.pc.highlight);
        if self.prefs.pctrl.highlight && view_on {
            let model = s.puppet.model();
            for k in ctrls
                .iter()
                .filter(|k| self.pc.selected.contains(&k.id) || hover_id.as_ref() == Some(&k.id))
            {
                light.extend(pcc::param_indices(model, k));
            }
        }
        if !light.is_empty() {
            light.sort_unstable();
            light.dedup();
            let fill = pal.accent.gamma_multiply(0.16);
            for mi in pcc::affected_meshes(s.puppet.model(), &light) {
                if !drawn.get(mi).copied().unwrap_or(false) {
                    continue;
                }
                let Some(g) = s.puppet.mesh_geometry(mi) else { continue };
                let mut mesh = egui::Mesh::default();
                for p in g.positions.as_chunks::<2>().0 {
                    mesh.colored_vertex(to_screen(p[0], p[1]), fill);
                }
                mesh.indices.extend(g.indices.iter().map(|&i| i as u32));
                vp.add(egui::Shape::mesh(mesh));
            }
        }
        ui.ctx().data_mut(|d| d.remove::<String>(egui::Id::new("pc-hover")));

        if view_on {
            // target relationships
            if self.prefs.pctrl.arrows {
                for (k, (sp, ep)) in ctrls.iter().zip(&pts) {
                    let Some(t) = k.target.as_ref() else { continue };
                    let Some(ti) = ctrls.iter().position(|x| &x.id == t) else { continue };
                    let Some((tsp, tep)) = pts.get(ti) else { continue };
                    let from = match (sp, ep) {
                        (Some(a), Some(b)) => Some(a.lerp(*b, 0.5)),
                        (a, _) => *a,
                    };
                    let to = match (tsp, tep) {
                        (Some(a), Some(b)) => Some(a.lerp(*b, 0.5)),
                        (a, _) => *a,
                    };
                    if let (Some(f), Some(t)) = (from, to) {
                        let dir = t - f;
                        let l = dir.length().max(1.0);
                        let off = dir / l * (HANDLE_R + 2.0);
                        arrow(
                            vp,
                            f + off,
                            t - off,
                            Stroke::new(1.5, pal.accent.gamma_multiply(0.8)),
                        );
                    }
                }
            }
            let names = self.prefs.pctrl.names;
            let view = cx.view.shrink(10.0);
            for (k, (sp, ep)) in ctrls.iter().zip(&pts) {
                let picked = self.pc.selected.contains(&k.id);
                let ink = if k.locked { LOCKED } else { color32(k.color) };
                let ring =
                    if picked { Color32::from_rgb(0xff, 0x30, 0x30) } else { Color32::WHITE };
                let draw_point = |p: Pos2, end: bool| {
                    if !view.contains(p) {
                        // off the view: a gray marker struck through, at the edge
                        let q = pos2(
                            p.x.clamp(view.min.x, view.max.x),
                            p.y.clamp(view.min.y, view.max.y),
                        );
                        vp.circle(
                            q,
                            HANDLE_R,
                            LOCKED.gamma_multiply(0.7),
                            Stroke::new(1.0, Color32::WHITE),
                        );
                        vp.line_segment(
                            [q + vec2(-HANDLE_R, HANDLE_R), q + vec2(HANDLE_R, -HANDLE_R)],
                            Stroke::new(1.5, Color32::WHITE),
                        );
                        return;
                    }
                    if end {
                        vp.rect(
                            Rect::from_center_size(p, vec2(HANDLE_R * 1.7, HANDLE_R * 1.7)),
                            2.0,
                            ink,
                            Stroke::new(if picked { 2.0 } else { 1.0 }, ring),
                            StrokeKind::Outside,
                        );
                    } else {
                        vp.circle(
                            p,
                            HANDLE_R,
                            ink,
                            Stroke::new(if picked { 2.0 } else { 1.0 }, ring),
                        );
                    }
                    if picked {
                        // the red frame around a picked controller
                        vp.rect_stroke(
                            Rect::from_center_size(p, vec2(HANDLE_R * 3.4, HANDLE_R * 3.4)),
                            2.0,
                            Stroke::new(1.5, Color32::from_rgb(0xff, 0x30, 0x30)),
                            StrokeKind::Inside,
                        );
                    }
                };
                if let (Some(a), Some(b)) = (sp, ep) {
                    let st = Stroke::new(2.0, ink);
                    vp.line_segment([*a, *b], st);
                }
                if let Some(a) = sp {
                    draw_point(*a, false);
                }
                if let Some(b) = ep {
                    draw_point(*b, true);
                }
                if names && let Some(a) = sp {
                    let col = if pcc::resolves(s.puppet.model(), k) { pal.text } else { LOCKED };
                    let g = vp.layout_no_wrap(k.name.clone(), FontId::proportional(11.0), col);
                    let at = *a + vec2(HANDLE_R + 4.0, -HANDLE_R - 12.0);
                    vp.rect_filled(
                        Rect::from_min_size(at - vec2(3.0, 1.0), g.size() + vec2(6.0, 2.0)),
                        3.0,
                        pal.chrome.gamma_multiply(0.85),
                    );
                    vp.galley(at, g, col);
                }
            }
        }

        // the points answer the pointer while the selection tool or the
        // controller tool is in hand
        let handles_on = view_on && !cx.space && (self.tool == Tool::Arrow || tool_on);
        let shift = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        if handles_on {
            for (k, (sp, ep)) in ctrls.iter().zip(&pts) {
                if k.locked {
                    continue;
                }
                for (handle, at) in [(pcc::Handle::Start, sp), (pcc::Handle::End, ep)] {
                    let Some(at) = *at else { continue };
                    let id =
                        egui::Id::new(("pc-handle", k.id.as_str(), handle == pcc::Handle::End));
                    let r = ui.interact(
                        Rect::from_center_size(at, vec2(HANDLE_R * 2.6, HANDLE_R * 2.6)),
                        id,
                        Sense::click_and_drag(),
                    );
                    if r.hovered() || r.dragged() {
                        busy = true;
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(egui::Id::new("pc-hover"), k.id.clone()));
                        ui.ctx().set_cursor_icon(if r.dragged() {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::Grab
                        });
                    }
                    r.context_menu(|ui| {
                        let ids = if self.pc.selected.contains(&k.id) {
                            self.pc.selected.clone()
                        } else {
                            vec![k.id.clone()]
                        };
                        if ui.button(crate::i18n::tr("Lock/unlock selection")).clicked() {
                            cmds.push(PcCmd::Lock(ids.clone()));
                            ui.close();
                        }
                        if ui.button(crate::i18n::tr("Delete")).clicked() {
                            cmds.push(PcCmd::Delete(ids.clone()));
                            ui.close();
                        }
                        if ui.button(crate::i18n::tr("Copy controllers")).clicked() {
                            cmds.push(PcCmd::Select(ids.clone()));
                            cmds.push(PcCmd::Copy);
                            ui.close();
                        }
                        if k.target.is_some()
                            && ui.button(crate::i18n::tr("Clear target")).clicked()
                        {
                            cmds.push(PcCmd::SetTarget(k.id.clone(), None));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(crate::i18n::tr("Export controllers…")).clicked() {
                            cmds.push(PcCmd::Export);
                            ui.close();
                        }
                        if ui.button(crate::i18n::tr("Import controllers…")).clicked() {
                            cmds.push(PcCmd::Import);
                            ui.close();
                        }
                    });
                    if r.clicked() {
                        match (tool_on, self.pc.mode) {
                            (true, PcMode::Delete) => cmds.push(PcCmd::Delete(vec![k.id.clone()])),
                            (true, PcMode::EditTarget) => {}
                            _ if shift => cmds.push(PcCmd::Toggle(k.id.clone())),
                            _ => cmds.push(PcCmd::Select(vec![k.id.clone()])),
                        }
                    }
                    if r.drag_started() {
                        let grab = match (tool_on, self.pc.mode) {
                            (false, _) => Some(Grab::Solve),
                            (true, PcMode::Select | PcMode::AddPoint | PcMode::AddDirection) => {
                                Some(Grab::Move)
                            }
                            (true, PcMode::EditTarget) => Some(Grab::Target),
                            (true, PcMode::Delete) => None,
                        };
                        if let Some(grab) = grab {
                            if grab == Grab::Solve && k.params.is_empty() {
                                set_notice(
                                    &mut self.notice,
                                    crate::i18n::tr(
                                        "Tick the controller's parameters in Properties first.",
                                    ),
                                );
                            } else if grab == Grab::Solve
                                && self.physics_on
                                && physics_only(s.puppet.model(), &k.params)
                            {
                                // physics writes these every frame, over the drag
                                set_notice(
                                    &mut self.notice,
                                    crate::i18n::tr(
                                        "Physics drives this controller's parameters. Turn Physics off to drag it, or tick parameters physics does not drive.",
                                    ),
                                );
                            }
                            self.timeline.unmerge();
                            self.pc.drag = Some(PcDrag { id: k.id.clone(), handle, grab });
                            if !self.pc.selected.contains(&k.id) {
                                self.pc.selected = vec![k.id.clone()];
                            }
                        }
                    }
                    let ours =
                        self.pc.drag.as_ref().is_some_and(|d| d.id == k.id && d.handle == handle);
                    if ours && r.dragged() {
                        busy = true;
                    }
                    if ours && r.drag_stopped() {
                        let ptr = r.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos()));
                        if let (Some(PcDrag { grab: Grab::Target, id, .. }), Some(ptr)) =
                            (self.pc.drag.take(), ptr)
                        {
                            let under: Vec<String> = ctrls
                                .iter()
                                .zip(&pts)
                                .filter(|(o, _)| o.id != id)
                                .filter(|(_, (a, b))| {
                                    [a, b].iter().any(|p| {
                                        p.is_some_and(|p| p.distance(ptr) <= HANDLE_R * 1.6)
                                    })
                                })
                                .map(|(o, _)| o.id.clone())
                                .collect();
                            match under.len() {
                                0 => cmds.push(PcCmd::SetTarget(id, None)),
                                1 => cmds.push(PcCmd::SetTarget(id, under.into_iter().next())),
                                _ => self.pc.target_pick = Some((id, under, ptr)),
                            }
                        }
                        self.pc.drag = None;
                    }
                }
            }
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.pc.drag = None;
        }

        // a drag in progress, this frame
        let ptr = ui.input(|i| i.pointer.latest_pos());
        if let (Some(d), Some(ptr)) = (&self.pc.drag, ptr) {
            let to = to_model(ptr);
            let k = ctrls.iter().find(|k| k.id == d.id).cloned();
            match (d.grab, k) {
                (Grab::Solve, Some(k)) if !k.params.is_empty() => {
                    let scratch = self.pc.scratch.of(&s.puppet);
                    let out = pcc::drag(scratch, &k, d.handle, to, 8);
                    let fps = s
                        .animations
                        .get(ai)
                        .map_or(30.0, |a| if a.fps > 0.0 { a.fps } else { 30.0 });
                    let t = (self.anim_time * fps).round() / fps;
                    let ids: Vec<(String, f32)> = out
                        .iter()
                        .filter_map(|&(pi, v)| {
                            s.puppet.model().parameters.get(pi).map(|p| (p.id.clone(), v))
                        })
                        .collect();
                    for &(pi, v) in &out {
                        s.puppet.set_value(pi, v);
                    }
                    if let Some(a) = s.animations.get_mut(ai) {
                        self.timeline.remember(ai, a, Some("pctrl-drag"));
                        for (id, v) in &ids {
                            if let Some(c) = ayatsuri_core::anim::curve_mut(
                                a,
                                ayatsuri_format::CurveTarget::Parameter,
                                id,
                            ) {
                                ayatsuri_core::anim::set_key(
                                    c,
                                    t,
                                    *v,
                                    fps,
                                    ayatsuri_format::Interp::Auto,
                                );
                            }
                        }
                    }
                    s.dirty = true;
                    s.modified = true;
                    self.anim_applied = self.anim_time;
                    // following must start over from the new keys
                    self.pc.track.out.clear();
                    busy = true;
                }
                (Grab::Move, Some(k)) => {
                    let pt = match d.handle {
                        pcc::Handle::Start => Some(&k.start),
                        pcc::Handle::End => k.end.as_ref(),
                    };
                    let mi = pt.and_then(|pt| {
                        s.puppet.model().art_meshes.iter().position(|m| m.id == pt.mesh)
                    });
                    if let Some(new) = mi.and_then(|mi| pcc::attach_at(&s.puppet, mi, to))
                        && pt != Some(&new)
                        && let Some(a) = s.animations.get_mut(ai)
                    {
                        self.timeline.remember(ai, a, Some("pctrl-move"));
                        if let Some(c) = a.controllers.iter_mut().find(|c| c.id == k.id) {
                            match d.handle {
                                pcc::Handle::Start => c.start = new,
                                pcc::Handle::End => c.end = Some(new),
                            }
                        }
                        s.modified = true;
                    }
                    busy = true;
                }
                (Grab::Target, Some(_)) => {
                    let from =
                        ctrls.iter().position(|k| k.id == d.id).and_then(|i| pts.get(i)).and_then(
                            |(a, b)| match (a, b) {
                                (Some(a), Some(b)) => Some(a.lerp(*b, 0.5)),
                                (a, _) => *a,
                            },
                        );
                    if let Some(f) = from {
                        arrow(vp, f, ptr, Stroke::new(2.0, pal.accent));
                    }
                    busy = true;
                }
                _ => {}
            }
        }

        // the tool's own clicks and drags on the model
        let resp = cx.resp;
        if tool_on && !cx.space && !busy {
            let hit = |s: &Session,
                       alpha: &mut AlphaPages,
                       p: Pos2,
                       locked: &std::collections::HashSet<usize>| {
                let [ux, uy] = to_model(p);
                hit_visible(s, alpha, ux, uy, &|m| locked.contains(&m))
                    .and_then(|mi| pcc::attach_at(&s.puppet, mi, [ux, uy]))
            };
            match self.pc.mode {
                PcMode::AddPoint if resp.clicked() => {
                    if let Some(p) = resp.interact_pointer_pos() {
                        match hit(s, &mut self.pick_alpha, p, &self.mesh_locked) {
                            Some(pt) => cmds.push(PcCmd::Add(pt, None)),
                            None => set_notice(
                                &mut self.notice,
                                crate::i18n::tr("Click an art mesh to put a controller on it."),
                            ),
                        }
                    }
                }
                PcMode::AddDirection => {
                    if resp.drag_started()
                        && let Some(p) = ui.input(|i| i.pointer.press_origin())
                    {
                        self.pc.new_dir =
                            hit(s, &mut self.pick_alpha, p, &self.mesh_locked).map(|pt| (pt, p));
                        if self.pc.new_dir.is_none() {
                            set_notice(
                                &mut self.notice,
                                crate::i18n::tr("Start the drag on an art mesh."),
                            );
                        }
                    }
                    if let (Some((_, from)), Some(p)) = (&self.pc.new_dir, ptr) {
                        arrow(vp, *from, p, Stroke::new(2.0, pal.accent));
                    }
                    if resp.drag_stopped()
                        && let Some((start, _)) = self.pc.new_dir.take()
                        && let Some(p) = ptr
                    {
                        match hit(s, &mut self.pick_alpha, p, &self.mesh_locked) {
                            Some(end) => cmds.push(PcCmd::Add(start, Some(end))),
                            None => set_notice(
                                &mut self.notice,
                                crate::i18n::tr("End the drag on an art mesh of the same model."),
                            ),
                        }
                    }
                }
                PcMode::Select | PcMode::Delete | PcMode::EditTarget
                    if resp.clicked() && !shift =>
                {
                    // Select only picks controllers: say how to add one
                    if self.pc.mode == PcMode::Select
                        && let Some(p) = resp.interact_pointer_pos()
                        && hit(s, &mut self.pick_alpha, p, &self.mesh_locked).is_some()
                    {
                        set_notice(
                            &mut self.notice,
                            crate::i18n::tr(
                                "To add a controller, pick Add single-point or Add direction controller in Tool Details.",
                            ),
                        );
                    }
                    cmds.push(PcCmd::Select(Vec::new()));
                }
                _ => {}
            }
            busy = true;
        }

        // a plain click off the controllers with the selection tool lets go
        // of them, as a click off a mesh does
        if self.tool == Tool::Arrow && resp.clicked() && !busy && !shift {
            cmds.push(PcCmd::Select(Vec::new()));
        }

        // Edit target dropped where several controllers overlap: choose one
        if let Some((from, under, at)) = self.pc.target_pick.clone() {
            let mut close = false;
            egui::Area::new(egui::Id::new("pc-target-pick"))
                .fixed_pos(at + vec2(8.0, 8.0))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.weak(crate::i18n::tr("Target"));
                        for id in &under {
                            let name = ctrls
                                .iter()
                                .find(|k| &k.id == id)
                                .map_or(id.as_str(), |k| k.name.as_str());
                            if ui.button(name).clicked() {
                                cmds.push(PcCmd::SetTarget(from.clone(), Some(id.clone())));
                                close = true;
                            }
                        }
                        if ui.button(crate::i18n::tr("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            if close || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.pc.target_pick = None;
            }
        }

        for cmd in cmds {
            self.pc_run(cmd);
        }
        busy
    }

    /// The buttons at the bottom of the view in the Animation workspace:
    /// Follow target, show/hide controllers, display settings.
    pub(super) fn pc_view_buttons(&mut self, ui: &mut Ui) {
        if self.workspace != Workspace::Animation {
            return;
        }
        ui.separator();
        let follow = ui
            .selectable_label(self.pc.follow, crate::i18n::tr("Follow target"))
            .on_hover_text(crate::i18n::tr(
                "Apply parameter controllers' following to the view (calculation results)",
            ));
        if follow.clicked() {
            self.pc.follow = !self.pc.follow;
            self.anim_applied = f32::NAN;
        }
        let eye = if self.pc.shown {
            egui_phosphor::regular::EYE
        } else {
            egui_phosphor::regular::EYE_SLASH
        };
        if ui
            .selectable_label(self.pc.shown, eye)
            .on_hover_text(crate::i18n::tr("Show or hide parameter controllers"))
            .clicked()
        {
            self.pc.shown = !self.pc.shown;
        }
        if ui
            .button(egui_phosphor::regular::GEAR_SIX)
            .on_hover_text(crate::i18n::tr("Parameter controller display settings"))
            .clicked()
        {
            self.pc.display_dlg = true;
        }
    }

    // ---- Tool Details ----------------------------------------------------------------

    pub(super) fn td_param_ctrl(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (mode, glyph, tip) in [
                (PcMode::Select, egui_phosphor::regular::CURSOR, "Select/move controller"),
                (
                    PcMode::AddPoint,
                    egui_phosphor::regular::CROSSHAIR,
                    "Add single-point controller",
                ),
                (
                    PcMode::AddDirection,
                    egui_phosphor::regular::ARROW_UP_RIGHT,
                    "Add direction controller",
                ),
                (PcMode::Delete, egui_phosphor::regular::ERASER, "Delete controller"),
                (PcMode::EditTarget, egui_phosphor::regular::TARGET, "Edit target"),
            ] {
                let on = self.pc.mode == mode;
                let r = ui
                    .selectable_label(on, egui::RichText::new(glyph).size(16.0))
                    .on_hover_text(crate::i18n::tr(tip));
                if r.clicked() {
                    self.pc.mode = mode;
                }
            }
        });
        ui.checkbox(&mut self.pc.rotation, crate::i18n::tr("Display rotation deformer"));
        ui.add_space(6.0);
        let help = match self.pc.mode {
            PcMode::Select => {
                "Click a controller to select it (Shift adds). Drag one to move where it sits on its art mesh."
            }
            PcMode::AddPoint => {
                "Click the model: a controller goes on the frontmost art mesh under the click. Hide parts in front to reach one behind."
            }
            PcMode::AddDirection => {
                "Drag on the model: the start goes where the drag starts, the end where it ends."
            }
            PcMode::Delete => "Click a controller to delete it.",
            PcMode::EditTarget => {
                "Drag from a controller onto the one it should follow. Dropping on empty space clears its target."
            }
        };
        ui.label(egui::RichText::new(crate::i18n::tr(help)).color(theme::pal().text_faint));
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(crate::i18n::tr(
                "With the selection tool, dragging a controller moves its parameters and keys them at the playhead.",
            ))
            .color(theme::pal().text_faint),
        );
    }

    // ---- Inspector ---------------------------------------------------------------------

    /// The Inspector for the picked controller; true when it showed one.
    pub(super) fn pc_inspector(&mut self, ui: &mut Ui) -> bool {
        if self.workspace != Workspace::Animation || self.pc.selected.is_empty() {
            return false;
        }
        let Some(s) = &self.session else { return false };
        let Some(ai) = scene_of(s) else { return false };
        let Some(a) = s.animations.get(ai) else { return false };
        let Some(c) = self
            .pc
            .selected
            .first()
            .and_then(|id| a.controllers.iter().find(|c| &c.id == id))
            .cloned()
        else {
            return false;
        };
        let model = s.puppet.model();
        let scene_name = a.name.clone();
        let others: Vec<(String, String)> = a
            .controllers
            .iter()
            .filter(|o| o.id != c.id)
            .map(|o| (o.id.clone(), o.name.clone()))
            .collect();
        let unit: Vec<String> = pcc::unit_of(a, &c.id)
            .and_then(|u| a.controller_units.get(u))
            .map(|u| {
                u.controllers
                    .iter()
                    .filter_map(|id| {
                        a.controllers.iter().find(|o| &o.id == id).map(|o| o.name.clone())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mesh_label = |pt: &CtrlPoint| -> (String, bool) {
            match model.art_meshes.iter().position(|m| m.id == pt.mesh) {
                Some(mi) => (s.mesh_name(mi), pcc::resolve(model, pt).is_some()),
                None => (pt.mesh.clone(), false),
            }
        };
        let start_label = mesh_label(&c.start);
        let end_label = c.end.as_ref().map(mesh_label);
        let meshes: Vec<(usize, String)> =
            (0..model.art_meshes.len()).map(|mi| (mi, s.mesh_name(mi))).collect();
        let allowed = pcc::allowed_params(model, &c);
        let param_rows: Vec<(usize, String, String)> = allowed
            .iter()
            .filter_map(|&pi| {
                let p = model.parameters.get(pi)?;
                let name = s
                    .param_names
                    .get(pi)
                    .filter(|n| !n.is_empty())
                    .cloned()
                    .unwrap_or_else(|| p.id.clone());
                Some((pi, p.id.clone(), name))
            })
            .collect();
        let point_pos =
            |pt: &CtrlPoint| pcc::resolve(model, pt).and_then(|at| pcc::position(&s.puppet, &at));
        let start_pos = point_pos(&c.start);
        let end_pos = c.end.as_ref().and_then(point_pos);

        let mut next = c.clone();
        let mut reattach: Option<(u8, usize)> = None;
        let mut open_units = false;
        let mut hover_params: Option<Vec<usize>> = None;
        let faint = |t: &str| egui::RichText::new(t).color(theme::pal().text_faint).size(11.0);
        ui.label(egui::RichText::new(crate::i18n::tr("Parameter Controller")).strong());
        if self.pc.selected.len() > 1 {
            ui.weak(crate::i18n::trf(
                "{n} controllers selected",
                &[("n", &self.pc.selected.len())],
            ));
        }
        crate::windows::form(ui, "pc-inspector", |ui| {
            ui.label(faint(crate::i18n::tr("Name")));
            ui.text_edit_singleline(&mut next.name);
            ui.end_row();
            ui.label(faint(crate::i18n::tr("Color")));
            ui.color_edit_button_srgb(&mut next.color);
            ui.end_row();
            ui.label(faint(crate::i18n::tr("Selection lock")));
            ui.checkbox(&mut next.locked, "");
            ui.end_row();
            ui.label(faint(crate::i18n::tr("Track")));
            ui.label(&scene_name);
            ui.end_row();
            let mut point_row =
                |ui: &mut Ui, label: &str, (name, ok): &(String, bool), which: u8| {
                    ui.label(faint(label));
                    ui.horizontal(|ui| {
                        let text = egui::RichText::new(name);
                        ui.label(if *ok { text } else { text.color(LOCKED) });
                        ui.menu_button(crate::i18n::tr("Change"), |ui| {
                            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                for (mi, n) in &meshes {
                                    if ui.button(n).clicked() {
                                        reattach = Some((which, *mi));
                                        ui.close();
                                    }
                                }
                            });
                        });
                    });
                    ui.end_row();
                };
            match &end_label {
                None => point_row(ui, crate::i18n::tr("ArtMesh"), &start_label, 0),
                Some(e) => {
                    point_row(ui, crate::i18n::tr("Start point"), &start_label, 0);
                    point_row(ui, crate::i18n::tr("End point"), e, 1);
                }
            }
            ui.label(faint(crate::i18n::tr("Target")));
            let shown = next
                .target
                .as_ref()
                .and_then(|t| others.iter().find(|(id, _)| id == t))
                .map_or_else(|| crate::i18n::tr("(none)").to_string(), |(_, n)| n.clone());
            egui::ComboBox::from_id_salt("pc-target").selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut next.target, None, crate::i18n::tr("(none)"));
                for (id, name) in &others {
                    ui.selectable_value(&mut next.target, Some(id.clone()), name);
                }
            });
            ui.end_row();
            ui.label(faint(crate::i18n::tr("Automatic grouping")));
            ui.checkbox(&mut next.auto_unit, "");
            ui.end_row();
            ui.label(faint(crate::i18n::tr("Extend Direction Controller")));
            ui.checkbox(&mut next.extend, "");
            ui.end_row();
        });
        let header = egui::CollapsingHeader::new(crate::i18n::trf(
            "Parameters ({n})",
            &[("n", &next.params.len())],
        ))
        .id_salt(("pc-params", c.id.as_str()))
        .default_open(next.params.is_empty())
        .show(ui, |ui| {
            if param_rows.is_empty() {
                ui.weak(crate::i18n::tr("No parameter can deform this art mesh."));
            }
            for (pi, id, name) in &param_rows {
                let mut on = next.params.contains(id);
                let r = ui.checkbox(&mut on, name);
                if r.hovered() {
                    hover_params = Some(vec![*pi]);
                }
                if r.changed() {
                    if on {
                        next.params.push(id.clone());
                    } else {
                        next.params.retain(|p| p != id);
                    }
                }
            }
        });
        if header.header_response.hovered()
            || header.body_response.as_ref().is_some_and(|b| b.hovered())
        {
            let chosen: Vec<usize> = param_rows
                .iter()
                .filter(|(_, id, _)| next.params.contains(id))
                .map(|(pi, ..)| *pi)
                .collect();
            hover_params.get_or_insert(chosen);
        }
        ui.add_space(4.0);
        ui.label(faint(crate::i18n::tr("Calculation Unit")));
        ui.label(unit.join(", "));
        if ui.button(crate::i18n::tr("Calculation unit settings…")).clicked() {
            open_units = true;
        }

        if let Some(p) = hover_params {
            self.pc.highlight = p;
        }
        if open_units {
            self.pc.units_dlg = true;
        }
        if let Some((which, mi)) = reattach
            && let Some(s) = &self.session
        {
            let at = if which == 0 { start_pos } else { end_pos };
            let at = at.or_else(|| {
                let g = s.puppet.mesh_geometry(mi)?;
                let (pos, _) = g.positions.as_chunks::<2>();
                let n = pos.len().max(1) as f32;
                let sum = pos.iter().fold([0.0f32; 2], |acc, p| [acc[0] + p[0], acc[1] + p[1]]);
                Some([sum[0] / n, sum[1] / n])
            });
            if let Some(pt) = at.and_then(|at| pcc::attach_at(&s.puppet, mi, at)) {
                if which == 0 {
                    next.start = pt;
                } else {
                    next.end = Some(pt);
                }
            }
        }
        if next != c {
            let merge = if next.name != c.name {
                Some("pctrl-name")
            } else if next.color != c.color {
                Some("pctrl-color")
            } else {
                None
            };
            let id = c.id.clone();
            self.pc_edit(merge, |a, _| {
                if let Some(slot) = a.controllers.iter_mut().find(|x| x.id == id) {
                    *slot = next;
                }
            });
            if self
                .session
                .as_ref()
                .and_then(|s| s.animations.get(scene_of(s)?))
                .is_some_and(|a| a.controllers.iter().any(|x| x.id == id && x.locked))
            {
                self.pc.selected.retain(|x| *x != id);
            }
        }
        ui.separator();
        true
    }

    // ---- menus ---------------------------------------------------------------------------

    /// Animation > Parameter Controller.
    pub(super) fn pc_menu(&mut self, ui: &mut Ui) {
        let scene = self.session.as_ref().and_then(|s| {
            let a = s.animations.get(scene_of(s)?)?;
            let picked: Vec<&ParamController> =
                a.controllers.iter().filter(|c| self.pc.selected.contains(&c.id)).collect();
            Some((
                picked.iter().any(|c| c.is_direction()),
                picked.len() == 2 && picked.iter().all(|c| !c.is_direction()),
                !a.controllers.is_empty(),
            ))
        });
        let has_scene = scene.is_some();
        let (dir, two, any) = scene.unwrap_or((false, false, false));
        let mut cmd = None;
        if ui
            .add(
                egui::Button::new(crate::i18n::tr("Parameter Controller Tool"))
                    .shortcut_text(self.sc("tool-param-controller")),
            )
            .clicked()
        {
            self.choose_tool(Tool::ParamController);
            ui.close();
        }
        ui.separator();
        if ui
            .add_enabled(dir, egui::Button::new(crate::i18n::tr("Flip direction controller")))
            .clicked()
        {
            cmd = Some(PcCmd::Flip);
        }
        if ui
            .add_enabled(
                dir,
                egui::Button::new(crate::i18n::tr(
                    "Convert direction controller to two single-point controllers",
                )),
            )
            .clicked()
        {
            cmd = Some(PcCmd::Split);
        }
        if ui
            .add_enabled(
                two,
                egui::Button::new(crate::i18n::tr(
                    "Convert two single-point controllers into a direction controller",
                )),
            )
            .clicked()
        {
            cmd = Some(PcCmd::Join);
        }
        ui.separator();
        if ui
            .add_enabled(any, egui::Button::new(crate::i18n::tr("Calculation unit settings…")))
            .clicked()
        {
            self.pc.units_dlg = true;
            ui.close();
        }
        if ui
            .add(
                egui::Button::selectable(self.pc.follow, crate::i18n::tr("Follow target"))
                    .shortcut_text(self.sc("pctrl-follow-target")),
            )
            .clicked()
        {
            self.pc.follow = !self.pc.follow;
            self.anim_applied = f32::NAN;
            ui.close();
        }
        if ui
            .checkbox(
                &mut self.prefs.pctrl.precalc,
                crate::i18n::tr("Calculate collectively before playback"),
            )
            .changed()
        {
            self.prefs.save();
        }
        if ui.button(crate::i18n::tr("Display settings…")).clicked() {
            self.pc.display_dlg = true;
            ui.close();
        }
        ui.separator();
        if ui.add_enabled(any, egui::Button::new(crate::i18n::tr("Copy controllers"))).clicked() {
            cmd = Some(PcCmd::Copy);
        }
        if ui
            .add_enabled(
                has_scene && !self.pc.clip.is_empty(),
                egui::Button::new(crate::i18n::tr("Paste controllers")),
            )
            .clicked()
        {
            cmd = Some(PcCmd::Paste);
        }
        if ui.add_enabled(any, egui::Button::new(crate::i18n::tr("Export controllers…"))).clicked()
        {
            cmd = Some(PcCmd::Export);
        }
        if ui
            .add_enabled(has_scene, egui::Button::new(crate::i18n::tr("Import controllers…")))
            .clicked()
        {
            cmd = Some(PcCmd::Import);
        }
        if let Some(c) = cmd {
            ui.close();
            self.pc_run(c);
        }
    }

    /// Animation > Track: baking the controllers.
    pub(super) fn pc_track_menu(&mut self, ui: &mut Ui) {
        let any = self
            .session
            .as_ref()
            .and_then(|s| s.animations.get(scene_of(s)?))
            .is_some_and(|a| !a.controllers.is_empty());
        if ui
            .add_enabled(
                any,
                egui::Button::new(crate::i18n::tr("Animation baking of parameter controllers…")),
            )
            .on_hover_text(crate::i18n::tr(
                "Write the controllers' following as parameter keys and remove the controllers.",
            ))
            .clicked()
        {
            self.pc.bake_dlg = Some(true);
            ui.close();
        }
    }

    // ---- dialogs -------------------------------------------------------------------------

    pub(super) fn pc_windows(&mut self, ctx: &egui::Context) {
        self.pc_display_window(ctx);
        self.pc_units_window(ctx);
        self.pc_bake_window(ctx);
        self.pc_import_window(ctx);
    }

    fn pc_display_window(&mut self, ctx: &egui::Context) {
        if !self.pc.display_dlg {
            return;
        }
        let mut open = true;
        let mut changed = false;
        crate::windows::Dialog::new(crate::i18n::tr("Parameter Controller Display Settings"))
            .open(&mut open)
            .width(340.0)
            .show(ctx, |ui| {
                let d = &mut self.prefs.pctrl;
                changed |= ui.checkbox(&mut d.names, crate::i18n::tr("Name")).changed();
                changed |=
                    ui.checkbox(&mut d.arrows, crate::i18n::tr("Target relationship")).changed();
                changed |= ui
                    .checkbox(&mut d.highlight, crate::i18n::tr("Highlight affected ArtMesh"))
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut d.playback,
                        crate::i18n::tr("Display controller during playback"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut d.hidden_track,
                        crate::i18n::tr("Display controller even while track is hidden"),
                    )
                    .changed();
            });
        if changed {
            self.prefs.save();
        }
        self.pc.display_dlg = open;
    }

    fn pc_units_window(&mut self, ctx: &egui::Context) {
        if !self.pc.units_dlg {
            return;
        }
        let Some(s) = &self.session else {
            self.pc.units_dlg = false;
            return;
        };
        let Some(ai) = scene_of(s) else {
            self.pc.units_dlg = false;
            return;
        };
        let Some(a) = s.animations.get(ai).cloned() else { return };
        let model_ok = |c: &ParamController| pcc::resolves(s.puppet.model(), c);
        let name_of = |id: &str| {
            a.controllers.iter().find(|c| c.id == id).map(|c| (c.name.clone(), model_ok(c)))
        };
        let hints = pcc::hints(&a);
        let mut open = true;
        let mut next_units = a.controller_units.clone();
        let mut auto = false;
        let mut delete: Option<Vec<String>> = None;
        let mut row = self.pc.units_row.filter(|&r| r < next_units.len());
        let mut show_track = self.pc.units_track;
        crate::windows::Dialog::new(crate::i18n::tr("Calculation Unit Settings"))
            .open(&mut open)
            .resizable(vec2(620.0, 360.0), vec2(460.0, 220.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    egui::Grid::new("pc-units").striped(true).show(ui, |ui| {
                        let mut heads = vec!["Valid", "Order"];
                        if show_track {
                            heads.push("Track");
                        }
                        heads.extend(["Calculating controller", "Target", "Hint"]);
                        for h in heads {
                            ui.weak(crate::i18n::tr(h));
                        }
                        ui.end_row();
                        for (i, u) in next_units.iter_mut().enumerate() {
                            ui.checkbox(&mut u.valid, "");
                            if ui.selectable_label(row == Some(i), (i + 1).to_string()).clicked() {
                                row = Some(i);
                            }
                            if show_track {
                                ui.label(&a.name);
                            }
                            let members: Vec<&ParamController> = u
                                .controllers
                                .iter()
                                .filter_map(|id| a.controllers.iter().find(|c| &c.id == id))
                                .collect();
                            let calc: Vec<egui::RichText> = members
                                .iter()
                                .map(|c| {
                                    let t = egui::RichText::new(&c.name);
                                    if model_ok(c) { t } else { t.color(LOCKED) }
                                })
                                .collect();
                            let r = ui.horizontal(|ui| {
                                for t in calc {
                                    ui.label(t);
                                }
                            });
                            if r.response.interact(Sense::click()).clicked() {
                                row = Some(i);
                            }
                            let targets: Vec<String> = members
                                .iter()
                                .filter_map(|c| c.target.as_deref().and_then(name_of).map(|(n, _)| n))
                                .collect();
                            ui.label(if targets.is_empty() { "-".to_string() } else { targets.join(", ") });
                            let hs = hints.get(i).cloned().unwrap_or_default();
                            if hs.is_empty() {
                                ui.label("");
                            } else {
                                let fixable = hs.iter().all(|h| h.fixable);
                                let col = if fixable {
                                    Color32::from_rgb(0x40, 0xc0, 0x60)
                                } else {
                                    Color32::from_rgb(0xe0, 0x40, 0x40)
                                };
                                let tip: Vec<String> = hs
                                    .iter()
                                    .map(|h| match h.kind {
                                        pcc::HintKind::Overwritten => crate::i18n::trf(
                                            "Unit {n} is calculated later and overwrites a parameter of this one.",
                                            &[("n", &(h.other + 1))],
                                        ),
                                        pcc::HintKind::TargetLater => crate::i18n::trf(
                                            "A target is moved by unit {n}, calculated after this one.",
                                            &[("n", &(h.other + 1))],
                                        ),
                                    })
                                    .collect();
                                let note = if fixable {
                                    crate::i18n::tr("Reordering gives the recommended result.")
                                } else {
                                    crate::i18n::tr("Reordering cannot give the recommended result.")
                                };
                                ui.label(egui::RichText::new("●").color(col))
                                    .on_hover_text(format!("{}\n{note}", tip.join("\n")));
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let can_up = row.is_some_and(|r| r > 0);
                    let can_down = row.is_some_and(|r| r + 1 < next_units.len());
                    if ui.add_enabled(can_up, egui::Button::new(crate::i18n::tr("Up"))).clicked()
                        && let Some(r) = row
                    {
                        next_units.swap(r, r - 1);
                        row = Some(r - 1);
                    }
                    if ui.add_enabled(can_down, egui::Button::new(crate::i18n::tr("Down"))).clicked()
                        && let Some(r) = row
                    {
                        next_units.swap(r, r + 1);
                        row = Some(r + 1);
                    }
                    if ui
                        .button(crate::i18n::tr("Automatic"))
                        .on_hover_text(crate::i18n::tr("Reorder the units so as few hints as possible remain"))
                        .clicked()
                    {
                        auto = true;
                    }
                    if ui.add_enabled(row.is_some(), egui::Button::new(crate::i18n::tr("Delete"))).clicked()
                        && let Some(u) = row.and_then(|r| next_units.get(r))
                    {
                        delete = Some(u.controllers.clone());
                        row = None;
                    }
                    ui.separator();
                    ui.checkbox(&mut show_track, crate::i18n::tr("Display track name"));
                });
            });
        self.pc.units_row = row;
        self.pc.units_track = show_track;
        self.pc.units_dlg = open;
        if next_units != a.controller_units || auto {
            self.pc_edit(None, |a, _| {
                a.controller_units = next_units;
                if auto {
                    pcc::auto_order(a);
                }
            });
        }
        if let Some(ids) = delete {
            self.pc_run(PcCmd::Delete(ids));
        }
    }

    fn pc_bake_window(&mut self, ctx: &egui::Context) {
        let Some(mut dup) = self.pc.bake_dlg else { return };
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        crate::windows::Dialog::new(crate::i18n::tr("Animation baking of parameter controllers"))
            .open(&mut open)
            .width(420.0)
            .show(ctx, |ui| {
                ui.radio_value(&mut dup, true, crate::i18n::tr("Bake after duplicating the scene"));
                ui.radio_value(&mut dup, false, crate::i18n::tr("Bake without duplicating"));
                ui.add_space(4.0);
                ui.weak(crate::i18n::tr(
                    "The following is written as parameter keys and every controller is removed from the scene. Duplicating keeps the scene as it was under the name <scene>_COPY.",
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    go = ui.button(crate::i18n::tr("OK")).clicked();
                    cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                });
            });
        self.pc.bake_dlg = (open && !go && !cancel).then_some(dup);
        if !go {
            return;
        }
        let Some(s) = &mut self.session else { return };
        let Some(ai) = scene_of(s) else { return };
        let Some(a) = s.animations.get(ai).cloned() else { return };
        let scratch = self.pc.scratch.of(&s.puppet);
        let baked = pcc::bake(scratch, &a);
        if dup {
            let mut name = format!("{}_COPY", a.name);
            let mut n = 2;
            while s.animations.iter().any(|x| x.name == name) {
                name = format!("{}_COPY{n}", a.name);
                n += 1;
            }
            let copy = ayatsuri_format::Animation { name, ..a.clone() };
            s.animations.push(copy);
        }
        if let Some(slot) = s.animations.get_mut(ai) {
            self.timeline.remember(ai, slot, None);
            *slot = baked;
        }
        s.modified = true;
        self.anim_applied = f32::NAN;
        self.pc.selected.clear();
        self.pc.track = TrackCache::default();
        log::info!("parameter controllers baked into {}", a.name);
    }

    fn pc_import_window(&mut self, ctx: &egui::Context) {
        if self.pc.import_ask.is_none() {
            return;
        }
        let mut open = true;
        let mut cancel = false;
        let mut pick: Option<bool> = None;
        crate::windows::Dialog::new(crate::i18n::tr("Import controllers"))
            .open(&mut open)
            .width(380.0)
            .show(ctx, |ui| {
                ui.label(crate::i18n::tr("This track already has parameter controllers. How should the imported ones be added?"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Replace")).clicked() {
                        pick = Some(true);
                    }
                    if ui.button(crate::i18n::tr("Append")).clicked() {
                        pick = Some(false);
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if let Some(replace) = pick
            && let Some((ctrls, units)) = self.pc.import_ask.take()
        {
            self.pc_import(ctrls, units, replace);
        } else if !open || cancel {
            self.pc.import_ask = None;
        }
    }
}

/// Add controllers to a scene: ids that clash get fresh ones (targets
/// among them follow), targets to controllers the scene lacks are
/// dropped, and points are put back on this model. Returns the new ids.
fn add_controllers(
    a: &mut ayatsuri_format::Animation,
    model: &ayatsuri_format::Model,
    add: Vec<ParamController>,
) -> Vec<String> {
    let mut renamed: Vec<(String, String)> = Vec::new();
    let mut fresh = Vec::new();
    for mut c in add {
        let id = if a.controllers.iter().any(|x| x.id == c.id) {
            pcf::free_id(&a.controllers)
        } else {
            c.id.clone()
        };
        renamed.push((c.id.clone(), id.clone()));
        c.id = id.clone();
        for pt in std::iter::once(&mut c.start).chain(c.end.as_mut()) {
            pcc::restore_point(model, pt);
        }
        a.controllers.push(c);
        fresh.push(id);
    }
    for c in a.controllers.iter_mut().filter(|c| fresh.contains(&c.id)) {
        c.target = c.target.take().and_then(|t| {
            renamed.iter().find(|(old, _)| *old == t).map(|(_, new)| new.clone()).or(Some(t))
        });
    }
    let ids: Vec<String> = a.controllers.iter().map(|c| c.id.clone()).collect();
    for c in &mut a.controllers {
        if c.target.as_ref().is_some_and(|t| !ids.contains(t)) {
            c.target = None;
        }
    }
    fresh
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(id: &str, target: Option<&str>) -> ParamController {
        ParamController {
            id: id.into(),
            name: id.into(),
            start: CtrlPoint { mesh: "M".into(), ..CtrlPoint::default() },
            target: target.map(str::to_string),
            ..ParamController::default()
        }
    }

    /// The tester's rig: bangs in an unkeyed warp inside a warp keyed on
    /// ParamAngleX; ParamHairFront is a physics output.
    fn bangs_model() -> ayatsuri_format::Model {
        use ayatsuri_format::model::{
            ArtMesh, BindingAxis, Deformer, DeformerKind, Parameter, PhysicsGroup, PhysicsOutput,
            PhysicsRange, PhysicsRig, WarpData,
        };
        let mut m = ayatsuri_format::Model::new();
        for id in ["ParamAngleX", "ParamHairFront"] {
            m.parameters.push(Parameter {
                id: id.into(),
                min: -30.0,
                max: 30.0,
                default: 0.0,
                repeat: false,
                decimals: 1,
                blend_shape: false,
            });
        }
        let warp = |id: &str, parent: Option<u32>, keyed: bool| Deformer {
            id: id.into(),
            parent_part: None,
            parent_deformer: parent,
            visible: true,
            enabled: true,
            binding: ayatsuri_format::model::Binding {
                axes: if keyed {
                    vec![BindingAxis { parameter: 0, keys: vec![-30.0, 30.0] }]
                } else {
                    Vec::new()
                },
                ..Default::default()
            },
            kind: DeformerKind::Warp(WarpData {
                rows: 1,
                cols: 1,
                quad: false,
                opacities: vec![1.0],
                positions: vec![0.0; 8],
            }),
            multiply: Vec::new(),
            screen: Vec::new(),
            blend_shapes: Vec::new(),
        };
        m.deformers.push(warp("Head", None, true));
        m.deformers.push(warp("Bangs", Some(0), false));
        m.art_meshes.push(ArtMesh {
            id: "BangsCenter".into(),
            parent_part: None,
            parent_deformer: Some(1),
            visible: true,
            enabled: true,
            texture: 0,
            flags: 0,
            blend: Default::default(),
            vertex_count: 3,
            uvs: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            indices: vec![0, 1, 2],
            masks: Vec::new(),
            clip_group: None,
            clip_inherit: false,
            binding: Default::default(),
            opacities: vec![1.0],
            draw_orders: vec![500.0],
            positions: vec![0.0; 6],
            blend_shapes: Vec::new(),
            multiply: Vec::new(),
            screen: Vec::new(),
            skin: None,
        });
        let range = PhysicsRange { min: -10.0, default: 0.0, max: 10.0 };
        m.physics = Some(PhysicsRig {
            groups: vec![PhysicsGroup {
                id: "G1".into(),
                name: "Group 1".into(),
                inputs: Vec::new(),
                outputs: vec![PhysicsOutput {
                    param: "ParamHairFront".into(),
                    vertex: 1,
                    scale: 1.0,
                    weight: 100.0,
                    kind: Default::default(),
                    reflect: false,
                }],
                nodes: Vec::new(),
                norm_position: range,
                norm_angle: range,
            }],
            ..PhysicsRig::default()
        });
        m
    }

    #[test]
    fn a_new_controller_takes_the_keys_of_the_nearest_keyed_deformer_above() {
        let m = bangs_model();
        assert_eq!(starting_params(&m, 0), vec!["ParamAngleX".to_string()]);
    }

    #[test]
    fn physics_only_spots_a_controller_physics_would_undo() {
        let m = bangs_model();
        assert!(physics_only(&m, &["ParamHairFront".to_string()]));
        assert!(!physics_only(&m, &["ParamHairFront".to_string(), "ParamAngleX".to_string()]));
        assert!(!physics_only(&m, &[]));
    }

    #[test]
    fn pasted_controllers_get_free_ids_and_their_targets_follow() {
        let mut a = ayatsuri_format::Animation::default();
        a.controllers.push(pc("ParamController0", None));
        let model = ayatsuri_format::Model::default();
        let added = add_controllers(
            &mut a,
            &model,
            vec![
                pc("ParamController0", Some("ParamController1")),
                pc("ParamController1", Some("Gone")),
            ],
        );
        assert_eq!(added, vec!["ParamController1".to_string(), "ParamController2".to_string()]);
        // both clashed: the first follows the second under its new id; a
        // target the scene lacks is dropped
        assert_eq!(a.controllers[1].target.as_deref(), Some("ParamController2"));
        assert_eq!(a.controllers[2].target, None);
    }
}
