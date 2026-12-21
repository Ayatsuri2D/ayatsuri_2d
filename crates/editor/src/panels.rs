use std::path::{Path, PathBuf};

use ayatsuri_core::edit::Child;
use ayatsuri_core::palette::{Drop as PDrop, Row as PRow};
use ayatsuri_format::Model;
use ayatsuri_format::model::DeformerKind;
use egui::{
    Align2, CentralPanel, Color32, FontId, Frame, Panel, Pos2, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::dock::{self, DockAction, DockNode, PanelKind};
use crate::point_edit;

mod api_bar;
pub(crate) mod api_tools;
mod bone_palette;
mod bones;
mod deformer_dialog;
mod deformers_panel;
mod folds;
use folds::FoldMemory;
mod dialogs;
mod dock_panels;
mod edit_actions;
mod eye_paint;
mod frame;
mod home;
mod inspector;
mod keys;
mod lifecycle;
mod original;
mod param_ctrl;
mod param_menu;
mod parameters_panel;
mod parts_panel;
mod physics_page;
mod rotate3d_dialog;
mod selection;
mod skin_dialog;
mod sphere_dialog;
mod stroke_tool;
mod temp_deform;
mod tool_details;
mod viewport;
mod weight_limits;
// `EditorUi`'s methods live in the modules named for what they do (frame,
// viewport, keys, the palettes...); the struct and its state stay here.
use crate::logging;
use crate::prefs::Prefs;
use crate::session::{Sel, Session};
use crate::theme;
use bone_palette::BoneCmd;
use param_menu::ParamCmd;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Arrow,
    Lasso,
    BrushSelect,
    MeshManual,
    MeshAuto,
    WarpCreate,
    RotationCreate,
    DeformPath,
    DeformBrush,
    Glue,
    ArtPath,
    TextureAtlas,
    /// Modeling > Temporary Deform Tool, bound to the selection.
    TempDeform,
    /// Bones (Settings > Experimental > Bones): drag out bones and chains.
    Bone,
    /// Bones: brush a mesh's weights for one bone.
    WeightPaint,
    /// Animation: add, pick and target parameter controllers.
    ParamController,
}

impl Tool {
    // grouped the way Cubism's modeling toolbar is
    const GROUPS: [&'static [Tool]; 4] = [
        &[Tool::TextureAtlas],
        &[Tool::MeshManual, Tool::MeshAuto],
        &[Tool::WarpCreate, Tool::RotationCreate],
        &[
            Tool::Arrow,
            Tool::Lasso,
            Tool::BrushSelect,
            Tool::DeformPath,
            Tool::DeformBrush,
            Tool::Glue,
            Tool::ArtPath,
        ],
    ];
    /// Shown after the others while the Bones switch is on.
    const BONES: &'static [Tool] = &[Tool::Bone, Tool::WeightPaint];
    /// Shown after the others in the Animation workspace.
    const ANIMATION: &'static [Tool] = &[Tool::ParamController];
    fn icon(self) -> &'static str {
        match self {
            Tool::Arrow => egui_phosphor::regular::CURSOR,
            Tool::Lasso => egui_phosphor::regular::LASSO,
            Tool::BrushSelect => egui_phosphor::regular::PAINT_BRUSH,
            Tool::MeshManual => egui_phosphor::regular::POLYGON,
            Tool::MeshAuto => egui_phosphor::regular::MAGIC_WAND,
            Tool::WarpCreate => egui_phosphor::regular::GRID_FOUR,
            Tool::RotationCreate => egui_phosphor::regular::ARROW_CLOCKWISE,
            Tool::DeformPath => egui_phosphor::regular::WAVE_SINE,
            Tool::DeformBrush => egui_phosphor::regular::PENCIL_SIMPLE_LINE,
            Tool::Glue => "",
            Tool::ArtPath => egui_phosphor::regular::PEN_NIB,
            Tool::TextureAtlas => egui_phosphor::regular::SQUARES_FOUR,
            Tool::TempDeform => egui_phosphor::regular::BOUNDING_BOX,
            Tool::Bone => egui_phosphor::regular::BONE,
            Tool::WeightPaint => egui_phosphor::regular::PAINT_BRUSH_BROAD,
            Tool::ParamController => egui_phosphor::regular::CROSSHAIR_SIMPLE,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Tool::Arrow => "Arrow",
            Tool::Lasso => "Lasso",
            Tool::BrushSelect => "Brush Selection",
            Tool::MeshManual => "Edit Mesh",
            Tool::MeshAuto => "Auto Mesh",
            Tool::WarpCreate => "Warp Deformer",
            Tool::RotationCreate => "Rotation Deformer",
            Tool::DeformPath => "Deform Path",
            Tool::DeformBrush => "Deform Brush",
            Tool::Glue => "Glue",
            Tool::ArtPath => "ArtPath",
            Tool::TextureAtlas => "Texture Atlas",
            Tool::TempDeform => "Temporary Deform Tool",
            Tool::Bone => "Bone",
            Tool::WeightPaint => "Weight Paint",
            Tool::ParamController => "Parameter Controller",
        }
    }
}

/// A deformer picked on the canvas (Shift+Alt+click, or the right-click
/// tree): alone, or with `add` put into the pick or taken out of it.
/// The selection it changes, borrowed field by field
/// so the canvas can pick while it holds the session.
struct CanvasPick<'a> {
    model: &'a ayatsuri_format::Model,
    selected: &'a mut Option<Sel>,
    pick: &'a mut Vec<usize>,
    anchor: &'a mut Option<usize>,
    meshes: &'a mut Vec<usize>,
    parts: &'a mut Vec<usize>,
}

fn canvas_def_pick(c: CanvasPick, d: usize, add: bool) {
    let mut pick = def_group(*c.selected, c.pick);
    if !add {
        pick.clear();
    }
    match pick.iter().position(|&x| x == d) {
        Some(at) if add => {
            pick.remove(at);
        }
        Some(_) => {}
        None => pick.push(d),
    }
    let pick = top_level_pick(c.model, &pick);
    *c.selected = if pick.contains(&d) {
        Some(Sel::Deformer(d))
    } else {
        pick.last().copied().map(Sel::Deformer)
    };
    *c.anchor = Some(d);
    *c.pick = pick;
    c.meshes.clear();
    c.parts.clear();
}

/// Several deformers are picked at the top level only, as in Cubism: one
/// inside another picked deformer is left out of the pick, so a rigged
/// child taken in by mistake never gets the group's moves or keys.
fn top_level_pick(model: &ayatsuri_format::Model, pick: &[usize]) -> Vec<usize> {
    if pick.len() < 2 {
        return pick.to_vec();
    }
    let kept = outermost(model, pick);
    if kept.len() < pick.len() {
        log::info!(
            "{} deformer(s) inside another picked one left out of the pick",
            pick.len() - kept.len()
        );
    }
    kept
}

/// The deformers in `picked` with no other picked deformer above them.
fn outermost(model: &ayatsuri_format::Model, picked: &[usize]) -> Vec<usize> {
    picked
        .iter()
        .copied()
        .filter(|&d| {
            let mut cur = model.deformers.get(d).and_then(|x| x.parent_deformer);
            let mut hops = 0;
            while let Some(p) = cur.map(|p| p as usize) {
                if picked.contains(&p) || hops > 256 {
                    return hops > 256;
                }
                hops += 1;
                cur = model.deformers.get(p).and_then(|x| x.parent_deformer);
            }
            true
        })
        .collect()
}

/// (min x, min y, max x, max y) on the canvas.
#[cfg(test)]
type Extent = (f32, f32, f32, f32);

/// An object's extent on the canvas now.
#[cfg(test)]
fn world_extent(puppet: &ayatsuri_core::Puppet, t: ayatsuri_core::edit::Target) -> Option<Extent> {
    use ayatsuri_core::edit::Target;
    let pts: Vec<f32> = match t {
        Target::ArtMesh(i) => puppet.mesh_geometry(i)?.positions.to_vec(),
        Target::Deformer(d) => match puppet.warp_grid(d) {
            Some((g, _, _)) => g.to_vec(),
            None => {
                let o = puppet.rotation_state(d)?.origin;
                vec![o.x, o.y]
            }
        },
        Target::Part(_) => return None,
    };
    let (xy, _) = pts.as_chunks::<2>();
    xy.iter().fold(None, |acc, p| {
        Some(match acc {
            None => (p[0], p[1], p[0], p[1]),
            Some((a, b, c, d)) => (a.min(p[0]), b.min(p[1]), c.max(p[0]), d.max(p[1])),
        })
    })
}

/// What the canvas menu needs to know, read before it is drawn.
struct MenuCtx {
    mesh_edit: Option<usize>,
    picked_points: usize,
    /// The selected deformer and whether it is a warp.
    deformer: Option<(usize, bool)>,
    /// The mesh under the click (else the selected one).
    mesh: Option<usize>,
    shown: bool,
    locked: bool,
    sc: Vec<(&'static str, String)>,
}

/// The canvas menu's modeling items: Mesh Edit's when a mesh is open in
/// it, else the selected deformer's, else those of the mesh clicked on.
fn canvas_menu_items(ui: &mut Ui, mc: &MenuCtx, out: &mut Option<CanvasCmd>) {
    let sc =
        |a: &str| mc.sc.iter().find(|(k, _)| *k == a).map(|(_, v)| v.clone()).unwrap_or_default();
    if let Some(mi) = mc.mesh_edit {
        let n = mc.picked_points;
        menu_item(ui, out, n >= 2, "Merge Vertices", sc("merge-vertices"), CanvasCmd::MergePoints);
        menu_item(ui, out, n >= 1, "Delete Points", String::new(), CanvasCmd::DeletePoints);
        ui.separator();
        menu_item(
            ui,
            out,
            true,
            "Auto Connect",
            sc("auto-connect"),
            CanvasCmd::Mesh(MeshAction::AutoConnect),
        );
        menu_item(
            ui,
            out,
            true,
            "Divide into 4",
            String::new(),
            CanvasCmd::Mesh(MeshAction::Divide),
        );
        menu_item(ui, out, true, "Reset Mesh", String::new(), CanvasCmd::Mesh(MeshAction::Reset));
        menu_flip(ui, out, mi);
        ui.separator();
        menu_item(ui, out, true, "Finish Mesh Edit", sc("mesh-edit"), CanvasCmd::FinishMeshEdit);
        ui.separator();
        return;
    }
    if let Some((d, warp)) = mc.deformer {
        menu_item(ui, out, true, "Rename…", sc("rename"), CanvasCmd::Def(DefCmd::Rename(d)));
        ui.menu_button(crate::i18n::tr("Flip"), |ui| {
            for (label, h, alone) in [
                ("Flip Horizontally", true, false),
                ("Flip Vertically", false, false),
                ("Flip Warp Only Horizontally", true, true),
                ("Flip Warp Only Vertically", false, true),
            ] {
                if warp || !alone {
                    menu_item(
                        ui,
                        out,
                        true,
                        label,
                        String::new(),
                        CanvasCmd::Def(DefCmd::Flip(d, h, alone)),
                    );
                }
            }
        });
        if warp {
            menu_item(
                ui,
                out,
                true,
                "Conversion Divisions…",
                String::new(),
                CanvasCmd::Def(DefCmd::Division(d)),
            );
        }
        menu_item(
            ui,
            out,
            true,
            "Duplicate Deformer Alone",
            String::new(),
            CanvasCmd::Def(DefCmd::DuplicateAlone(d)),
        );
        menu_item(ui, out, true, "Delete", String::new(), CanvasCmd::Def(DefCmd::Delete(d)));
        ui.separator();
        return;
    }
    let Some(mi) = mc.mesh else { return };
    menu_item(ui, out, true, "Edit Mesh", sc("mesh-edit"), CanvasCmd::EditMesh(mi));
    menu_item(ui, out, true, "Rename…", sc("rename"), CanvasCmd::RenameMesh(mi));
    menu_item(ui, out, true, "Clip by…", String::new(), CanvasCmd::ClipBy(mi));
    menu_item(ui, out, true, "Copy ID", sc("copy-ids"), CanvasCmd::CopyIds(mi));
    ui.separator();
    menu_item(
        ui,
        out,
        true,
        "Create Warp Deformer…",
        String::new(),
        CanvasCmd::CreateAround(mi, true),
    );
    menu_item(
        ui,
        out,
        true,
        "Create Rotation Deformer…",
        String::new(),
        CanvasCmd::CreateAround(mi, false),
    );
    menu_item(
        ui,
        out,
        true,
        "Select Parent Deformer",
        sc("select-parent"),
        CanvasCmd::SelectParent(mi),
    );
    menu_flip(ui, out, mi);
    ui.separator();
    let shown = if mc.shown { "Hide" } else { "Show" };
    menu_item(ui, out, true, shown, sc("toggle-visible"), CanvasCmd::ToggleShown(mi));
    let lock = if mc.locked { "Unlock" } else { "Lock" };
    menu_item(ui, out, true, lock, sc("lock-selected"), CanvasCmd::ToggleLock(mi));
    menu_item(ui, out, true, "Delete Art Mesh", String::new(), CanvasCmd::DeleteMeshes(mi));
    ui.separator();
}

/// One canvas menu entry with its shortcut on the right.
fn menu_item(
    ui: &mut Ui,
    out: &mut Option<CanvasCmd>,
    on: bool,
    label: &'static str,
    shortcut: String,
    cmd: CanvasCmd,
) {
    if ui
        .add_enabled(on, egui::Button::new(crate::i18n::tr(label)).shortcut_text(shortcut))
        .clicked()
    {
        *out = Some(cmd);
        ui.close();
    }
}

/// The Flip submenu for an art mesh (with the pick it is in).
fn menu_flip(ui: &mut Ui, out: &mut Option<CanvasCmd>, mi: usize) {
    ui.menu_button(crate::i18n::tr("Flip"), |ui| {
        for (label, h) in [("Flip Horizontally", true), ("Flip Vertically", false)] {
            menu_item(ui, out, true, label, String::new(), CanvasCmd::Flip(mi, h));
        }
    });
}

/// The deformers above an art mesh, root first (a loop is cut short).
fn deformer_chain(model: &ayatsuri_format::Model, mesh: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut cur = model.art_meshes.get(mesh).and_then(|m| m.parent_deformer);
    while let Some(d) = cur.map(|d| d as usize) {
        if out.contains(&d) {
            break;
        }
        out.push(d);
        cur = model.deformers.get(d).and_then(|x| x.parent_deformer);
    }
    out.reverse();
    out
}

/// The deformers a deformer action works on: the palette pick when the
/// selected deformer is in it, else the selected deformer alone.
fn def_group(selected: Option<Sel>, pick: &[usize]) -> Vec<usize> {
    match selected {
        Some(Sel::Deformer(d)) if pick.contains(&d) => pick.to_vec(),
        Some(Sel::Deformer(d)) => vec![d],
        _ => Vec::new(),
    }
}

/// Ctrl+click toggles `row` in the pick, Shift+click picks the run from
/// the anchor in `order`, a plain click picks just `row`.
fn pick_in(
    pick: &mut Vec<usize>,
    anchor: &mut Option<usize>,
    row: usize,
    shift: bool,
    ctrl: bool,
    order: &[usize],
) {
    let at = |r: usize| order.iter().position(|&x| x == r);
    match (shift, ctrl) {
        (true, _) => match (anchor.and_then(at), at(row)) {
            (Some(a), Some(b)) => {
                let (lo, hi) = (a.min(b), a.max(b));
                *pick = order.get(lo..=hi).map(<[usize]>::to_vec).unwrap_or_default();
            }
            _ => {
                *pick = vec![row];
                *anchor = Some(row);
            }
        },
        (false, true) => {
            match pick.iter().position(|&x| x == row) {
                Some(p) => {
                    pick.remove(p);
                }
                None => pick.push(row),
            }
            *anchor = Some(row);
        }
        (false, false) => {
            *pick = vec![row];
            *anchor = Some(row);
        }
    }
}

/// The shortcut action that picks a tool, for its toolbar tip.
fn tool_key(t: Tool) -> Option<&'static str> {
    Some(match t {
        Tool::Arrow => "tool-arrow",
        Tool::Lasso => "tool-lasso",
        Tool::BrushSelect => "tool-brush",
        Tool::DeformPath => "tool-path",
        Tool::DeformBrush => "tool-deform-brush",
        Tool::Glue => "tool-glue",
        Tool::ArtPath => "tool-artpath",
        Tool::MeshManual => "mesh-edit",
        Tool::MeshAuto => "tool-auto-mesh",
        Tool::WarpCreate => "tool-warp",
        Tool::RotationCreate => "tool-rotation",
        Tool::TextureAtlas => "tool-atlas",
        Tool::ParamController => "tool-param-controller",
        Tool::TempDeform | Tool::Bone | Tool::WeightPaint => return None,
    })
}

/// Per-tool options shown in the Tool Details palette.
struct ToolOptions {
    brush_size: f32,
    /// The Automatic mesh generator's settings as they stand.
    auto: crate::prefs::MeshPreset,
    /// The name being typed for a new preset (Add…), while it is open.
    auto_new_name: Option<String>,
    warp_cols: u32,
    warp_rows: u32,
    /// Stroke mesh-mapping's settings.
    stroke: stroke_tool::StrokeOpts,
    /// Weight binding and painting.
    bones: bones::BoneOpts,
}

impl Default for ToolOptions {
    fn default() -> Self {
        Self {
            brush_size: 40.0,
            auto: crate::prefs::MeshPreset::default(),
            auto_new_name: None,
            warp_cols: 5,
            warp_rows: 5,
            stroke: stroke_tool::StrokeOpts::default(),
            bones: bones::BoneOpts::default(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Workspace {
    Modeling,
    Animation,
    Custom(usize),
}

/// The editor workspace: a dockable tree of palettes around one loaded
/// puppet, laid out and styled after Cubism Editor's Modeling workspace.
pub struct EditorUi {
    layout: DockNode,
    workspace: Workspace,
    pub(crate) session: Option<Session>,
    selected: Option<Sel>,
    /// The last click picked a parameter: Delete leaves the selected mesh
    /// alone until the next click elsewhere.
    param_focus: bool,
    log_view: log::Level,
    pending_import: Option<PathBuf>,
    /// View zoom relative to fit-to-panel, and pan in screen points.
    view_zoom: f32,
    view_pan: Vec2,
    pub(crate) prefs: Prefs,
    tool: Tool,
    pub(crate) show_about: bool,
    /// What's new: this version's changelog, once per version and from Help.
    pub(crate) show_whats_new: bool,
    pub(crate) update_win: crate::whats_new::UpdateWindow,
    /// The start-up offer to download ffmpeg when there is none.
    ffmpeg_prompt: crate::ffmpeg::Prompt,
    pub(crate) about: crate::windows::about::AboutState,
    /// What's known about newer releases (launcher's check, About's check).
    pub(crate) update: crate::update::UpdateState,
    /// An export waiting on "overwrite the model already in that folder?":
    /// the options, the folder, and the model3.json names found there.
    pub(crate) export_overwrite: Option<(ExportDlg, PathBuf, Vec<String>)>,
    pub(crate) show_settings: bool,
    pub(crate) show_api_window: bool,
    /// The keyboard settings' search text.
    pub(crate) key_filter: String,
    /// A file picker open on its own thread, and a model loading on one.
    picking: Option<std::sync::mpsc::Receiver<BgJob>>,
    /// Any other native file dialog in flight, and what it is for.
    dialog_pick: Option<(PickFor, std::sync::mpsc::Receiver<Option<PathBuf>>)>,
    loading: Option<(PathBuf, std::sync::mpsc::Receiver<BgJob>)>,
    /// A moc3 export writing its files on its own thread.
    pub(crate) exporting: Option<crate::windows::export_moc3::Exporting>,

    /// Discord Rich Presence while enabled, and the app id it runs as.
    rpc: Option<crate::discord::Presence>,
    rpc_id: String,

    dev_physics_done: bool,
    /// One-time startup work (fullscreen) has run.
    startup_done: bool,

    pub(crate) show_stats: bool,
    /// Window > Timelapse, while open.
    timelapse_view: Option<crate::timelapse::View>,
    /// File > Export Animation / Export Timelapse, while open.
    pub(crate) render_win: Option<crate::windows::render::RenderWin>,
    /// Modeling > Texture Atlas, while open.
    pub(crate) atlas_win: Option<crate::windows::atlas::AtlasWin>,
    skin_dlg: Option<skin_dialog::SkinDialog>,
    /// Modeling > Deformer > Sphere Warp, while open.
    sphere_dlg: Option<sphere_dialog::SphereDialog>,
    /// Modeling > Parameter > 3D Rotation Expression, while open.
    rotate3d_dlg: Option<rotate3d_dialog::Rotate3dDialog>,
    show_physics: bool,
    phys_sel: usize,
    phys_tab: usize,
    /// The physics dialog's working copy; Apply commits it as one edit.
    phys_edit: Option<ayatsuri_format::model::PhysicsRig>,
    phys_auto_max: bool,
    phys_peak_cache: Vec<(usize, f32)>,
    phys_preset: usize,
    phys_zoom: f32,
    phys_page: physics_page::PhysPage,

    /// The dialog preview's own little pendulum: (pos, prev) per node plus
    /// a hash of the settings that built it.
    phys_prev: Vec<(f32, f32, f32, f32)>,
    phys_prev_sig: u64,
    phys_prev_drive: f32,
    /// The preview simulates until this time (seconds), then rests.
    phys_prev_until: f64,

    /// The physics dialog's Valid checkbox: the rig only ticks while on.
    pub(crate) physics_on: bool,
    /// Drive the standard face/body/eye parameters from the cursor.
    follow_cursor: bool,
    /// Breath in the preview: idle sine motion on a few parameters.
    breath_on: bool,
    breath: crate::breath::Breath,
    follow: Vec2,
    /// Cubism's edit level: 1 meshes, 2 deformers, 3 structure.
    edit_level: u8,
    /// The action waiting for its new shortcut in settings, if any.
    pub(crate) rebind: Option<&'static str>,
    /// Last states the debug log reported, so changes log exactly once.
    logged_sel: Option<Sel>,
    logged_param: Option<usize>,
    logged_tool: Tool,
    /// Windows, dialogs and modes open last frame, one bit each (see
    /// `log_state_changes`), so the log says what the user opened.
    logged_open: u64,
    /// The window title last sent: sending one every frame would keep an
    /// idle editor drawing, as each window command asks for a frame.
    sent_title: String,
    heartbeat: f32,
    /// Timeline state: playhead seconds, transport, auto-key, and the time
    /// the tracks were last written into the puppet.
    anim_time: f32,
    anim_playing: bool,
    /// Playback as it was last frame, and every parameter's value from
    /// when it started: stopping puts the model back the way it was.
    anim_was_playing: bool,
    play_pose: Vec<f32>,
    anim_autokey: bool,
    /// Space went down with a drag, so letting it go is not a play tap.
    space_dragged: bool,
    /// The Expression palette, and the pose under its preview: each
    /// parameter the expression touches with the value it had before.
    expressions: crate::expressions::Expressions,
    expr_base: Vec<(usize, f32)>,
    expr_shown: Option<usize>,
    /// The sound output, opened when a composition first plays, and the
    /// composition time its players were started for last frame.
    pub(crate) audio_out: Option<crate::audio::Out>,
    pub(crate) audio_at: Option<f32>,
    /// Output devices as Settings last listed them.
    pub(crate) audio_devices: Option<Vec<crate::audio::Device>>,
    /// The Audio Mixer palette's state.
    pub(crate) mixer: crate::mixer::Mixer,
    /// The animation Templates palette and its dialogs.
    anim_templates: crate::anim_templates::Palette,
    anim_applied: f32,
    timeline: crate::timeline::Timeline,
    new_anim: Option<AnimNew>,
    /// The Animation details dialog's working copy.
    anim_details: Option<AnimDetails>,
    /// The Bake Animation from Physics dialog's working copy.
    phys_bake: Option<PhysBake>,
    pub(crate) export_dlg: Option<ExportDlg>,
    /// Collapsed rows in the Deformer palette, and canvas-locked deformers.
    def_collapsed: std::collections::HashSet<usize>,
    def_locked: std::collections::HashSet<usize>,
    /// Locked meshes: the canvas looks past them and won't edit them.
    mesh_locked: std::collections::HashSet<usize>,

    /// A crash the shell caught this session, shown until dismissed.
    crash: Option<CrashShown>,
    /// When unsaved work was last copied to the autosave file.
    last_autosave: std::time::Instant,
    /// Folded folders in the Parts palette.
    part_collapsed: std::collections::HashSet<usize>,
    /// Palette folds kept per model file (#90): the file they are kept
    /// for, the folds as last written, and the store, read on first use.
    folds: FoldMemory,
    /// The Parts palette's eye column, with its drag painting.
    part_eyes: eye_paint::EyePaint,
    /// The Deformer palette's eye column, with its drag painting.
    def_eyes: eye_paint::EyePaint,
    new_param: Option<ParamNew>,
    new_folder: Option<String>,
    /// Cubism's New Part dialog, while it is open.
    new_part: Option<NewPartDlg>,
    /// Model Template: applying or saving a parameter template.
    template_dlg: Option<TemplateDlg>,
    /// Parameters the New Folder dialog files into the folder it makes.
    folder_from: Vec<usize>,
    new_model: Option<ModelNew>,
    pub(crate) show_model_info: bool,
    pub(crate) random_pose: crate::windows::random_pose::RandomPose,
    pub(crate) show_work_time: bool,
    /// When the user last did anything, for the work timer.
    pub(crate) last_activity: Option<std::time::Instant>,
    pub(crate) gpu: bool,
    theme_applied: bool,
    last_layout: DockNode,
    pub(crate) logo: Option<TextureHandleCache>,
    /// The home header's dithered accent wash, keyed by pixel size and
    /// colours so it is only rebuilt on resize or a theme change.
    home_wash: Option<(WashKey, egui::TextureHandle)>,
    doro: crate::doro::Doro,
    show_ws_save: bool,
    /// Change the draw order of all ArtMeshes, while open: Auto setup, and
    /// the Manual setup interval.
    draw_spread: Option<(bool, f32)>,
    ws_name: String,
    show_ws_manage: bool,
    pub(crate) settings_tab: usize,
    /// Where the Settings window sits (its centre) once dragged.
    pub(crate) settings_pos: Option<egui::Pos2>,
    /// The deformer dev hook has run, and has logged its grid.
    dev_def_done: bool,
    dev_def_logged: bool,
    /// The art Mesh Edit shows, frozen on entry.
    mesh_art: Option<MeshArt>,
    /// Stroke mesh-mapping's strokes, not yet confirmed.
    stroke_edit: Option<stroke_tool::StrokeEdit>,
    /// The bone tools' pick, mesh and strokes.
    bones: bones::BoneState,
    bone_pal: bone_palette::BonePalette,
    /// Whether Bones was on last frame: turning it on opens the Bones
    /// palette beside the Deformer palette.
    bones_tab_was: bool,
    /// Confirm asked for on the canvas: applied once it lets go.
    stroke_confirm: bool,
    /// The mesh Mesh Edit was on last frame, to notice it closing.
    mesh_edit_was: Option<usize>,
    /// The Mesh Edit dev hook has run, and has logged its vertices.
    dev_mesh_done: bool,
    dev_mesh_logged: bool,
    /// A mesh or warp point drag being shown live on the model.
    live_drag: Option<LiveDrag>,
    /// Mirror Edit's twin across the axis, shown live during a point drag:
    /// its drag and, per dragged point, the twin's point.
    live_twin: Option<(LiveDrag, Vec<usize>)>,
    /// The same for a box over several objects (meshes or deformers).
    live_group: LiveGroup,
    /// A rotation being turned live: the deformer and its angles as they were.
    rot_live: Option<(usize, Vec<f32>)>,
    /// Rotation handles made longer with Alt+drag, by deformer: display only.
    rot_handle: std::collections::HashMap<usize, f32>,
    /// Set by "Reset Toolbar Position": put the floating bar back next frame.
    toolbar_reset: bool,
    /// The Rename dialog of a deformer or an art mesh: which, the name and
    /// ID being typed, and whether the last ID was refused.
    def_rename: Option<(Sel, String, String, bool)>,
    /// The Conversion Divisions dialog: the warp and the columns and rows
    /// being set.
    def_division: Option<(usize, u32, u32)>,
    /// Tool Details' Conversion division while it differs from the warp's:
    /// the warp and the columns and rows typed, applied with Apply.
    td_division: Option<(usize, u32, u32)>,
    /// Undo depth at the start of the frame; see `on_crash`.
    frame_undo_depth: usize,
    /// When the last frame began, and the real time since the one before:
    /// playback and physics step by it, not by egui's predicted frame time,
    /// so uneven frames cannot make them fall behind the clock.
    frame_at: Option<std::time::Instant>,
    pub(crate) frame_dt: f32,
    /// The frame limiter's beat: whether the last frame asked for another
    /// animation frame, and when the last animation frame started.
    anim_wanted: std::cell::Cell<bool>,
    anim_slot: Option<std::time::Instant>,
    /// The Ayatsuri API server and its editor-side state.
    pub(crate) api: api_bar::ApiState,
    pub(crate) recovery: crate::windows::recovery::RecoveryState,
    /// A recovery file being opened: it loads as unsaved work.
    pub(crate) recovering: Option<PathBuf>,
    tool_opts: ToolOptions,
    /// Parameter controllers: the tool, the pick, drags and dialogs.
    pc: param_ctrl::PcState,
    lasso: Vec<Pos2>,
    /// The parameter rows' own selection, independent of object selection.
    sel_param: Option<usize>,
    param_edit: Option<ParamEdit>,
    pmenu: param_menu::ParamMenuState,
    /// The key Motion Mirroring last wrote to (parameter, key) and the
    /// selection it was for; its red mark goes when the selection changes.
    mirror_mark: Option<(usize, f32, Vec<ayatsuri_core::edit::Target>)>,
    deformer_dialog: Option<deformer_dialog::DeformerDialog>,
    /// Extra meshes picked by the lasso, beyond `selected`.
    multi_sel: Vec<usize>,
    /// Parts picked in the Parts palette (Ctrl toggles, Shift a range), and
    /// the rows each Shift range starts from.
    part_pick: Vec<usize>,
    /// Cubism's Prohibit drag and drop for the Parts palette.
    parts_dnd_off: bool,
    /// Show > Highlight Deformer's Child Elements.
    highlight_children: bool,
    /// View > Highlight Overlapping Polygons.
    highlight_overlap: bool,
    /// Cubism's Texture Atlas View (T): meshes draw every pixel their uvs
    /// cover on the atlas, as the export will, instead of only their own
    /// art, so one grown over a neighbour shows it.
    atlas_view: bool,
    part_anchor: Option<usize>,
    /// Deformers picked together in the Deformer palette (Ctrl or Shift
    /// click); see `def_group` for when it counts.
    def_pick: Vec<usize>,
    def_anchor: Option<usize>,
    /// The Deformer palette's last plain or Ctrl clicked row, deformer
    /// (true) or mesh, for a Shift+click range across both kinds of row.
    def_row_anchor: Option<(bool, usize)>,
    /// The Parts palette row under the pointer, outlined on the canvas.
    palette_hover: Option<Sel>,
    /// The Parts and Deformer palettes' search boxes.
    part_search: String,
    def_search: String,
    mesh_anchor: Option<usize>,
    /// Picking clipping masks on the canvas for this mesh: each click on
    /// another mesh adds it (Shift keeps picking), Esc ends.
    clip_pick: Option<usize>,
    /// The rest of the pick `clip_pick` was started on: every mesh in it
    /// gets the same masks.
    clip_also: Vec<usize>,
    /// A deformer creation requested from inside a borrow (canvas, tool pane).
    pending_create: Option<(bool, Option<(f32, f32)>)>,
    /// A bone the Bone tool drew this frame, and its part: New Bone opens
    /// for it after the canvas lets go of the session.
    pending_bone: Option<(deformer_dialog::DrawnBone, Option<u32>)>,
    /// The IDs of the parameter and the deformer made last: the next create
    /// dialog starts from them, so a run of similar IDs needs one edit each.
    last_param_id: Option<String>,
    last_def_id: Option<String>,
    /// A guide line asked for from a menu, placed once the canvas is known.
    pending_guide: Option<GuideCmd>,
    /// Where the canvas was last right-clicked, for "add a guide here".
    ctx_click: Option<Pos2>,
    /// The meshes drawn where the canvas was right-clicked, front first,
    /// for its Select Layer menu.
    ctx_layers: Vec<usize>,
    /// The deformers above the front-most mesh under the right-click, root
    /// first, for the tree at the top of the canvas menu.
    ctx_tree: Vec<usize>,
    /// An action picked on the canvas menu, run at the start of the next
    /// frame (the canvas holds the session while the menu is drawn).
    canvas_cmd: Option<CanvasCmd>,
    /// The right-click came with Ctrl: Cubism's ArtMesh pop-up list, the
    /// meshes under the pointer and nothing else.
    ctx_mesh_list: bool,
    show_guide_settings: bool,
    show_guide_image_settings: bool,
    /// F: frame the selection once the canvas size is known.
    focus_request: bool,
    /// Ctrl+F: put the cursor in the Parts search box.
    focus_search: bool,
    /// Copy Form: (1 mesh / 2 warp, local positions).
    form_clip: Option<(u8, Vec<f32>)>,
    /// The same copy as a whole keyform (every channel), for Blend Form,
    /// when the parameters sat on a key at copy time.
    pub(crate) form_clip_full: Option<ayatsuri_core::keyform::Form>,
    pub(crate) blend_dlg: Option<crate::windows::blend_form::BlendDialog>,
    /// Mesh edit mode: the mesh whose vertices are being edited, if any.
    mesh_edit: Option<usize>,
    mesh_drag: Option<MeshDrag>,
    /// 0 move, 1 add vertices, 2 erase vertices, 3 connect points, 4 cut
    /// edges, 5 erase brush, 6 select points (lasso, copy and paste).
    mesh_mode: u8,
    /// Points the erase brush has swept over during the current stroke.
    erase_marked: std::collections::BTreeSet<usize>,
    /// The other meshes in this Mesh Edit session (several were selected on
    /// entering): a click on one makes it the mesh edited, Auto Mesh runs
    /// on all of them.
    mesh_edit_also: Vec<usize>,
    /// The solo that was on before an Edit Mesh (Solo) session, restored
    /// when it ends.
    mesh_edit_solo: Option<Option<std::collections::HashSet<String>>>,
    /// S in Mesh Edit: only the mesh being edited shows, and the editing
    /// stays on it. The model's Solo is left as it was.
    mesh_solo: bool,
    /// The cut tool's drag: where the pointer was last frame, and the
    /// edges and lines it has crossed so far (removed on release).
    cut_sweep: Option<Pos2>,
    cut_marked: std::collections::BTreeSet<(u16, u16)>,
    /// Mesh Edit's picked points (Select points mode), on `mesh_picked_on`.
    mesh_picked: std::collections::BTreeSet<usize>,
    mesh_picked_on: Option<usize>,
    /// The Select points lasso being drawn, in screen points.
    mesh_lasso: Vec<Pos2>,
    /// Points copied in Mesh Edit, ready to paste into any mesh.
    point_clip: Option<PointClip>,
    /// Edit > Copy (true) or Paste (false) asked for from the menu.
    point_clip_cmd: Option<bool>,
    /// Art meshes copied or cut, as they were then, ready to paste; the
    /// same goes on the system clipboard as text.
    mesh_clip: Option<crate::mesh_clip::ClipFile>,
    /// Edit > Cut, Copy or Paste asked for from the menu, outside Mesh Edit.
    mesh_clip_cmd: Option<ClipCmd>,
    /// How close (screen px) a click must be to pick a point.
    pick_radius: f32,
    /// Auto connect's options: redo every face, and keep faces off empty
    /// texture (Cubism's Mesh reconstruction / Protect edge exterior).
    connect_rebuild: bool,
    connect_protect: bool,
    /// The glue being edited, its weight tool (0 A:B, 1 A, 2 B, 3 re-merge),
    /// brush strength, bind distance in canvas px, and the stroke so far.
    selected_glue: Option<usize>,
    glue_mode: u8,
    glue_strength: f32,
    glue_tolerance: f32,
    glue_stroke: std::collections::HashMap<usize, f32>,
    /// B pressed with a brush in hand: Some(dragged). Released without a
    /// drag it was a tap, which picks the Brush selection tool.
    brush_tap: Option<bool>,
    glue_compat: Option<f32>,
    /// New points close a face onto the nearest edge when on.
    mesh_autoconnect: bool,
    /// The edge tool's first pick, and in Add vertex the point the next
    /// one draws its line from (Cubism's chain; Esc ends it).
    edge_first: Option<usize>,
    /// Lines drawn with the edge tool that have not closed a face yet,
    /// per mesh; they turn into faces as soon as a triangle closes.
    pending_edges: std::collections::HashMap<usize, Vec<(u16, u16)>>,
    /// The model as it was when mesh editing began, for Cancel.
    mesh_snapshot: Option<Model>,
    /// Deform paths per (mesh, edit level 2 or 3), as in Cubism.
    deform_paths: std::collections::HashMap<(usize, u8), Vec<PathPin>>,
    path_grab: Option<PathGrab>,
    /// Where a press away from the path's points went down: a pen tap
    /// wanders a few pixels and reads as a drag, so a short one still
    /// places a point there.
    path_press: Option<Pos2>,
    art_draft: Option<ayatsuri_format::model::ArtPath>,
    art_grab: Option<ArtGrab>,
    art_edit: Option<(usize, ayatsuri_format::model::ArtPath)>,
    art_style: ayatsuri_format::model::ArtPath,
    art_finish: bool,
    art_pick: Option<u8>,
    /// The Inspector's eyedropper: which colour waits for a click on the
    /// art, and the colour a click took, for the Inspector to set.
    color_pick: Option<ayatsuri_core::edit::ColorKind>,
    color_picked: Option<(ayatsuri_core::edit::ColorKind, [u8; 3])>,
    clip_with: Option<usize>,
    clip_search: String,
    /// The Clip by field while it is being typed in: the mesh and the text.
    clip_ids: Option<(usize, String)>,
    /// The name typed for a new clip group.
    clip_group_name: String,
    dbrush: Option<DeformStroke>,
    tdeform: Option<temp_deform::TempDeform>,
    tdeform_cols: usize,
    tdeform_rows: usize,
    /// Physics was on when the Temporary Deform Tool started: it pauses
    /// while the tool is bound and comes back when it is let go.
    tdeform_paused_physics: bool,
    /// Why the Temporary Deform Tool would not start, shown in a window.
    tdeform_error: Option<&'static str>,
    /// The Deform Brush in hand, and each kind's own settings.
    dbrush_kind: crate::brush::DeformKind,
    dbrush_sets: crate::brush::KindSettings,
    /// V went down over the Deform Brush: a drag with it held sets the
    /// hardness, a tap still lays a vertical guide where it was pressed.
    guide_tap: Option<(bool, Option<Pos2>)>,
    /// The pen tablet's pressure, read each frame.
    pub(crate) pen: crate::pen::Pen,
    /// Ctrl+Shift or Ctrl+Alt with C, X or V given back as keys.
    clip_keys: crate::clip_keys::ClipKeys,
    show_guides: bool,
    show_guide_images: bool,
    /// Mirror edit: point moves repeat, flipped, on the point across the
    /// vertical axis (a vertical guide line nearest the centre, else the
    /// canvas centre).
    mirror_edit: bool,
    /// Where the mirror axis was put by hand (dragged by its tab, or set to
    /// the picked points' centre), canvas pixels; None follows the guides.
    mirror_at: Option<f32>,
    /// Put the mirror axis at the centre of the picked points next frame.
    mirror_to_pick: bool,
    guide_drag: Option<usize>,
    clip_invert: bool,
    art_pending: Option<(usize, ayatsuri_format::model::ArtPath)>,
    pick_pages: std::collections::HashMap<usize, (usize, u32, u32, Vec<u8>)>,
    /// Each texture page's alpha, a quarter size or less, so a click only
    /// picks a mesh where its art is drawn.
    pick_alpha: AlphaPages,
    /// Where the last plain click picked, so a second click on the same
    /// spot goes to the mesh under the one it picked.
    last_pick: Option<Pos2>,
    /// A short notice over the canvas (why a click did nothing), and when
    /// it goes; the time is set the first frame it shows.
    notice: Option<(String, Option<f64>)>,
    /// Path width in canvas pixels (the red circle) and the share of it that
    /// keeps its shape fully (the blue circle).
    path_width: f32,
    path_hardness: f32,

    /// Grid point picking and the transform box for the selected warp.
    pts: point_edit::PointState,
    /// Warps edit through Bezier control points (Cubism's default) or the
    /// division points directly.
    warp_bezier: bool,
    /// The arrow tool's display settings (line widths and colours).
    disp: tool_details::DisplayOpts,
    /// Brush selection weights per object: (1, mesh) or (2, warp).
    brush_w: std::collections::HashMap<(u8, usize), Vec<f32>>,
    /// How much one brush pass adds, 0..1.
    brush_weight: f32,
    /// Brush Selection's shape and angle (degrees).
    bsel_shape: crate::brush::Shape,
    bsel_angle: f32,
    /// Where the last brush dab landed, for spacing dabs by distance.
    brush_last: Option<Pos2>,

    /// Bezier divisions per warp, columns by rows.
    bezier_div: std::collections::HashMap<usize, (usize, usize)>,
    bez_drag: Option<BezierDrag>,

    rot_drag: Option<RotDrag>,
    /// 1 = quit the app, 2 = close the session, shown while unsaved work
    /// would be lost.
    confirm_close: Option<u8>,
    force_close: bool,
    home_thumbs: std::collections::HashMap<PathBuf, Option<egui::TextureHandle>>,
    /// Home card being renamed: the file and the name typed so far.
    home_rename: Option<(PathBuf, String)>,
    /// One line under the home actions after a file operation fails.
    home_note: Option<String>,
}

/// Edit > Cut, Copy or Paste, from the menu, for art meshes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ClipCmd {
    Cut,
    Copy,
    Paste,
    /// Paste only the copied deformers that head their copied branch,
    /// without the meshes and deformers that came along under them.
    PasteAlone,
}

/// One vertex being dragged in mesh edit mode. The parent-space offset is
/// banked as the pointer moves and applied as a single edit on release.
/// Points copied in Mesh Edit: where they were on the canvas (model units,
/// as drawn) and the faces among them, by index into `points`.
struct PointClip {
    points: Vec<Pos2>,
    faces: Vec<[usize; 3]>,
    from: String,
}

/// Three points of `pts` around `p` that are not in a line, with `p`'s
/// weights on them: how a point is placed on a mesh with no faces.
fn basis_weights(pts: &[Pos2], p: Pos2) -> Option<([usize; 3], [f32; 3])> {
    let mut order: Vec<usize> = (0..pts.len()).collect();
    order.sort_by(|&a, &b| {
        let da = pts.get(a).map_or(f32::MAX, |q| q.distance(p));
        let db = pts.get(b).map_or(f32::MAX, |q| q.distance(p));
        da.total_cmp(&db)
    });
    let (&a, &b) = (order.first()?, order.get(1)?);
    order.iter().skip(2).find_map(|&c| {
        let (s0, s1, s2) = (*pts.get(a)?, *pts.get(b)?, *pts.get(c)?);
        let den = (s1.y - s2.y) * (s0.x - s2.x) + (s2.x - s1.x) * (s0.y - s2.y);
        if den.abs() < 1e-9 {
            return None;
        }
        let w0 = ((s1.y - s2.y) * (p.x - s2.x) + (s2.x - s1.x) * (p.y - s2.y)) / den;
        let w1 = ((s2.y - s0.y) * (p.x - s2.x) + (s0.x - s2.x) * (p.y - s2.y)) / den;
        Some(([a, b, c], [w0, w1, 1.0 - w0 - w1]))
    })
}

/// Mesh Edit's art, captured on entry and drawn unchanged until it ends.
struct MeshArt {
    mesh: usize,
    /// Canvas-space positions, so it follows zoom and pan.
    positions: Vec<f32>,
    uvs: Vec<f32>,
    indices: Vec<u16>,
    /// The mesh itself as it was then: new points are placed on it, so
    /// they land on the art where clicked however few points are left.
    reference: ayatsuri_format::model::ArtMesh,
}

struct MeshDrag {
    vertex: usize,
    /// Blended parent-space positions captured when the drag began.
    local: Vec<f32>,
    dx: f32,
    dy: f32,
    /// The mesh on screen when the drag began, its triangles, and its
    /// texture coordinates as the model stores them: the art under the drop
    /// point is read off this, so the vertex slides over the picture.
    start: Vec<Pos2>,
    indices: Vec<u16>,
    model_uvs: Vec<f32>,
    /// Mirror Edit: the point across the axis, and how far it has moved
    /// (parent space), mirroring this one.
    partner: Option<(usize, f32, f32)>,
    /// The rest of the picked points, when a picked one was grabbed: they
    /// move with it, each with how far it has moved (parent space).
    group: Vec<(usize, f32, f32)>,
}

/// A Mesh Edit point move: the vertex, how far (parent space), and the
/// texture coordinate it slides to when known.
type PointMove = (usize, f32, f32, Option<(f32, f32)>);

/// Where `p` falls on a mesh as (triangle corners, weights): inside the
/// triangle holding it, else extended from the nearest one, so a point
/// dragged past the edge keeps reading the art beyond it.
fn mesh_weights(pts: &[Pos2], indices: &[u16], p: Pos2) -> Option<([usize; 3], [f32; 3])> {
    let (tris, _) = indices.as_chunks::<3>();
    let mut best: Option<(f32, [usize; 3], [f32; 3])> = None;
    for &[a, b, c] in tris {
        let (a, b, c) = (a as usize, b as usize, c as usize);
        let (Some(&pa), Some(&pb), Some(&pc)) = (pts.get(a), pts.get(b), pts.get(c)) else {
            continue;
        };
        let d = (pb.x - pa.x) * (pc.y - pa.y) - (pc.x - pa.x) * (pb.y - pa.y);
        if d.abs() < 1e-9 {
            continue;
        }
        let wb = ((p.x - pa.x) * (pc.y - pa.y) - (pc.x - pa.x) * (p.y - pa.y)) / d;
        let wc = ((pb.x - pa.x) * (p.y - pa.y) - (p.x - pa.x) * (pb.y - pa.y)) / d;
        let wa = 1.0 - wb - wc;
        // 0 inside; outside, how far past the edges the weights reach
        let out = (-wa).max(0.0) + (-wb).max(0.0) + (-wc).max(0.0);
        if best.as_ref().is_none_or(|(o, _, _)| out < *o) {
            best = Some((out, [a, b, c], [wa, wb, wc]));
        }
        if out == 0.0 {
            break;
        }
    }
    best.map(|(_, t, w)| (t, w))
}

/// Mesh Edit's art as shown, on screen.
fn art_screen(a: &MeshArt, to_screen: &impl Fn(f32, f32) -> Pos2) -> Vec<Pos2> {
    a.positions.as_chunks::<2>().0.iter().map(|q| to_screen(q[0], q[1])).collect()
}

/// The texture coordinate of the art at screen point `p`: from the art's
/// triangle there (carried on past its edge), or with no faces from any
/// three of its points not in a line.
fn art_uv(pts: &[Pos2], indices: &[u16], uvs: &[f32], p: Pos2) -> Option<(f32, f32)> {
    (!indices.is_empty())
        .then(|| mesh_weights(pts, indices, p))
        .flatten()
        .or_else(|| basis_weights(pts, p))
        .and_then(|(t, w)| mix_uv(uvs, t, w))
}

/// The texture spot of each of `verts`, read from Mesh Edit's art where the
/// point now draws (`drawn`, model units). A moved or added point's position
/// goes through the parent deformer, so under a bent warp it lands a little
/// off the pointer; its spot read at the pointer then showed the art from
/// there, and the art shifted when Mesh Edit ended.
fn art_spots_where_drawn(
    art: &MeshArt,
    drawn: &[f32],
    verts: &[usize],
) -> Vec<(usize, (f32, f32))> {
    let pts: Vec<Pos2> =
        art.positions.as_chunks::<2>().0.iter().map(|q| pos2(q[0], q[1])).collect();
    verts
        .iter()
        .filter_map(|&v| {
            let p = pos2(*drawn.get(v * 2)?, *drawn.get(v * 2 + 1)?);
            Some((v, art_uv(&pts, &art.indices, &art.uvs, p)?))
        })
        .filter(|(_, (u, t))| u.is_finite() && t.is_finite())
        .collect()
}

/// Blend a vertex pool's (u, v) pairs with triangle weights.
fn mix_uv(uvs: &[f32], t: [usize; 3], w: [f32; 3]) -> Option<(f32, f32)> {
    let mut out = (0.0, 0.0);
    for (i, wi) in t.iter().zip(w) {
        out.0 += uvs.get(i * 2)? * wi;
        out.1 += uvs.get(i * 2 + 1)? * wi;
    }
    Some(out)
}

/// A Bezier control point of a warp mid-drag: the lattice fitted when the
/// grab began, and the grid it was fitted to (parent space).
struct BezierDrag {
    deformer: usize,
    idx: usize,
    start: Pos2,
    ptr: Pos2,
    lattice: ayatsuri_core::bezier::Lattice,
    local: Vec<f32>,
}

/// A rotation deformer grab: either the origin sliding or the handle
/// turning, applied as one edit when the mouse lets go.
struct RotDrag {
    deformer: usize,
    /// true while the angle handle is held, false for the origin dot.
    turning: bool,
    local_origin: (f32, f32),
    dx: f32,
    dy: f32,
    /// The origin drag so far in canvas units, for the pivot move.
    wx: f32,
    wy: f32,
    degrees: f32,
    last_ptr: Pos2,
    /// Ctrl when the drag began: the deformer changes, what it holds
    /// stays (Cubism's table); without it the centre carries its art.
    keep: bool,
    /// Alt on the handle: only the handle's length changes.
    handle_only: bool,
    /// The centre dragged without Ctrl: the keyform it moves in and its
    /// stored origin, for the live preview.
    origin_base: Option<(usize, f32, f32)>,
    /// The round scale handle is held: how far from the centre the press
    /// was, the factor so far, and (without Ctrl) the keyform and stored
    /// scale for the live preview.
    scaling: bool,
    scale_from: f32,
    factor: f32,
    scale_base: Option<(usize, f32)>,
    /// Auto IK: a bone dragged by its tip bends its chain instead.
    ik: Option<IkDrag>,
}

/// Auto IK on a bone's tip drag: the chain that bends, root first, each
/// bone's keyform and stored angle there (None between keys), and the
/// turns so far, live in the puppet until the release.
struct IkDrag {
    chain: Vec<usize>,
    base: Vec<Option<(usize, f32)>>,
    turns: Vec<f32>,
}

impl RotDrag {
    /// The turn so far; Shift holds it to 45 degree steps.
    fn turn(&self, shift: bool) -> f32 {
        if shift { (self.degrees / 45.0).round() * 45.0 } else { self.degrees }
    }
}

/// The rotation deformer's round scale handle: a ring this far from its
/// centre, in screen pixels.
const ROT_RING: f32 = 26.0;

/// What the canvas's right-click menu can do.
enum CanvasCmd {
    // in Mesh Edit
    MergePoints,
    DeletePoints,
    Mesh(MeshAction),
    FinishMeshEdit,
    // on an art mesh, or the selection it is in
    EditMesh(usize),
    RenameMesh(usize),
    ClipBy(usize),
    CopyIds(usize),
    CreateAround(usize, bool),
    SelectParent(usize),
    Flip(usize, bool),
    ToggleShown(usize),
    ToggleLock(usize),
    DeleteMeshes(usize),
    // on the selected deformer
    Def(DefCmd),
}

/// What a live drag is rewriting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LiveTarget {
    Mesh(usize),
    Warp(usize),
}

/// The core edit target a live drag's object is.
fn twin_target(t: LiveTarget) -> ayatsuri_core::edit::Target {
    match t {
        LiveTarget::Mesh(m) => ayatsuri_core::edit::Target::ArtMesh(m),
        LiveTarget::Warp(d) => ayatsuri_core::edit::Target::Deformer(d),
    }
}

type BrushPlan = Vec<(LiveTarget, usize, Vec<(usize, f32, f32)>)>;

type StrokePart = (LiveDrag, Vec<Pos2>, Vec<Vec2>, Option<Vec<f32>>);

struct DeformStroke {
    /// Per object: the drag, its points on screen where the stroke began,
    /// how far each has moved, and the brush selection's weights (#87):
    /// with any painted, only selected points move, scaled by their weight.
    parts: Vec<StrokePart>,
    last: Pos2,
    /// Shift held: where it went down, and the axis the stroke is held to
    /// (true for X) once it has moved far enough to tell.
    lock: Option<(Pos2, Option<bool>)>,
    /// The brush the stroke began with.
    kind: crate::brush::DeformKind,
}

/// Ask for the next animation frame straight away; under an FPS cap the
/// frame limiter at the top of that frame holds it to its slot.
fn pace_anim(wanted: &std::cell::Cell<bool>, ctx: &egui::Context) {
    wanted.set(true);
    ctx.request_repaint();
}

/// A point dropped near a guide lands on it (canvas pixels).
#[derive(Clone, Copy)]
enum GuideCmd {
    /// At a screen point: vertical, horizontal, or both (None).
    At(Option<bool>, Pos2),
    /// The same from a key, only when the mouse is over the canvas.
    Mouse(Option<bool>, Pos2),
    Center,
    AtVertex,
}

/// The guide images that sit under the model (`above` false) or over it,
/// at their place and scale on the canvas, faded by their opacity.
fn paint_guide_images(
    ui: &Ui,
    vp: &egui::Painter,
    s: &mut Session,
    origin: Pos2,
    scale: f32,
    above: bool,
) {
    for i in 0..s.guide_images.len() {
        let Some(g) = s.guide_images.get(i) else { break };
        if !g.visible || g.above != above || g.opacity <= 0.0 {
            continue;
        }
        let (x, y, k, a) = (g.x, g.y, g.scale.max(0.0), g.opacity.clamp(0.0, 1.0));
        let Some(tex) = s.guide_texture(ui.ctx(), i) else { continue };
        let size = tex.size_vec2() * k * scale;
        if size.x < 0.5 || size.y < 0.5 {
            continue;
        }
        let rect = Rect::from_min_size(pos2(origin.x + x * scale, origin.y + y * scale), size);
        vp.image(
            tex.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE.gamma_multiply(a),
        );
    }
}

fn snap_to_guides(guides: &[ayatsuri_format::GuideLine], q: [f32; 2], tolerance: f32) -> [f32; 2] {
    let mut out = q;
    for g in guides {
        if g.vertical && (q[0] - g.at).abs() < tolerance {
            out[0] = g.at;
        }
        if !g.vertical && (q[1] - g.at).abs() < tolerance {
            out[1] = g.at;
        }
    }
    out
}

/// A point drag shown live on the model: the keyform being edited, its
/// numbers as they were, and the object's local positions at the grab.
/// Each frame the keyform is rewritten from these, so the art (and
/// everything a warp holds) follows the pointer without an undo step per
/// frame; on release they go back and one real edit lands.
struct LiveDrag {
    target: LiveTarget,
    keyform: usize,
    base: Vec<f32>,
    local: Vec<f32>,
    parent: Option<u32>,
}

impl LiveDrag {
    fn start(puppet: &mut ayatsuri_core::Puppet, target: LiveTarget) -> Option<Self> {
        let values: Vec<f32> =
            (0..puppet.model().parameters.len()).map(|i| puppet.value(i)).collect();
        let (edit_target, local, parent) = match target {
            LiveTarget::Mesh(m) => (
                ayatsuri_core::edit::Target::ArtMesh(m),
                puppet.mesh_local_positions(m)?,
                puppet.model().art_meshes.get(m)?.parent_deformer,
            ),
            LiveTarget::Warp(d) => (
                ayatsuri_core::edit::Target::Deformer(d),
                puppet.warp_local_grid(d)?,
                puppet.model().deformers.get(d)?.parent_deformer,
            ),
        };
        let keyform = ayatsuri_core::keyform::keyform_at(puppet.model(), edit_target, &values)?;
        let mut me = Self { target, keyform, base: Vec::new(), local, parent };
        me.base = me.form(puppet)?.to_vec();
        Some(me)
    }

    fn form<'a>(&self, puppet: &'a mut ayatsuri_core::Puppet) -> Option<&'a mut [f32]> {
        match self.target {
            LiveTarget::Mesh(m) => puppet.mesh_keyform_mut(m, self.keyform),
            LiveTarget::Warp(d) => puppet.warp_keyform_mut(d, self.keyform),
        }
    }

    /// Write the keyform as the drag has it: `shifts` are screen moves.
    fn show(&self, puppet: &mut ayatsuri_core::Puppet, shifts: &[(usize, Vec2)], k_unit: f32) {
        let moves: Vec<(usize, f32, f32)> = shifts
            .iter()
            .map(|&(i, d)| {
                let px = self.local.get(i * 2).copied().unwrap_or(0.0);
                let py = self.local.get(i * 2 + 1).copied().unwrap_or(0.0);
                let (dx, dy) =
                    parent_delta(puppet, self.parent, px, py, d.x * k_unit, d.y * k_unit);
                (i, dx, dy)
            })
            .collect();
        if let Some(form) = self.form(puppet) {
            form.copy_from_slice(&self.base);
            for (i, dx, dy) in moves {
                if let Some(x) = form.get_mut(i * 2) {
                    *x += dx;
                }
                if let Some(y) = form.get_mut(i * 2 + 1) {
                    *y += dy;
                }
            }
        }
    }

    /// Write the keyform from new local positions (a Bezier drag's grid).
    fn show_local(&self, puppet: &mut ayatsuri_core::Puppet, new_local: &[f32]) {
        let (base, local) = (self.base.clone(), self.local.clone());
        if let Some(form) = self.form(puppet)
            && form.len() == new_local.len()
        {
            for (i, f) in form.iter_mut().enumerate() {
                let (b, o, n) = (
                    base.get(i).copied().unwrap_or(0.0),
                    local.get(i).copied().unwrap_or(0.0),
                    new_local.get(i).copied().unwrap_or(0.0),
                );
                *f = b + (n - o);
            }
        }
    }

    fn restore(&self, puppet: &mut ayatsuri_core::Puppet) {
        let base = self.base.clone();
        if let Some(form) = self.form(puppet)
            && form.len() == base.len()
        {
            form.copy_from_slice(&base);
        }
    }
}

/// One object under a box over several: a mesh or warp keyform, or a
/// rotation deformer's origin (one point).
#[derive(Clone, Copy, PartialEq)]
enum GroupObj {
    Live(LiveTarget),
    Origin(usize),
}

/// A rotation deformer origin under a live group preview: deformer,
/// keyform, the stored origin and the blended local one.
type LiveOrigin = (usize, usize, (f32, f32), (f32, f32));

/// A live preview for a box over several objects: while the box is dragged
/// each object shows its points where the box has them, and everything is
/// put back before the edit lands (or the drag ends).
#[derive(Default)]
struct LiveGroup {
    live: Vec<LiveDrag>,
    origins: Vec<LiveOrigin>,
}

impl LiveGroup {
    /// Put every object back; true when something was showing.
    fn restore(&mut self, puppet: &mut ayatsuri_core::Puppet) -> bool {
        let any = !self.live.is_empty() || !self.origins.is_empty();
        for l in self.live.drain(..) {
            l.restore(puppet);
        }
        for (d, k, (x, y), _) in self.origins.drain(..) {
            if let Some((ox, oy)) = puppet.rotation_origin_mut(d, k) {
                (*ox, *oy) = (x, y);
            }
        }
        any
    }

    /// Show a drag: `from` is where the dragged points started, `pts` where
    /// they are now, `owner` whose point each is. With no drag (or a
    /// marquee) it puts everything back. True when the puppet changed.
    fn update(
        &mut self,
        puppet: &mut ayatsuri_core::Puppet,
        from: Option<&[(usize, Pos2)]>,
        pts: &[Pos2],
        owner: &[(GroupObj, usize)],
        k_unit: f32,
    ) -> bool {
        let Some(from) = from else { return self.restore(puppet) };
        if self.live.is_empty() && self.origins.is_empty() {
            let values: Vec<f32> =
                (0..puppet.model().parameters.len()).map(|i| puppet.value(i)).collect();
            let mut seen: Vec<GroupObj> = Vec::new();
            for &(obj, _) in owner {
                if seen.contains(&obj) {
                    continue;
                }
                seen.push(obj);
                match obj {
                    GroupObj::Live(t) => {
                        if let Some(l) = LiveDrag::start(puppet, t) {
                            self.live.push(l);
                        }
                    }
                    GroupObj::Origin(d) => {
                        let target = ayatsuri_core::edit::Target::Deformer(d);
                        let k = ayatsuri_core::keyform::keyform_at(puppet.model(), target, &values);
                        let local = puppet.rotation_local_origin(d);
                        if let (Some(k), Some(local)) = (k, local)
                            && let Some((x, y)) = puppet.rotation_origin_mut(d, k)
                        {
                            let stored = (*x, *y);
                            self.origins.push((d, k, stored, local));
                        }
                    }
                }
            }
        }
        let mut per: Vec<(GroupObj, Vec<(usize, Vec2)>)> = Vec::new();
        for &(i, p0) in from {
            let (Some(&(obj, vi)), Some(&p)) = (owner.get(i), pts.get(i)) else { continue };
            match per.iter_mut().find(|(o, _)| *o == obj) {
                Some((_, v)) => v.push((vi, p - p0)),
                None => per.push((obj, vec![(vi, p - p0)])),
            }
        }
        let shifts_of = |obj: GroupObj| {
            per.iter().find(|(o, _)| *o == obj).map(|(_, v)| v.as_slice()).unwrap_or(&[])
        };
        for l in &self.live {
            l.show(puppet, shifts_of(GroupObj::Live(l.target)), k_unit);
        }
        for &(d, k, (x, y), (lx, ly)) in &self.origins {
            let shift = shifts_of(GroupObj::Origin(d)).first().map(|s| s.1).unwrap_or(Vec2::ZERO);
            let parent = puppet.model().deformers.get(d).and_then(|x| x.parent_deformer);
            let (dx, dy) = parent_delta(puppet, parent, lx, ly, shift.x * k_unit, shift.y * k_unit);
            if let Some((ox, oy)) = puppet.rotation_origin_mut(d, k) {
                (*ox, *oy) = (x + dx, y + dy);
            }
        }
        true
    }
}

/// Keep `live` on `target` (starting it, or switching from another
/// object), or put back whatever it was showing when nothing is dragged.
fn live_for(
    live: &mut Option<LiveDrag>,
    puppet: &mut ayatsuri_core::Puppet,
    target: Option<LiveTarget>,
) {
    let same = live.as_ref().map(|l| l.target) == target;
    if !same {
        if let Some(old) = live.take() {
            old.restore(puppet);
        }
        *live = target.and_then(|t| LiveDrag::start(puppet, t));
    }
}

/// A deform path point as skinning takes it: a triangle and the weights
/// of its corners.
type SkinPin = (usize, [f32; 3]);

/// A deform path control point, pinned to a triangle of its mesh so the
/// path rides along as the mesh deforms between poses.
#[derive(Clone, Copy)]
struct PathPin {
    tri: usize,
    w: [f32; 3],
}

/// Results coming back from background threads.
/// A Deformer palette menu choice, run once the palette is drawn.
/// What a Parts palette mesh row's menu asked for.
/// Model Template's dialog: pick a template to apply (the built-in ones
/// first, then those saved in the templates folder), or name one to save
/// from this model. `after_import` words it as the start of a new model.
enum TemplateDlg {
    Apply { list: Vec<crate::templates::Template>, pick: usize, after_import: bool },
    Save { name: String, description: String },
}

impl TemplateDlg {
    fn apply(after_import: bool) -> TemplateDlg {
        let mut list = crate::templates::built_in();
        list.extend(crate::templates::saved().into_iter().map(|(_, t)| t));
        TemplateDlg::Apply { list, pick: 0, after_import }
    }
}

/// Cubism's New Part dialog as it is filled in.
struct NewPartDlg {
    name: String,
    id: String,
    order: f32,
    /// Put selected objects into children.
    take: bool,
}

enum MeshRowCmd {
    /// A click on the row; the palette applies Ctrl / Shift picking.
    Click(usize),
    Delete(usize),
    ClipBy(usize),
    /// Group into New Part: this mesh, or the pick it is in.
    Group(usize),
    Rename(usize),
    /// Flip this mesh (with the pick it is in), horizontally or not.
    Flip(usize, bool),
}

enum DefCmd {
    /// Create a warp (true) or rotation deformer around this object.
    Create(bool, Sel),
    CreateForSelection(bool),
    Rename(usize),
    RenameMesh(usize),
    /// Change this warp's conversion divisions.
    Division(usize),
    /// Flip this deformer (with the pick it is in): horizontally or not,
    /// and the warp alone (what it holds staying put) or with its content.
    Flip(usize, bool, bool),
    /// Flip this art mesh (with the pick it is in), horizontally or not.
    FlipMesh(usize, bool),
    Delete(usize),
    /// Copy this deformer (with the pick it is in) beside itself, keyforms
    /// and all, without what is under it.
    DuplicateAlone(usize),
    /// Delete this art mesh (with the rest of the pick when it is in it).
    DeleteMesh(usize),
    /// Pick this art mesh's clipping masks on the canvas.
    ClipBy(usize),
    /// A mesh's deform path at an edit level: open it with the path tool,
    /// or remove it.
    EditPath(usize, u8),
    DeletePath(usize, u8),
    /// Move this object under that deformer (None: under no deformer).
    Reparent(Child, Option<usize>),
    /// An armature row's command, run as the Bones palette runs it.
    Bones(BoneCmd),
}

/// What a native file dialog running on its own thread was opened for;
/// the frame loop finishes the job when the path comes back.
pub(crate) enum PickFor {
    /// Save As; `then_close` carries an Unsaved Changes close (0 the
    /// model, 1 the window) to finish once the save lands.
    SaveAs {
        then_close: Option<u8>,
    },
    /// Width in pixels, JPEG rather than PNG, transparent background.
    ExportImage(u32, bool, bool),
    RenderFolder,
    ExportMoc3(Box<ExportDlg>),
    /// Save As for the Cubism Editor project.
    ExportCmo3(Box<ExportDlg>),
    WorkspaceExport,
    WorkspaceImport,
    ImportMotion,
    /// A sound file added to the current composition as a layer.
    ImportAudio,
    /// A .psd or .kra added to the open model.
    ImportPaint,
    /// An updated .psd or .kra whose art replaces the matching meshes' art.
    ReimportPaint,
    /// A PNG or JPEG added to the open model as one mesh.
    ImportImage,
    /// A PNG or JPEG laid under the model as a guide image.
    ImportGuideImage,
    /// The scene's parameter controllers to .paramctrl3.json, and back.
    ExportControllers,
    ImportControllers,
}

enum BgJob {
    Picked(Option<PathBuf>),
    Loaded(PathBuf, Box<Result<Session, String>>),
}

/// A finished path bend: the control point, where it was dropped, each
/// vertex's screen offset, and the parent-space positions at the grab.
type PathFinish = (usize, Pos2, Vec<(usize, Vec2)>, Vec<f32>);

#[derive(Clone, Copy)]
struct ArtGrab {
    anchor: usize,
    part: u8,
    start: [f32; 2],
    orig: [f32; 6],
}

/// A deform path control point being dragged. With the Deform Path tool
/// it only moves the point; with the arrow tool the mesh follows the path.
struct PathGrab {
    mesh: usize,
    point: usize,
    start: Pos2,
    ptr: Pos2,
    /// Present when the drag deforms (arrow tool): ties fixed at the grab.
    bind: Option<point_edit::PathBind>,
    /// Ctrl at the start: the control point moves alone, nothing bends.
    control: bool,
    verts: Vec<Pos2>,
    local: Vec<f32>,
}
/// The one-click mesh operations Cubism's Tool Details offers.
#[derive(Clone, Copy, PartialEq)]
enum MeshAction {
    AutoMesh,
    Reset,
    /// Every point and face gone, to draw the mesh from scratch.
    Clear,
    AutoConnect,
    Divide,
    Bind,
    Unbind,
}

/// What the crash dialog shows, plus where the work was rescued to.
struct CrashShown {
    message: String,
    location: String,
    recovery: Option<PathBuf>,
    count: u32,
}

/// The New Animation (or New Composition) dialog's working copy.
struct AnimNew {
    name: String,
    fps: f32,
    duration: f32,
    looped: bool,
    /// A composition of layers rather than a scene of curves.
    comp: bool,
}

/// A menu button whose popup holds a text box: clicks inside (typing in
/// it) keep it open, a click outside or `ui.close()` shuts it.
fn search_menu<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> egui::Response {
    use egui::containers::menu::{MenuButton, MenuConfig};
    MenuButton::new(label)
        .config(MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside))
        .ui(ui, add)
        .0
}

/// Layers that played `old` play `new` from now on, so a renamed scene
/// or composition keeps its place in every composition.
fn rename_source(s: &mut crate::session::Session, old: &str, new: &str, comp: bool) {
    for c in &mut s.compositions {
        for l in &mut c.layers {
            let hit = match &l.source {
                ayatsuri_format::LayerSource::Scene(n) => !comp && n == old,
                ayatsuri_format::LayerSource::Composition(n) => comp && n == old,
                ayatsuri_format::LayerSource::Audio(_) => false,
            };
            if hit {
                l.source = if comp {
                    ayatsuri_format::LayerSource::Composition(new.to_string())
                } else {
                    ayatsuri_format::LayerSource::Scene(new.to_string())
                };
            }
        }
    }
}

/// The Animation details dialog: the current scene's or composition's
/// name, rate, length and loop, and frames to open up or take out.
struct AnimDetails {
    name: String,
    fps: f32,
    duration: f32,
    looped: bool,
    frames: i64,
}

/// The Bake Animation from Physics dialog's working copy.
struct PhysBake {
    /// Each physics group's name and the output parameter ids it drives.
    groups: Vec<(String, Vec<String>)>,
    /// The parameter ids ticked for baking.
    picked: Vec<String>,
    /// The frame range to key, inclusive, and the scene's last frame.
    first: u32,
    last: u32,
    end: u32,
    /// Fitted curves (true) or a key on every frame.
    curves: bool,
    /// The curves' tolerance, in percent of each parameter's range.
    tolerance: f32,
}

/// The Export as moc3 dialog's working copy.
#[derive(Clone)]
pub(crate) struct ExportDlg {
    pub(crate) name: String,
    pub(crate) version: usize,
    pub(crate) physics: bool,
    pub(crate) motions: bool,
    pub(crate) expressions: bool,
    /// 0 moc3, 1 cmo3, 2 image.
    pub(crate) tab: usize,
    pub(crate) image_width: u32,
    pub(crate) jpeg: bool,
    pub(crate) transparent: bool,
    /// moc3: the texture pages' longer side as written, when resized.
    pub(crate) texture_size: Option<u32>,
    /// moc3: the export warnings for a version, made once per opening
    /// (baking the bones for its report is too slow to redo every frame).
    pub(crate) warnings: Option<(usize, Vec<String>)>,
    /// cmo3: which Cubism Editor the project is written for.
    pub(crate) cmo3_editor: ayatsuri_import::Cmo3Editor,
}

/// The New Model dialog's working copy.
struct ModelNew {
    name: String,
    author: String,
    width: f32,
    height: f32,
    ppu: f32,
    std_params: bool,
    /// Record a timelapse beside the project, from the Settings default.
    timelapse: bool,
}

impl Default for ModelNew {
    fn default() -> Self {
        Self {
            name: "untitled".into(),
            author: String::new(),
            width: 2048.0,
            height: 2048.0,
            ppu: 1024.0,
            timelapse: true,
            std_params: true,
        }
    }
}

/// The Add Parameter dialog's working copy.
struct ParamNew {
    name: String,
    id: String,
    min: f32,
    default: f32,
    max: f32,
    group: usize,
    /// Drives blend shapes instead of keyforms (Cubism 5.0).
    blend_shape: bool,
}

/// The Edit Parameter dialog's working copy.
struct ParamEdit {
    index: usize,
    name: String,
    id: String,
    min: f32,
    default: f32,
    max: f32,
    repeat: bool,
}

pub(crate) struct TextureHandleCache {
    pub(crate) dark: bool,
    pub(crate) handle: egui::TextureHandle,
}

impl Default for EditorUi {
    fn default() -> Self {
        let mut prefs = Prefs::load();
        // tests never touch the saved preferences
        let whats_new = !cfg!(test) && crate::whats_new::first_start(&mut prefs);
        let check_updates = !prefs.update_check_off;
        let bones_on = prefs.bones_on();
        let ask_ffmpeg = !prefs.ffmpeg_prompt_off;
        crate::i18n::set_language(prefs.language.as_deref().unwrap_or("system"));
        let pending_import = if prefs.reopen_last { prefs.recents.first().cloned() } else { None };
        let layout = prefs.workspace_modeling.clone().unwrap_or_else(dock::default_workspace);
        Self {
            last_layout: layout.clone(),
            layout,
            workspace: Workspace::Modeling,
            session: None,
            selected: None,
            param_focus: false,
            log_view: log::Level::Info,
            pending_import,
            view_zoom: 1.0,
            view_pan: Vec2::ZERO,
            prefs,
            tool: Tool::Arrow,
            show_about: false,
            show_whats_new: whats_new,
            update_win: crate::whats_new::UpdateWindow::default(),
            about: crate::windows::about::AboutState::default(),
            // tests never reach the network
            update: crate::update::UpdateState::new(check_updates && !cfg!(test)),
            ffmpeg_prompt: crate::ffmpeg::Prompt::new(ask_ffmpeg && !cfg!(test)),
            export_overwrite: None,
            show_settings: false,
            show_api_window: false,
            key_filter: String::new(),
            picking: None,
            dialog_pick: None,
            loading: None,
            exporting: None,

            rpc: None,
            rpc_id: String::new(),

            dev_physics_done: false,
            startup_done: false,

            show_stats: false,
            timelapse_view: None,
            render_win: None,
            atlas_win: None,
            skin_dlg: None,
            sphere_dlg: None,
            rotate3d_dlg: None,
            show_physics: false,
            phys_sel: 0,
            phys_tab: 0,
            phys_edit: None,
            phys_auto_max: true,
            phys_peak_cache: Vec::new(),
            phys_preset: 0,
            phys_zoom: 1.0,
            phys_page: physics_page::PhysPage::default(),

            phys_prev: Vec::new(),
            phys_prev_sig: 0,
            phys_prev_drive: 0.0,
            phys_prev_until: 0.0,

            physics_on: true,
            follow_cursor: false,
            breath_on: false,
            breath: Default::default(),
            follow: Vec2::ZERO,
            edit_level: 2,
            rebind: None,
            logged_sel: None,
            logged_param: None,
            logged_tool: Tool::Arrow,
            logged_open: 0,
            sent_title: String::new(),
            heartbeat: 0.0,
            anim_time: 0.0,
            anim_playing: false,
            space_dragged: false,
            expressions: crate::expressions::Expressions::default(),
            expr_base: Vec::new(),
            expr_shown: None,
            audio_out: None,
            audio_at: None,
            audio_devices: None,
            mixer: crate::mixer::Mixer::default(),
            anim_templates: crate::anim_templates::Palette::default(),
            anim_autokey: true,
            anim_applied: f32::NAN,
            anim_was_playing: false,
            play_pose: Vec::new(),
            timeline: crate::timeline::Timeline::default(),
            new_anim: None,
            anim_details: None,
            phys_bake: None,
            export_dlg: None,
            def_collapsed: std::collections::HashSet::new(),
            def_locked: std::collections::HashSet::new(),
            mesh_locked: std::collections::HashSet::new(),

            part_collapsed: std::collections::HashSet::new(),
            folds: FoldMemory::default(),
            part_eyes: eye_paint::EyePaint::new("parts"),
            def_eyes: eye_paint::EyePaint::new("deformers"),
            crash: None,
            last_autosave: std::time::Instant::now(),
            new_param: None,
            new_folder: None,
            new_part: None,
            template_dlg: None,
            folder_from: Vec::new(),
            new_model: None,
            show_model_info: false,
            random_pose: Default::default(),
            show_work_time: false,
            last_activity: None,
            gpu: false,
            theme_applied: false,
            logo: None,
            home_wash: None,
            doro: Default::default(),
            show_ws_save: false,
            draw_spread: None,
            ws_name: String::new(),
            show_ws_manage: false,
            settings_tab: 0,
            settings_pos: None,
            frame_undo_depth: 0,
            frame_at: None,
            frame_dt: 1.0 / 60.0,
            anim_wanted: std::cell::Cell::new(false),
            anim_slot: None,
            def_rename: None,
            def_division: None,
            td_division: None,
            toolbar_reset: false,
            live_drag: None,
            live_twin: None,
            live_group: LiveGroup::default(),
            dev_mesh_done: false,
            dev_def_done: false,
            dev_def_logged: false,
            mesh_art: None,
            stroke_edit: None,
            bones: bones::BoneState::default(),
            bone_pal: bone_palette::BonePalette::default(),
            bones_tab_was: bones_on,
            stroke_confirm: false,
            mesh_edit_was: None,
            dev_mesh_logged: false,
            rot_live: None,
            rot_handle: Default::default(),
            api: Default::default(),
            recovery: Default::default(),
            recovering: None,
            tool_opts: ToolOptions::default(),
            pc: param_ctrl::PcState::default(),
            lasso: Vec::new(),
            sel_param: None,
            param_edit: None,
            pmenu: param_menu::ParamMenuState::default(),
            mirror_mark: None,
            deformer_dialog: None,
            multi_sel: Vec::new(),
            part_pick: Vec::new(),
            parts_dnd_off: false,
            highlight_children: false,
            highlight_overlap: false,
            atlas_view: false,
            part_anchor: None,
            def_pick: Vec::new(),
            def_anchor: None,
            def_row_anchor: None,
            palette_hover: None,
            part_search: String::new(),
            def_search: String::new(),
            mesh_anchor: None,
            clip_pick: None,
            clip_also: Vec::new(),
            pending_create: None,
            pending_bone: None,
            last_param_id: None,
            last_def_id: None,
            pending_guide: None,
            ctx_click: None,
            ctx_layers: Vec::new(),
            ctx_tree: Vec::new(),
            canvas_cmd: None,
            ctx_mesh_list: false,
            show_guide_settings: false,
            show_guide_image_settings: false,
            focus_request: false,
            focus_search: false,
            form_clip: None,
            form_clip_full: None,
            blend_dlg: None,
            mesh_edit: None,
            mesh_drag: None,
            mesh_mode: 0,
            mesh_picked: std::collections::BTreeSet::new(),
            mesh_picked_on: None,
            mesh_lasso: Vec::new(),
            point_clip: None,
            point_clip_cmd: None,
            mesh_clip: None,
            mesh_clip_cmd: None,
            mesh_autoconnect: true,
            erase_marked: std::collections::BTreeSet::new(),
            mesh_edit_also: Vec::new(),
            mesh_edit_solo: None,
            mesh_solo: false,
            cut_sweep: None,
            cut_marked: std::collections::BTreeSet::new(),
            pick_radius: 8.0,
            connect_rebuild: true,
            connect_protect: true,
            selected_glue: None,
            glue_mode: 0,
            glue_strength: 0.3,
            glue_tolerance: 4.0,
            glue_stroke: std::collections::HashMap::new(),
            brush_tap: None,
            glue_compat: None,
            edge_first: None,
            pending_edges: std::collections::HashMap::new(),
            mesh_snapshot: None,
            deform_paths: std::collections::HashMap::new(),
            path_grab: None,
            path_press: None,
            art_draft: None,
            art_grab: None,
            art_edit: None,
            art_style: ayatsuri_format::model::ArtPath::default(),
            art_finish: false,
            art_pick: None,
            color_pick: None,
            color_picked: None,
            clip_with: None,
            clip_search: String::new(),
            clip_ids: None,
            clip_group_name: String::new(),
            clip_invert: false,
            dbrush: None,
            tdeform: None,
            tdeform_cols: 3,
            tdeform_rows: 3,
            tdeform_paused_physics: false,
            tdeform_error: None,
            dbrush_kind: crate::brush::DeformKind::Push,
            dbrush_sets: crate::brush::KindSettings::default(),
            guide_tap: None,
            pen: Default::default(),
            clip_keys: Default::default(),
            show_guides: true,
            show_guide_images: true,
            mirror_edit: false,
            mirror_at: None,
            mirror_to_pick: false,
            guide_drag: None,
            art_pending: None,
            pick_pages: std::collections::HashMap::new(),
            pick_alpha: AlphaPages::default(),
            last_pick: None,
            notice: None,
            path_width: 80.0,
            path_hardness: 0.5,

            pts: point_edit::PointState::default(),
            warp_bezier: true,
            disp: tool_details::DisplayOpts::default(),
            brush_w: std::collections::HashMap::new(),
            brush_weight: 0.11,
            bsel_shape: crate::brush::Shape::Circle,
            bsel_angle: 0.0,
            brush_last: None,

            bezier_div: std::collections::HashMap::new(),
            bez_drag: None,

            rot_drag: None,
            confirm_close: None,
            force_close: false,
            home_thumbs: std::collections::HashMap::new(),
            home_rename: None,
            home_note: None,
        }
    }
}

/// Convert a model-space delta to a point's parent space by probing the
/// parent deformer's local jacobian with finite differences.
/// Pin a point to the mesh: the triangle it sits in, else the triangle
/// it is closest to (weights then extrapolate), as barycentric weights.
fn pin_at(pts: &[Pos2], idx: &[u16], p: Pos2) -> Option<PathPin> {
    let mut best: Option<(PathPin, f32)> = None;
    for (tri, t) in idx.as_chunks::<3>().0.iter().enumerate() {
        let (Some(&a), Some(&b), Some(&c)) =
            (pts.get(t[0] as usize), pts.get(t[1] as usize), pts.get(t[2] as usize))
        else {
            continue;
        };
        let den = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
        if den.abs() < 1e-6 {
            continue;
        }
        let w0 = ((b.y - c.y) * (p.x - c.x) + (c.x - b.x) * (p.y - c.y)) / den;
        let w1 = ((c.y - a.y) * (p.x - c.x) + (a.x - c.x) * (p.y - c.y)) / den;
        let w = [w0, w1, 1.0 - w0 - w1];
        let worst = w[0].min(w[1]).min(w[2]);
        if best.as_ref().is_none_or(|(_, bw)| worst > *bw) {
            best = Some((PathPin { tri, w }, worst));
        }
    }
    best.map(|(p, _)| p)
}

/// Where a pinned path point sits on the mesh now.
fn pin_pos(pin: PathPin, pts: &[Pos2], idx: &[u16]) -> Option<Pos2> {
    let t = idx.get(pin.tri * 3..pin.tri * 3 + 3)?;
    let mut out = Vec2::ZERO;
    for (&v, &w) in t.iter().zip(&pin.w) {
        out += pts.get(v as usize)?.to_vec2() * w;
    }
    Some(out.to_pos2())
}

fn nearest_within(pts: &[Pos2], p: Pos2, reach: f32) -> Option<usize> {
    pts.iter()
        .enumerate()
        .map(|(i, q)| (i, q.distance(p)))
        .filter(|(_, d)| *d < reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// A deform path: the line, control points, and around each point the red
/// width circle with the blue hardness circle inside, as in Cubism.
fn draw_path(vp: &egui::Painter, pts: &[Pos2], width: f32, hardness: f32, hot: Option<usize>) {
    // the curve the mesh follows, not straight lines between the points
    if pts.len() > 1 {
        let ctrl: Vec<Vec2> = pts.iter().map(|p| p.to_vec2()).collect();
        let curve: Vec<Pos2> =
            crate::bend_path::Curve::new(&ctrl).pts.iter().map(|p| p.to_pos2()).collect();
        vp.add(egui::Shape::line(curve, Stroke::new(1.6, theme::pal().warp_green)));
    }
    for (i, &p) in pts.iter().enumerate() {
        vp.circle_stroke(p, width, Stroke::new(1.0, theme::pal().rotation_red.gamma_multiply(0.5)));
        vp.circle_stroke(
            p,
            width * hardness.clamp(0.0, 1.0),
            Stroke::new(1.0, Color32::from_rgb(0x4E, 0x8F, 0xD9).gamma_multiply(0.6)),
        );
        let r = if hot == Some(i) { 5.0 } else { 3.6 };
        vp.circle(p, r, theme::pal().warp_green, Stroke::new(1.0, Color32::WHITE));
    }
}

/// A brush selection's weights: each painted point in the weight colour,
/// as strong as its weight.
fn draw_weights(vp: &egui::Painter, pts: &[Pos2], w: Option<&Vec<f32>>, col: Color32) {
    let Some(w) = w else { return };
    for (p, &wt) in pts.iter().zip(w) {
        if wt > 1e-3 {
            vp.circle_filled(*p, 3.0 + 3.0 * wt, col.gamma_multiply(wt.clamp(0.0, 1.0)));
        }
    }
}

/// What a pivot drag changes: each keyform's origin shift (parent space),
/// and the one offset every child takes (the deformer's local space).
type PivotMove = (Vec<(f32, f32)>, (f32, f32));

/// A rotation deformer pivot drag of (drag_x, drag_y) canvas units, worked
/// out at the current pose: the offset every child takes so nothing moves
/// now, and each keyform's origin shift that keeps the pivot on the same
/// spot of the mesh in that keyform. A keyform is one stored pose of the
/// deformer (its angle, origin and scale at one parameter value). None when
/// the parameters sit between keyforms, where there is no single one to
/// anchor to.
fn pivot_move(
    puppet: &ayatsuri_core::Puppet,
    deformer: usize,
    drag_x: f32,
    drag_y: f32,
) -> Option<PivotMove> {
    let model = puppet.model();
    let def = model.deformers.get(deformer)?;
    let rot = def.kind.rotation()?;
    let values: Vec<f32> = (0..model.parameters.len()).map(|i| puppet.value(i)).collect();
    // the keyform the parameters sit on right now
    let current = ayatsuri_core::keyform::keyform_at(
        model,
        ayatsuri_core::edit::Target::Deformer(deformer),
        &values,
    )?;
    let state = puppet.rotation_state(deformer)?;
    // children satisfy world = origin + M * child, M = scale * turn(angle) *
    // flip; the child offset that cancels the drag is -(M^-1 * drag)
    let (sin, cos) = state.angle.to_radians().sin_cos();
    let flip_x = if state.reflect_x { -1.0 } else { 1.0 };
    let flip_y = if state.reflect_y { -1.0 } else { 1.0 };
    let scale = if state.scale.abs() > 1e-6 { state.scale } else { 1.0 };
    let child = (
        -(flip_x * (cos * drag_x + sin * drag_y)) / scale,
        -(flip_y * (-sin * drag_x + cos * drag_y)) / scale,
    );
    // every other keyform's origin moves by the drag, turned and scaled by
    // how that keyform differs from the current one
    let current_angle = rot.angles.get(current).copied()?;
    let current_scale = rot.scales.get(current).copied().filter(|v| v.abs() > 1e-6).unwrap_or(1.0);
    let parent = def.parent_deformer;
    let mut deltas = Vec::with_capacity(rot.angles.len());
    for keyform in 0..rot.angles.len() {
        let angle = rot.angles.get(keyform).copied().unwrap_or(current_angle);
        let turn = (angle - current_angle).to_radians();
        let scale_ratio = rot.scales.get(keyform).copied().unwrap_or(1.0) / current_scale;
        let (turn_sin, turn_cos) = turn.sin_cos();
        let shift_x = scale_ratio * (turn_cos * drag_x - turn_sin * drag_y);
        let shift_y = scale_ratio * (turn_sin * drag_x + turn_cos * drag_y);
        let origin_x = rot.origins_x.get(keyform).copied().unwrap_or(0.0);
        let origin_y = rot.origins_y.get(keyform).copied().unwrap_or(0.0);
        deltas.push(parent_delta(puppet, parent, origin_x, origin_y, shift_x, shift_y));
    }
    Some((deltas, child))
}

/// A move of (mdx, mdy) canvas units, as a move in `parent`'s own space for
/// a point at (px, py) there. Exact, not a straight-line guess: warps bend
/// space, so one linear step lands a dragged point short of (or past) the
/// pointer and it visibly jumps on release. Newton steps on the parent's map
/// until the point lands where the pointer let go.
fn parent_delta(
    puppet: &ayatsuri_core::Puppet,
    parent: Option<u32>,
    px: f32,
    py: f32,
    mdx: f32,
    mdy: f32,
) -> (f32, f32) {
    let Some(pd) = parent else { return (mdx, mdy) };
    let pd = pd as usize;
    let map = |x: f32, y: f32| puppet.deformer_point(pd, x, y);
    let (sx, sy) = map(px, py);
    let (tx, ty) = (sx + mdx, sy + mdy);
    let (mut x, mut y) = (px, py);
    for _ in 0..16 {
        let (fx, fy) = map(x, y);
        let (ex, ey) = (tx - fx, ty - fy);
        if ex.abs() + ey.abs() < 1e-6 {
            break;
        }
        let e = 1e-3;
        let (ax, ay) = map(x + e, y);
        let (bx, by) = map(x, y + e);
        let (j00, j10, j01, j11) = ((ax - fx) / e, (ay - fy) / e, (bx - fx) / e, (by - fy) / e);
        let det = j00 * j11 - j01 * j10;
        if det.abs() < 1e-9 || !det.is_finite() {
            break;
        }
        x += (j11 * ex - j01 * ey) / det;
        y += (j00 * ey - j10 * ex) / det;
    }
    (x - px, y - py)
}

/// Everything a shortcut can be rebound to, with Cubism-flavoured defaults.
/// Every shortcut, with Cubism's defaults (docs.live2d.com shortcut list):
/// (category, action id, label, modifiers, key). Rebindable in Settings.
pub(crate) const KEY_ACTIONS: &[(&str, &str, &str, egui::Modifiers, egui::Key)] = {
    use egui::Key as K;
    use egui::Modifiers as M;
    const C: M = M::COMMAND;
    const CS: M = M::COMMAND.plus(M::SHIFT);
    const CA: M = M::COMMAND.plus(M::ALT);
    const CAS: M = M::COMMAND.plus(M::ALT).plus(M::SHIFT);
    const AS: M = M::ALT.plus(M::SHIFT);
    const N: M = M::NONE;
    &[
        ("File", "new-model", "New project", C, K::N),
        ("File", "open", "Open", C, K::O),
        ("File", "save", "Save", C, K::S),
        ("File", "save-as", "Save as", CS, K::S),
        ("File", "close", "Close", C, K::W),
        ("File", "export-image", "Export image", C, K::I),
        ("File", "export-moc3", "Export model", CA, K::S),
        ("File", "shortcuts", "Keyboard shortcuts", CAS, K::K),
        // every menu item gets an entry; Cubism's key when it has one, a few
        // of ours on keys it leaves free, the rest none until you pick one
        ("File", "new-animation", "New Animation…", CS, K::N),
        ("File", "new-composition", "New Composition…", N, K::F35),
        ("File", "export-animation", "Export Animation…", N, K::F35),
        ("File", "export-timelapse", "Export Timelapse…", N, K::F35),
        ("File", "import-motion", "Import Motion…", N, K::F35),
        ("File", "import-audio", "Import Audio…", N, K::F35),
        ("File", "import-artwork", "Import Artwork…", N, K::F35),
        ("File", "import-image", "Import Image as Layer…", N, K::F35),
        ("File", "import-guide-image", "Import Guide Image…", N, K::F35),
        ("File", "reimport-artwork", "Re-import Artwork…", N, K::F35),
        ("File", "project-info", "Project…", N, K::F35),
        ("File", "model-stats", "Model Statistics…", N, K::F35),
        ("File", "settings", "Environment Settings…", C, K::Comma),
        ("File", "exit", "Exit", C, K::Q),
        ("Edit", "undo", "Undo", C, K::Z),
        ("Edit", "redo", "Redo", CS, K::Z),
        ("Edit", "redo-alt", "Redo (alternate)", C, K::Y),
        ("Edit", "select-parent", "Select deformer for parent", C, K::D),
        ("Edit", "rename", "Rename the selected object", N, K::F2),
        (
            "Edit",
            "rename-deformer",
            "Rename the selected deformer, or the selected mesh's",
            M::SHIFT,
            K::F2,
        ),
        ("Modeling", "mesh-edit", "Edit mesh", C, K::E),
        ("Modeling", "auto-mesh", "Automatic mesh generator", CS, K::A),
        ("Modeling", "auto-connect", "Auto connect edges", C, K::R),
        ("Modeling", "glue-bind", "Bind glue", C, K::G),
        ("Modeling", "glue-unbind", "Unbind glue", CS, K::G),
        ("Modeling", "reset-params", "Reset parameters to default", C, K::Num1),
        ("Modeling", "four-corners", "Generate four corner forms", C, K::Num4),
        ("Modeling", "random-pose", "Random Pose…", N, K::F35),
        ("Modeling", "rotate-3d", "3D Rotation Expression…", N, K::F35),
        ("Modeling", "random-pose-play", "Start or stop Random Pose", N, K::F35),
        ("Modeling", "motion-mirror", "Motion Mirroring on the selected parameter", N, K::F35),
        ("Modeling", "lock-selected", "Lock/unlock selected", C, K::Num2),
        ("Modeling", "toggle-visible", "Show/hide selected", C, K::Num3),
        ("Modeling", "hide-unselected", "Hide unselected", CS, K::Num3),
        ("Modeling", "show-all", "Show all", CA, K::Num3),
        ("Tools", "tool-arrow", "Arrow tool", N, K::A),
        ("Tools", "tool-lasso", "Lasso tool", N, K::L),
        ("Tools", "tool-brush", "Brush selection tool", N, K::B),
        ("Tools", "tool-path", "Deform path tool", N, K::P),
        ("Tools", "tool-deform-brush", "Deform Brush", N, K::D),
        ("Tools", "tool-glue", "Glue", N, K::F35),
        ("Tools", "tool-artpath", "ArtPath", N, K::F35),
        ("Tools", "tool-auto-mesh", "Auto Mesh", N, K::F35),
        ("Tools", "tool-warp", "Warp Deformer", N, K::F35),
        ("Tools", "tool-rotation", "Rotation Deformer", N, K::F35),
        ("Tools", "tool-atlas", "Texture Atlas", N, K::F35),
        ("Tools", "tool-param-controller", "Parameter controller tool", N, K::F35),
        ("Tools", "level-1", "Edit level 1", N, K::Num1),
        ("Tools", "level-2", "Edit level 2", N, K::Num2),
        ("Tools", "level-3", "Edit level 3", N, K::Num3),
        ("View", "display-all", "Display all (fit)", C, K::Num0),
        ("View", "focus", "Focus on the selected object", N, K::F),
        ("View", "mirror-edit", "Mirror edit", CS, K::M),
        ("View", "solo", "Solo: show only the selected objects", N, K::S),
        ("View", "highlight-children", "Highlight deformer's child elements", CS, K::D),
        ("View", "zoom-in", "Zoom in", C, K::Equals),
        ("View", "zoom-out", "Zoom out", C, K::Minus),
        ("View", "guide-h-mouse", "Horizontal guide line at the mouse", N, K::H),
        ("View", "guide-v-mouse", "Vertical guide line at the mouse", N, K::V),
        ("View", "guide-both-mouse", "Vertical and horizontal guide lines at the mouse", N, K::G),
        ("View", "guides-clear", "Clear guide lines", M::SHIFT, K::G),
        ("View", "highlight-overlap", "Highlight Overlapping Polygons", N, K::F35),
        // Cubism's key for it
        ("View", "atlas-view", "Switch between Source Image and Texture Atlas", N, K::T),
        ("View", "guides-show", "Show Guide Lines", N, K::F35),
        ("View", "guides-center", "Add Guide Lines in the Center", N, K::F35),
        ("View", "guide-at-vertex", "Add a Guide Line at the Selected Vertex", N, K::F35),
        ("View", "guide-settings", "Guide Line settings…", N, K::F35),
        ("View", "guide-snap", "Snap moving vertices to guide lines", N, K::F35),
        ("View", "guide-images-show", "Show Guide Images", N, K::F35),
        ("View", "guide-images", "Guide Images…", N, K::F35),
        ("View", "smooth-drag", "Smooth movement", N, K::F35),
        ("View", "rulers", "Rulers", N, K::F35),
        ("Edit", "select-all", "Select all", C, K::A),
        ("Edit", "search", "Search", C, K::F),
        ("Edit", "copy-form", "Copy form", CS, K::C),
        ("Edit", "paste-form", "Paste form", CS, K::V),
        ("Edit", "flip-key-h", "Flip this key horizontally", N, K::F35),
        ("Edit", "flip-key-v", "Flip this key vertically", N, K::F35),
        ("Edit", "paste-form-mirror-h", "Paste form mirrored horizontally", N, K::F35),
        ("Edit", "paste-form-mirror-v", "Paste form mirrored vertically", N, K::F35),
        ("Edit", "blend-form", "Blend form", CS, K::B),
        ("Modeling", "revert-original", "Revert to Original", N, K::F35),
        ("Modeling", "update-original", "Update Original Shape", N, K::F35),
        ("Modeling", "clear-originals", "Delete Original Shape of All Deformers", N, K::F35),
        ("Modeling", "select-children", "Select deformer child elements", CA, K::D),
        ("Modeling", "delete-deformer-content", "Delete deformer and its content", C, K::Delete),
        ("Modeling", "lock-unselected", "Lock unselected", CS, K::Num2),
        ("Modeling", "unlock-all", "Unlock all", CA, K::Num2),
        // the temporary deform tool has no keys until you pick some, as in Cubism
        ("Modeling", "temp-zoom", "Temporary deform: Enlarge/Reduce", N, K::F35),
        ("Modeling", "temp-rotation", "Temporary deform: Rotation", N, K::F35),
        ("Modeling", "temp-free", "Temporary deform: Free Transform", N, K::F35),
        ("Modeling", "temp-perspective", "Temporary deform: Perspective", N, K::F35),
        ("Modeling", "temp-distort", "Temporary deform: Distort", N, K::F35),
        ("Modeling", "temp-warp", "Temporary deform: Temporary Warp", N, K::F35),
        ("Modeling", "temp-path", "Temporary deform: Temporary Path", N, K::F35),
        ("Modeling", "temp-deselect", "Deselect the Temporary Deform Tool", N, K::F35),
        ("Modeling", "workspace-modeling", "Modeling Workspace", N, K::F35),
        ("Modeling", "create-warp", "Create Warp Deformer", N, K::F35),
        ("Modeling", "create-rotation", "Create Rotation Deformer", N, K::F35),
        ("Modeling", "sphere-warp", "Sphere Warp…", N, K::F35),
        ("Modeling", "conversion-divisions", "Conversion Divisions…", N, K::F35),
        ("Modeling", "new-part", "New Part", N, K::F35),
        ("Modeling", "group-into-part", "Group into New Part…", N, K::F35),
        ("Modeling", "clip-by", "Clip by…", N, K::F35),
        ("Modeling", "copy-ids", "Copy the selected meshes' IDs", CA, K::C),
        ("Modeling", "skinning", "Skinning…", N, K::F35),
        ("Modeling", "skin-params", "Generate Parameters for Rotation Deformers…", N, K::F35),
        ("Modeling", "skin-path", "Use Deform Path for Skinning", N, K::F35),
        ("Modeling", "texture-atlas", "Texture Atlas…", C, K::T),
        ("Modeling", "artpath-create", "Create ArtPath", N, K::F35),
        ("Modeling", "flip-h", "Flip Horizontally", N, K::F35),
        ("Modeling", "flip-v", "Flip Vertically", N, K::F35),
        ("Modeling", "flip-dlg", "Flip…", N, K::F35),
        ("Modeling", "flip-h-only", "Flip Warp Only Horizontally", N, K::F35),
        ("Modeling", "merge-vertices", "Merge Vertices", N, K::F35),
        ("Modeling", "flip-v-only", "Flip Warp Only Vertically", N, K::F35),
        ("Modeling", "physics", "Physics Settings…", N, K::F35),
        ("Modeling", "template-apply", "Apply Parameter Template…", N, K::F35),
        ("Modeling", "template-save", "Save Parameters as Template…", N, K::F35),
        // these work on the selected parameter
        ("Parameter", "keys-min-max", "Add Keys at Min and Max", N, K::F35),
        ("Parameter", "keys-min-default-max", "Add Keys at Min, Default and Max", N, K::F35),
        ("Parameter", "key-add-single", "Add Single Keyform", N, K::F35),
        ("Parameter", "key-delete-nearest", "Delete Nearest Key", N, K::F35),
        ("Parameter", "extended-interpolation", "Extended Interpolation…", CS, K::I),
        ("Parameter", "param-edit", "Edit Parameter…", N, K::F35),
        ("Parameter", "param-create", "Create Parameter…", N, K::F35),
        ("Parameter", "param-replicate", "Replicate parameters", N, K::F35),
        ("Parameter", "param-delete", "Delete the selected parameter", N, K::F35),
        ("Parameter", "param-link", "Link or unlink the parameter below", N, K::F35),
        ("Parameter", "param-group", "Group into New Folder…", N, K::F35),
        ("Parameter", "param-folder", "Create folder", N, K::F35),
        ("Parameter", "param-reset", "Reset the selected parameter to default", N, K::F35),
        ("Parameter", "param-select", "Select the objects keyed on the parameter", N, K::F35),
        ("Parameter", "param-reflect", "Reflect", N, K::F35),
        ("Parameter", "param-adjust", "Adjust…", N, K::F35),
        ("Parameter", "param-change", "Change…", N, K::F35),
        ("Parameter", "batch-reflect", "Batch Reflect…", N, K::F35),
        ("Parameter", "weight-limits", "Limit Settings for Blend Shape Weights…", N, K::F35),
        ("Parameter", "params-expand", "Expand all", N, K::F35),
        ("Parameter", "params-collapse", "Collapse all", N, K::F35),
        ("Parameter", "delete-empty-params", "Delete empty parameters", N, K::F35),
        ("Parameter", "delete-empty-groups", "Delete empty parameter groups", N, K::F35),
        ("Animation", "workspace-animation", "Animation Workspace", N, K::F35),
        ("Animation", "animation-details", "Edit Animation Details…", N, K::F35),
        ("Animation", "auto-key", "Auto key", N, K::F35),
        ("Animation", "anim-first", "Move to the beginning", N, K::Home),
        ("Animation", "anim-last", "Move to the end", N, K::End),
        ("Animation", "anim-prev-frame", "Previous frame", N, K::PageUp),
        ("Animation", "anim-next-frame", "Next frame", N, K::PageDown),
        ("Animation", "anim-prev-key", "Previous keyframe", N, K::J),
        ("Animation", "anim-next-key", "Next keyframe", N, K::K),
        ("Animation", "anim-play", "Playback", N, K::Enter),
        ("Animation", "pctrl-follow-target", "Follow target (parameter controllers)", N, K::F35),
        ("Animation", "anim-add-key", "Key the selected parameter", N, K::S),
        ("Animation", "anim-select-all", "Select every key", CA, K::A),
        (
            "Animation",
            "anim-nudge-left",
            "Nudge the selected keys a frame back",
            M::ALT,
            K::ArrowLeft,
        ),
        (
            "Animation",
            "anim-nudge-right",
            "Nudge the selected keys a frame on",
            M::ALT,
            K::ArrowRight,
        ),
        (
            "Animation",
            "anim-nudge-left-10",
            "Nudge the selected keys ten frames back",
            AS,
            K::ArrowLeft,
        ),
        (
            "Animation",
            "anim-nudge-right-10",
            "Nudge the selected keys ten frames on",
            AS,
            K::ArrowRight,
        ),
        ("Animation", "anim-work-start", "Work area start at the playhead", M::SHIFT, K::B),
        ("Animation", "anim-work-end", "Work area end at the playhead", M::SHIFT, K::N),
        ("Animation", "anim-layer-start", "Layer start at the playhead", N, K::OpenBracket),
        ("Animation", "anim-layer-end", "Layer end at the playhead", N, K::CloseBracket),
        ("Animation", "anim-layer-dup", "Duplicate the layer", M::SHIFT, K::D),
        ("Animation", "anim-layer-split", "Split the layer at the playhead", CS, K::D),
        ("Window", "timelapse", "Timelapse…", N, K::F35),
        ("Window", "work-time", "Work Time…", N, K::F35),
        ("Window", "workspace-save", "Save as New Workspace…", N, K::F35),
        ("Window", "workspace-manage", "Manage Workspaces…", N, K::F35),
        ("Window", "layout-export", "Export Current Layout…", N, K::F35),
        ("Window", "layout-import", "Import Layout…", N, K::F35),
        ("Window", "layout-reset", "Reset Current Layout", N, K::F35),
        ("Help", "whats-new", "What's New", N, K::F35),
        ("Help", "check-updates", "Check for Updates", N, K::F35),
    ]
};

/// What Settings stores for an action whose default key was removed.
pub(crate) const UNSET_KEY: &str = "none";

/// The actions whose keys still work while a text field is being typed in.
fn shortcut_while_typing(id: &str) -> bool {
    matches!(id, "save" | "save-as")
}

/// The actions a held key fires once, on its first press, not again on
/// every key repeat: each press adds a guide line.
fn fires_once(id: &str) -> bool {
    matches!(id, "guide-h-mouse" | "guide-v-mouse" | "guide-both-mouse")
}

pub(crate) fn format_shortcut(sc: &egui::KeyboardShortcut) -> String {
    // F35 stands for an action with no key yet
    if sc.logical_key == egui::Key::F35 && sc.modifiers.is_none() {
        return String::new();
    }
    let mut out = String::new();
    if sc.modifiers.command || sc.modifiers.ctrl {
        out.push_str("Ctrl+");
    }
    if sc.modifiers.shift {
        out.push_str("Shift+");
    }
    if sc.modifiers.alt {
        out.push_str("Alt+");
    }
    // punctuation as its symbol ("[" rather than "OpenBracket"); letters,
    // digits, arrows and named keys keep their names, which every font has
    let key = sc.logical_key;
    let symbol = key.symbol_or_name();
    let punct = symbol.chars().count() == 1 && symbol.chars().all(|c| c.is_ascii_punctuation());
    out.push_str(if punct { symbol } else { key.name() });
    out
}

/// Ctrl, Shift, Alt and the Windows/Command key on their own: never a
/// shortcut's key, only its modifiers.
fn is_modifier(key: egui::Key) -> bool {
    use egui::Key as K;
    matches!(
        key,
        K::ShiftLeft
            | K::ShiftRight
            | K::ControlLeft
            | K::ControlRight
            | K::AltLeft
            | K::AltRight
            | K::SuperLeft
            | K::SuperRight
    )
}

/// What a key press binds to in Settings > Keyboard, or None while only
/// modifiers are down. With Shift held a digit or punctuation key gives
/// its own key (Ctrl+Shift+1, not Ctrl+Shift+!), as the shortcut is
/// matched on.
pub(crate) fn captured_key(
    key: egui::Key,
    physical: Option<egui::Key>,
    modifiers: egui::Modifiers,
) -> Option<(egui::Key, egui::Modifiers)> {
    if is_modifier(key) {
        return None;
    }
    let symbol = key.symbol_or_name();
    let shifted = modifiers.shift
        && symbol.chars().count() == 1
        && symbol.chars().all(|c| c.is_ascii_punctuation());
    let key = match physical {
        Some(p) if shifted && !is_modifier(p) => p,
        _ => key,
    };
    Some((key, modifiers))
}

fn parse_shortcut(text: &str) -> Option<egui::KeyboardShortcut> {
    // an action the user unassigned: no key, as F35 stands for
    if text == UNSET_KEY {
        return Some(egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::F35));
    }
    let mut mods = egui::Modifiers::NONE;
    let mut key = None;
    for part in text.split('+') {
        match part {
            "Ctrl" | "Cmd" => mods = mods.plus(egui::Modifiers::COMMAND),
            "Shift" => mods = mods.plus(egui::Modifiers::SHIFT),
            "Alt" => mods = mods.plus(egui::Modifiers::ALT),
            // "Ctrl++" splits into an empty last part: the Plus key
            "" => key = Some(egui::Key::Plus),
            name => key = egui::Key::from_name(name),
        }
    }
    // a lone modifier saved by an older version falls back to the default
    key.filter(|k| !is_modifier(*k)).map(|k| egui::KeyboardShortcut::new(mods, k))
}

/// Physics off: the parameters it drives go back to rest, so they sit on
/// their keys for editing.
pub(crate) fn physics_to_rest(s: &mut Session) {
    let outputs: Vec<String> = s
        .puppet
        .model()
        .physics
        .iter()
        .flat_map(|rig| rig.groups.iter())
        .flat_map(|g| g.outputs.iter().map(|o| o.param.clone()))
        .collect();
    let rest: Vec<(usize, f32)> = s
        .puppet
        .model()
        .parameters
        .iter()
        .enumerate()
        .filter(|(_, p)| outputs.contains(&p.id))
        .map(|(i, p)| (i, p.default))
        .collect();
    for (i, v) in &rest {
        s.puppet.set_value(*i, *v);
    }
    s.dirty = true;
    log::debug!("{} physics parameter(s) back to rest", rest.len());
}

/// A fresh pendulum group with the manual's example-ish defaults.
fn default_physics_group(n: usize) -> ayatsuri_format::model::PhysicsGroup {
    ayatsuri_format::model::PhysicsGroup {
        id: format!("PhysicsSetting{n}"),
        name: format!("Group {n}"),
        inputs: Vec::new(),
        outputs: Vec::new(),
        nodes: vec![
            ayatsuri_format::model::PhysicsNode {
                x: 0.0,
                y: 0.0,
                mobility: 1.0,
                delay: 1.0,
                acceleration: 1.0,
                radius: 0.0,
            },
            ayatsuri_format::model::PhysicsNode {
                x: 0.0,
                y: 10.0,
                mobility: 0.95,
                delay: 0.8,
                acceleration: 1.12,
                radius: 10.0,
            },
        ],
        norm_position: ayatsuri_format::model::PhysicsRange { min: -10.0, default: 0.0, max: 10.0 },
        norm_angle: ayatsuri_format::model::PhysicsRange { min: -10.0, default: 0.0, max: 10.0 },
    }
}

/// An art mesh's wire colour: its own when one was picked, else `default`.
fn mesh_wire(s: &Session, mi: usize, default: Color32) -> Color32 {
    s.puppet
        .model()
        .art_meshes
        .get(mi)
        .and_then(|m| s.mesh_colors.get(&m.id))
        .map_or(default, |&[r, g, b]| Color32::from_rgb(r, g, b))
}

/// Whether a running chain's links are as long as `nodes` say.
fn chain_matches(chain: &[(f32, f32)], nodes: &[ayatsuri_format::model::PhysicsNode]) -> bool {
    chain.iter().zip(chain.iter().skip(1)).zip(nodes.iter().skip(1)).all(|((a, b), n)| {
        let have = (b.0 - a.0).hypot(b.1 - a.1);
        let want = n.x.hypot(n.y);
        (have - want).abs() <= want.max(1.0) * 0.01
    })
}

#[cfg(test)]
mod chain_tests {
    use super::chain_matches;
    use ayatsuri_format::model::PhysicsNode;

    #[test]
    fn a_chain_with_the_old_lengths_does_not_match_the_edited_nodes() {
        let node = |y: f32| PhysicsNode {
            x: 0.0,
            y,
            mobility: 1.0,
            delay: 1.0,
            acceleration: 1.0,
            radius: 0.0,
        };
        let nodes = [node(0.0), node(5.0)];
        assert!(chain_matches(&[(0.0, 0.0), (3.0, 4.0)], &nodes));
        assert!(!chain_matches(&[(0.0, 0.0), (0.0, 10.0)], &nodes));
    }
}

/// Cubism's three stock input presets, by their standard parameter ids.
fn input_preset(which: usize) -> Vec<ayatsuri_format::model::PhysicsInput> {
    use ayatsuri_format::model::{PhysicsInput, PhysicsIo};
    let rows: &[(&str, PhysicsIo, f32)] = match which {
        1 => {
            &[("ParamBodyAngleX", PhysicsIo::X, 60.0), ("ParamBodyAngleZ", PhysicsIo::Angle, 60.0)]
        }
        2 => &[
            ("ParamBodyAngleX", PhysicsIo::X, 40.0),
            ("ParamBodyAngleZ", PhysicsIo::Angle, 40.0),
            ("ParamBreath", PhysicsIo::Angle, 20.0),
        ],
        _ => &[
            ("ParamAngleX", PhysicsIo::X, 60.0),
            ("ParamAngleZ", PhysicsIo::Angle, 60.0),
            ("ParamBodyAngleX", PhysicsIo::X, 40.0),
            ("ParamBodyAngleZ", PhysicsIo::Angle, 40.0),
        ],
    };
    rows.iter()
        .map(|&(id, kind, weight)| PhysicsInput { param: id.into(), weight, kind, reflect: false })
        .collect()
}

/// How far the selected group's chain reaches, for a stable preview scale.
fn rig_groups_reach(rig: &ayatsuri_format::model::PhysicsRig, sel: usize) -> f32 {
    rig.groups
        .get(sel)
        .map(|g| {
            g.nodes.iter().skip(1).map(|n| (n.x * n.x + n.y * n.y).sqrt()).sum::<f32>().max(1.0)
                + 10.0
        })
        .unwrap_or(20.0)
}

/// Join two points of a mesh: a face closes when the pair shares a
/// neighbour (by face edges or drawn lines); otherwise the line is kept as
/// drawn until one does. True when anything changed.
fn connect_pair(
    pending: &mut std::collections::HashMap<usize, Vec<(u16, u16)>>,
    s: &mut Session,
    mi: usize,
    a: u16,
    b: u16,
) -> bool {
    let key = (a.min(b), a.max(b));
    if a == b
        || ayatsuri_core::edit::has_edge(s.puppet.model(), mi, a, b)
        || pending.get(&mi).is_some_and(|p| p.contains(&key))
    {
        log::debug!("mesh {mi}: {a} and {b} are already connected");
        return false;
    }
    let lines = pending.get(&mi).cloned().unwrap_or_default();
    let closed = s.edit(|m| ayatsuri_core::edit::add_edge(m, mi, a, b, &lines));
    let list = pending.entry(mi).or_default();
    if closed {
        // lines a face now carries are no longer pending
        list.retain(|&(x, y)| !ayatsuri_core::edit::has_edge(s.puppet.model(), mi, x, y));
        log::debug!("mesh {mi}: connecting {a}-{b} closed a face");
    } else {
        list.push(key);
        log::debug!("mesh {mi}: line {a}-{b} drawn, fills once it closes a triangle");
    }
    true
}

/// Hand egui a mesh only when it has something to draw: egui-wgpu panics
/// slicing an empty index buffer, and it does so while rendering, outside
/// the frame guard. A mesh whose faces were all cut is exactly that case.
fn add_mesh_shape(painter: &egui::Painter, mesh: egui::Mesh) {
    if mesh.indices.is_empty() || mesh.vertices.is_empty() {
        return;
    }
    // indices past the vertex list would be the next panic; drop the mesh
    let n = mesh.vertices.len() as u32;
    if mesh.indices.iter().any(|&i| i >= n) {
        log::warn!("skipped drawing a mesh with out-of-range indices");
        return;
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// One mesh row in the Parts palette: eye, dot, name, live stack position.
#[allow(clippy::too_many_arguments)]
/// Which keyforms an Inspector edit sets, per object: with a parameter
/// selected that the object is keyed on, every keyform at that parameter's
/// current key (a toggle reads the same at every head angle and physics
/// swing); otherwise the one keyform the parameters sit on. None for an
/// object between keys. The flag says whether any edit spreads.
fn keyform_sets(
    s: &Session,
    targets: &[ayatsuri_core::edit::Target],
    across: Option<usize>,
) -> (Vec<Option<Vec<usize>>>, bool) {
    let values: Vec<f32> =
        (0..s.puppet.model().parameters.len()).map(|p| s.puppet.value(p)).collect();
    let mut spread = false;
    let sets = targets
        .iter()
        .map(|&t| {
            let model = s.puppet.model();
            if let Some(p) = across
                && let Some(all) = ayatsuri_core::keyform::keyforms_on_key(model, t, p, &values)
            {
                spread |= all.len() > 1;
                return Some(all);
            }
            ayatsuri_core::keyform::keyform_at(model, t, &values).map(|k| vec![k])
        })
        .collect();
    (sets, spread)
}

/// The Inspector's Draw order field for a mesh or part, keyed like Cubism's:
/// on a key it reads and sets that keyform (every keyform at the selected
/// parameter's key, as `keyform_sets`); between keys it shows the blended
/// order and moves every keyform by the same amount.
struct DrawOrderEdit {
    target: ayatsuri_core::edit::Target,
    keys: Option<Vec<usize>>,
    shown: f32,
}

impl DrawOrderEdit {
    fn read(s: &Session, target: ayatsuri_core::edit::Target, across: Option<usize>) -> Self {
        use ayatsuri_core::edit::Target;
        let keys = keyform_sets(s, &[target], across).0.into_iter().next().flatten();
        let model = s.puppet.model();
        let stored = |k: usize| match target {
            Target::ArtMesh(i) => model.art_meshes.get(i)?.draw_orders.get(k).copied(),
            Target::Part(i) => model.parts.get(i)?.draw_orders.get(k).copied(),
            Target::Deformer(_) => None,
        };
        let live = match target {
            Target::ArtMesh(i) => s.puppet.mesh_draw_order_value(i),
            Target::Part(i) => s.puppet.part_draw_order_value(i),
            Target::Deformer(_) => 500.0,
        };
        // a shape keyform's order is not stored per mesh: show what draws
        let shown = keys.as_ref().and_then(|k| k.first()).and_then(|&k| stored(k)).unwrap_or(live);
        DrawOrderEdit { target, keys, shown }
    }

    /// The field; the new order when it was changed.
    fn row(&self, ui: &mut Ui, hover: &'static str) -> Option<f32> {
        let mut order = self.shown;
        ui.horizontal(|ui| {
            ui.add_sized(
                [74.0, 16.0],
                egui::Label::new(
                    egui::RichText::new(crate::i18n::tr("Draw order"))
                        .color(theme::pal().text_faint)
                        .size(11.0),
                ),
            );
            let r = ui.add(egui::DragValue::new(&mut order).range(0.0..=1000.0).speed(1));
            let tip = if self.keys.is_some() {
                crate::i18n::tr("Draw order at this key; other keys keep theirs")
            } else {
                crate::i18n::tr(
                    "Between keys: shows the blended order, and a change moves every key by the same amount",
                )
            };
            if hover.is_empty() {
                r.on_hover_text(tip);
            } else {
                r.on_hover_text(format!("{}\n\n{tip}", crate::i18n::tr(hover)));
            }
        });
        ((order - self.shown).abs() > 0.5).then_some(order.round())
    }

    fn apply(&self, model: &mut ayatsuri_format::Model, order: f32) -> bool {
        match &self.keys {
            Some(keys) => keys.iter().fold(false, |any, &k| {
                ayatsuri_core::edit::set_draw_order(model, self.target, k, order) | any
            }),
            None => ayatsuri_core::edit::shift_draw_orders(model, self.target, order - self.shown),
        }
    }
}

/// Properties' Multiply and Screen colour for meshes and deformers, on the
/// keyforms an edit sets (see `keyform_sets`), as in Cubism's Inspector.
/// The picker previews live in place; when it closes, the stored colours
/// go back and one edit commits, so undo sees a single change.
fn color_rows(
    ui: &mut Ui,
    s: &mut Session,
    targets: &[ayatsuri_core::edit::Target],
    across: Option<usize>,
    pick: &mut Option<ayatsuri_core::edit::ColorKind>,
    picked: &mut Option<(ayatsuri_core::edit::ColorKind, [u8; 3])>,
) {
    use ayatsuri_core::edit::{ColorKind, Target};
    let (sets, _) = keyform_sets(s, targets, across);
    let pairs: Vec<(Target, usize)> = targets
        .iter()
        .copied()
        .zip(sets.iter())
        .flat_map(|(t, ks)| ks.iter().flatten().map(move |&k| (t, k)))
        .collect();
    let all_on_keys = !targets.is_empty() && sets.iter().all(Option::is_some);
    for (kind, name, hint) in [
        (
            ColorKind::Multiply,
            "Multiply color",
            "Darkens: white leaves the art as it is. Passed down from a deformer to all under it",
        ),
        (
            ColorKind::Screen,
            "Screen color",
            "Lightens: black leaves the art as it is. Passed down from a deformer to all under it",
        ),
    ] {
        ui.horizontal(|ui| {
            ui.add_sized(
                [74.0, 16.0],
                egui::Label::new(
                    egui::RichText::new(crate::i18n::tr(name))
                        .color(theme::pal().text_faint)
                        .size(11.0),
                ),
            )
            .on_hover_text(crate::i18n::tr(hint));
            let Some(&(t0, k0)) = pairs.first().filter(|_| all_on_keys) else {
                ui.add_enabled(false, egui::Button::new("   ")).on_disabled_hover_text(
                    crate::i18n::tr(
                        "Between keys. Move the parameters onto a key to set the color there.",
                    ),
                );
                return;
            };
            let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let now = ayatsuri_core::edit::color_at(s.puppet.model(), t0, k0, kind);
            let mut rgb = now.map(to8);
            let live_id = egui::Id::new(("color-live", kind == ColorKind::Multiply, pairs.clone()));
            let resp = ui.color_edit_button_srgb(&mut rgb);
            let value = rgb.map(|c| c as f32 / 255.0);
            type Saved = Vec<(Target, Vec<f32>)>;
            if resp.changed() {
                if ui.ctx().data(|d| d.get_temp::<Saved>(live_id)).is_none() {
                    let before: Saved = targets
                        .iter()
                        .filter_map(|&t| Some((t, s.puppet.color_pool_mut(t, kind)?.0.clone())))
                        .collect();
                    ui.ctx().data_mut(|d| d.insert_temp(live_id, before));
                }
                // live: neutral pools filled as needed, numbers set in place
                for &(t, k) in &pairs {
                    if let Some((pool, n)) = s.puppet.color_pool_mut(t, kind) {
                        if pool.len() != n * 3 {
                            pool.resize(n * 3, kind.neutral());
                        }
                        for (c, v) in value.iter().enumerate() {
                            if let Some(slot) = pool.get_mut(k * 3 + c) {
                                *slot = *v;
                            }
                        }
                    }
                }
                s.dirty = true;
            }
            // the eyedropper: take the colour from the art on the canvas
            let picking = *pick == Some(kind);
            if ui
                .add(egui::Button::selectable(picking, egui_phosphor::regular::EYEDROPPER))
                .on_hover_text(crate::i18n::tr(
                    "Pick the colour from the art on the canvas (Esc cancels)",
                ))
                .clicked()
            {
                *pick = if picking { None } else { Some(kind) };
            }
            if let Some((k, [r, g, b])) = *picked
                && k == kind
            {
                *picked = None;
                let set = [r, g, b].map(|c| c as f32 / 255.0);
                if s.edit(|m| {
                    let mut any = false;
                    for &(t, k) in &pairs {
                        any |= ayatsuri_core::edit::set_color(m, t, k, kind, set);
                    }
                    any
                }) {
                    log::info!("{name} of {} keyform(s) picked from the art", pairs.len());
                }
            }
            let reset = ui
                .small_button("↺")
                .on_hover_text(crate::i18n::tr("Back to the color that leaves the art as it is"))
                .clicked();
            // the picker closed (or reset): put the numbers back, one edit
            let open = egui::Popup::is_any_open(ui.ctx());
            let saved: Option<Saved> = ui.ctx().data(|d| d.get_temp(live_id));
            if let Some(before) = saved.filter(|_| !open || reset) {
                ui.ctx().data_mut(|d| d.remove::<Saved>(live_id));
                for (t, pool) in before {
                    if let Some((p, _)) = s.puppet.color_pool_mut(t, kind) {
                        *p = pool;
                    }
                }
                let set = if reset { [kind.neutral(); 3] } else { value };
                if s.edit(|m| {
                    let mut any = false;
                    for &(t, k) in &pairs {
                        any |= ayatsuri_core::edit::set_color(m, t, k, kind, set);
                    }
                    any
                }) {
                    log::info!("{name} of {} keyform(s) set", pairs.len());
                }
                s.dirty = true;
            } else if reset
                && s.edit(|m| {
                    let mut any = false;
                    for &(t, k) in &pairs {
                        any |= ayatsuri_core::edit::set_color(m, t, k, kind, [kind.neutral(); 3]);
                    }
                    any
                })
            {
                log::info!("{name} of {} keyform(s) reset", pairs.len());
            }
        });
    }
}

/// Properties' Opacity slider for a mesh or deformer, on the keyform the
/// parameters sit on (as in Cubism: move the parameters onto a key, then
/// set it). Dragging previews live in place; letting go puts the stored
/// number back and commits one edit, so undo sees a single change.
fn opacity_row(
    ui: &mut Ui,
    s: &mut Session,
    targets: &[ayatsuri_core::edit::Target],
    across: Option<usize>,
) {
    let (sets, spread) = keyform_sets(s, targets, across);
    let first = targets
        .first()
        .copied()
        .zip(sets.first().cloned().flatten().and_then(|v| v.first().copied()));
    let stored = first.and_then(|(t, k)| s.puppet.opacity_mut(t, k).map(|o| *o));
    let all_on_keys = !targets.is_empty() && sets.iter().all(Option::is_some);
    ui.horizontal(|ui| {
        let label = if targets.len() > 1 {
            crate::i18n::trf("Opacity ({count})", &[("count", &targets.len())])
        } else {
            crate::i18n::tr("Opacity").into()
        };
        ui.add_sized(
            [74.0, 16.0],
            egui::Label::new(egui::RichText::new(label).color(theme::pal().text_faint).size(11.0)),
        );
        let (true, Some(now)) = (all_on_keys, stored) else {
            ui.add_enabled(false, egui::Slider::new(&mut 100.0f32, 0.0..=100.0).suffix("%"))
                .on_disabled_hover_text(crate::i18n::tr(
                    "Between keys. Move the parameters onto a key to set opacity there \
                     (every selected mesh must be on one).",
                ));
            return;
        };
        let pairs: Vec<(ayatsuri_core::edit::Target, usize)> = targets
            .iter()
            .copied()
            .zip(sets.iter())
            .flat_map(|(t, ks)| ks.iter().flatten().map(move |&k| (t, k)))
            .collect();
        let live_id = egui::Id::new(("opacity-live", pairs.clone()));
        let mut percent = now * 100.0;
        let resp =
            ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).suffix("%").fixed_decimals(0));
        if resp.drag_started() {
            let before: Vec<f32> = pairs
                .iter()
                .map(|&(t, k)| s.puppet.opacity_mut(t, k).map_or(1.0, |o| *o))
                .collect();
            ui.ctx().data_mut(|d| d.insert_temp(live_id, before));
        }
        let original: Option<Vec<f32>> = ui.ctx().data(|d| d.get_temp(live_id));
        let set_all = |m: &mut ayatsuri_format::Model, value: f32| {
            let mut any = false;
            for &(t, k) in &pairs {
                any |= ayatsuri_core::edit::set_opacity(m, t, k, value);
            }
            any
        };
        if resp.changed() {
            let value = (percent / 100.0).clamp(0.0, 1.0);
            if original.is_some() {
                // live: the numbers change in place while dragging
                for &(t, k) in &pairs {
                    if let Some(slot) = s.puppet.opacity_mut(t, k) {
                        *slot = value;
                    }
                }
                s.dirty = true;
            } else if s.edit(|m| set_all(m, value)) {
                log::debug!("opacity of {} object(s) set to {value:.2}", pairs.len());
            }
        }
        if resp.drag_stopped()
            && let Some(before) = original
        {
            ui.ctx().data_mut(|d| d.remove::<Vec<f32>>(live_id));
            let value = (percent / 100.0).clamp(0.0, 1.0);
            // put the stored numbers back, then one real edit
            for (&(t, k), b) in pairs.iter().zip(&before) {
                if let Some(slot) = s.puppet.opacity_mut(t, k) {
                    *slot = *b;
                }
            }
            if s.edit(|m| set_all(m, value)) {
                log::info!("opacity of {} object(s) set to {:.0}%", pairs.len(), value * 100.0);
            }
            s.dirty = true;
        }
    });
    if spread && let Some(p) = across {
        let name = s.param_names.get(p).cloned().unwrap_or_default();
        let at = s.puppet.value(p);
        ui.weak(crate::i18n::trf(
            "Sets {name} = {value} at every other key (head angles, physics…)",
            &[("name", &name), ("value", &format!("{at:.2}"))],
        ));
    }
}

/// A palette search box, with a clear button once something is typed.
/// A row of the Deformer palette's tree.
enum TreeRow {
    /// Deformer, depth, a warp, rows under it.
    Def(usize, usize, bool, bool),
    /// Bone folder, depth, open, and the root bones it holds here.
    Armature(usize, usize, bool, Vec<usize>),
}

/// A node of that tree: a deformer, or a bone folder under a parent.
#[derive(Clone, Copy)]
enum TreeNode {
    Def(usize),
    Armature(usize, Option<usize>),
}

/// The Deformer palette's tree, top to bottom: deformers under their
/// parents, and each root bone in `filed` under an armature row for its
/// folder. A folder whose chains hang from different deformers shows once
/// under each of them, so every bone stays under its real parent; the row
/// sits where its first chain would. `hidden` leaves deformers out, `shown`
/// is what a search keeps (a search opens everything), `open` each
/// folder's open state and `collapsed` the folded deformers.
fn deformer_tree(
    model: &Model,
    filed: &std::collections::HashMap<usize, usize>,
    open: &[bool],
    hidden: &dyn Fn(usize) -> bool,
    shown: &[bool],
    collapsed: &std::collections::HashSet<usize>,
    searching: bool,
) -> Vec<TreeRow> {
    let nd = model.deformers.len();
    let mut children: Vec<Vec<TreeNode>> = vec![Vec::new(); nd];
    let mut roots: Vec<TreeNode> = Vec::new();
    let mut held: std::collections::HashMap<(usize, Option<usize>), Vec<usize>> =
        std::collections::HashMap::new();
    for (i, d) in model.deformers.iter().enumerate() {
        if hidden(i) {
            continue;
        }
        let parent = d.parent_deformer.map(|p| p as usize).filter(|&p| p < nd);
        let node = match filed.get(&i) {
            Some(&fi) => {
                let bones = held.entry((fi, parent)).or_default();
                bones.push(i);
                if bones.len() > 1 {
                    continue;
                }
                TreeNode::Armature(fi, parent)
            }
            None => TreeNode::Def(i),
        };
        match parent.and_then(|p| children.get_mut(p)) {
            Some(c) => c.push(node),
            None => roots.push(node),
        }
    }
    let is_shown = |i: usize| shown.get(i).copied().unwrap_or(true);
    let mut out = Vec::new();
    let mut stack: Vec<(TreeNode, usize)> = roots.into_iter().rev().map(|n| (n, 0)).collect();
    let mut guard = 0;
    while let Some((node, depth)) = stack.pop() {
        guard += 1;
        if guard > nd * 2 + 16 {
            break;
        }
        match node {
            TreeNode::Def(i) => {
                if !is_shown(i) {
                    continue;
                }
                let kids = children.get(i).map(Vec::as_slice).unwrap_or_default();
                let warp =
                    model.deformers.get(i).is_some_and(|d| matches!(d.kind, DeformerKind::Warp(_)));
                let meshes = model.art_meshes.iter().any(|m| m.parent_deformer == Some(i as u32));
                out.push(TreeRow::Def(i, depth, warp, !kids.is_empty() || meshes));
                // a search opens every folded row so its matches show
                if searching || !collapsed.contains(&i) {
                    stack.extend(kids.iter().rev().map(|&k| (k, depth + 1)));
                }
            }
            TreeNode::Armature(fi, parent) => {
                let bones = held.get(&(fi, parent)).cloned().unwrap_or_default();
                if !bones.iter().any(|&b| is_shown(b)) {
                    continue;
                }
                let now_open = searching || open.get(fi).copied().unwrap_or(true);
                if now_open {
                    stack.extend(bones.iter().rev().map(|&b| (TreeNode::Def(b), depth + 1)));
                }
                out.push(TreeRow::Armature(fi, depth, now_open, bones));
            }
        }
    }
    out
}

fn search_box(ui: &mut Ui, text: &mut String, hint: &str) -> Option<egui::Response> {
    let mut field = None;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(egui_phosphor::regular::MAGNIFYING_GLASS)
                .color(theme::pal().text_faint),
        );
        let w = (ui.available_width() - 24.0).max(40.0);
        field = Some(ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(w)));
        if !text.is_empty()
            && ui
                .small_button(egui_phosphor::regular::X)
                .on_hover_text(crate::i18n::tr("Clear the search"))
                .clicked()
        {
            text.clear();
        }
    });
    field
}

/// What a palette search keeps: the rows that match, everything above them
/// (so they show in place), and everything inside a row that matches.
/// `parent[i]` is each node's parent node; `hits[i]` whether node i matches;
/// `leaf_parent[m]` and `leaf_hit[m]` the same for the meshes hanging off
/// the nodes. Returns (node shown, mesh shown).
fn search_keep(
    parent: &[Option<u32>],
    hits: &[bool],
    leaf_parent: &[Option<u32>],
    leaf_hit: &[bool],
) -> (Vec<bool>, Vec<bool>) {
    let n = parent.len();
    let up = |start: Option<u32>, keep: &mut Vec<bool>| {
        let mut at = start;
        let mut hops = 0;
        while let Some(p) = at {
            let Some(k) = keep.get_mut(p as usize) else { break };
            *k = true;
            at = parent.get(p as usize).copied().flatten();
            hops += 1;
            if hops > n {
                break;
            }
        }
    };
    // a match keeps itself and its ancestors
    let mut keep = vec![false; n];
    for i in 0..n {
        if hits.get(i).copied().unwrap_or(false) {
            up(Some(i as u32), &mut keep);
        }
    }
    for (m, hit) in leaf_hit.iter().enumerate() {
        if *hit {
            up(leaf_parent.get(m).copied().flatten(), &mut keep);
        }
    }
    // a match also shows everything inside it
    let inside = |i: usize| {
        let mut at = Some(i as u32);
        let mut hops = 0;
        while let Some(p) = at {
            if hits.get(p as usize).copied().unwrap_or(false) {
                return true;
            }
            at = parent.get(p as usize).copied().flatten();
            hops += 1;
            if hops > n {
                break;
            }
        }
        false
    };
    let nodes: Vec<bool> =
        (0..n).map(|i| keep.get(i).copied().unwrap_or(false) || inside(i)).collect();
    let leaves: Vec<bool> = leaf_hit
        .iter()
        .enumerate()
        .map(|(m, hit)| {
            *hit || leaf_parent.get(m).copied().flatten().is_some_and(|p| inside(p as usize))
        })
        .collect();
    (nodes, leaves)
}

fn matches_search(query: &str, names: &[&str]) -> bool {
    names.iter().any(|n| n.to_lowercase().contains(query))
}

/// A mesh's own art, cropped to it: rendered on first use and kept until
/// the model changes. Parts palette rows and the canvas's mesh lists show it.
fn mesh_preview(ctx: &egui::Context, s: &mut Session, mi: usize) -> Option<egui::TextureHandle> {
    if !s.mesh_previews.contains_key(&mi) {
        let handle = crate::thumb::render_filtered(&s.puppet, &s.preview_tex, &|m| m == mi, 96)
            .map(|(w, h, px)| {
                let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
                ctx.load_texture(format!("mesh-prev-{mi}"), img, egui::TextureOptions::LINEAR)
            });
        s.mesh_previews.insert(mi, handle);
    }
    s.mesh_previews.get(&mi).cloned().flatten()
}

/// The hover preview: the art at up to 160 by 200 points.
fn big_preview(ui: &mut Ui, h: &egui::TextureHandle) {
    let sz = h.size_vec2();
    let k = (160.0 / sz.x).min(200.0 / sz.y);
    ui.image((h.id(), sz * k));
}

/// One mesh in a canvas pick list: a small picture of its art beside its
/// name, the art big on hover. Returns the row's response.
fn layer_row(ui: &mut Ui, s: &mut Session, mi: usize, name: &str, on: bool) -> egui::Response {
    match mesh_preview(ui.ctx(), s, mi) {
        Some(h) => {
            let sz = h.size_vec2();
            let k = (24.0 / sz.x).min(24.0 / sz.y);
            let resp = ui.add(
                egui::Button::image_and_text((h.id(), sz * k), name).selected(on).frame(false),
            );
            resp.on_hover_ui(|ui| big_preview(ui, &h))
        }
        None => ui.add(egui::Button::new(name).selected(on).frame(false)),
    }
}

fn parts_mesh_row(
    ui: &mut Ui,
    s: &mut Session,
    selected: &mut Option<Sel>,
    mi: usize,
    mid: &str,
    x_off: f32,
    parent_effective: bool,
    stack: &std::collections::HashMap<usize, usize>,
    cmd: &mut Option<MeshRowCmd>,
    picked: &[usize],
    hover: &mut Option<Sel>,
    drag_ok: bool,
    rename_sc: &str,
    eyes: &mut eye_paint::EyePaint,
    ptr: eye_paint::EyePointer,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::click_and_drag());
    // drag a mesh (or the picked meshes it is one of) onto a row of the
    // Deformer palette to put it under that deformer, or along the Parts
    // palette to move it
    if drag_ok && resp.drag_started() {
        resp.dnd_set_drag_payload(Child::Mesh(mi));
    }
    if resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if *selected == Some(Sel::Mesh(mi)) || picked.contains(&mi) {
        paint_picked_row(ui, rect);
    }
    let mesh_on = s.mesh_shown.get(mi).copied().unwrap_or(true);
    let eye = Rect::from_min_size(rect.min, vec2(18.0, 16.0));
    let key = eye_paint::EyeKey::Mesh(mi);
    if let Some(on) = eyes.eye(ui, eye, key, mesh_on, mesh_on && parent_effective, ptr) {
        eye_paint::set_eye(s, key, on);
    }
    let x = rect.min.x + x_off;
    ui.painter().circle_filled(pos2(x, rect.center().y), 2.0, theme::pal().text_faint);
    // names come first: the stack column only shows once a name has room
    // for a dozen glyphs beside it (about 6px a glyph)
    let glyph = 6.2;
    let with_stack = (rect.max.x - 44.0 - (x + 8.0)).max(0.0);
    let show_stack = with_stack / glyph >= 12.0;
    let room = if show_stack { with_stack } else { (rect.max.x - 6.0 - (x + 8.0)).max(0.0) };
    ui.painter().text(
        pos2(x + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        truncate(mid, ((room / glyph) as usize).max(3)),
        FontId::proportional(10.5),
        theme::pal().text,
    );
    if show_stack {
        // the live stack position, what actually decides overlap
        let pos_label = stack.get(&mi).map(|p| format!("#{p}")).unwrap_or_else(|| "–".into());
        ui.painter().text(
            rect.right_center() - vec2(6.0, 0.0),
            Align2::RIGHT_CENTER,
            pos_label,
            FontId::proportional(10.0),
            theme::pal().text_faint,
        );
    }
    if resp.clicked() {
        *cmd = Some(MeshRowCmd::Click(mi));
    }
    // hovering shows the mesh's own art big, as part rows do; rendered on
    // first hover and kept until the model changes
    if resp.hovered() {
        *hover = Some(Sel::Mesh(mi));
        if let Some(h) = mesh_preview(ui.ctx(), s, mi) {
            resp.clone().on_hover_ui(|ui| big_preview(ui, &h));
        }
    }
    resp.context_menu(|ui| {
        if ui
            .button(if mesh_on { crate::i18n::tr("Hide") } else { crate::i18n::tr("Show") })
            .clicked()
        {
            if let Some(f) = s.mesh_shown.get_mut(mi) {
                *f = !mesh_on;
            }
            s.puppet.set_mesh_visible(mi, !mesh_on);
            s.dirty = true;
            ui.close();
        }
        if ui.button(crate::i18n::tr("Select")).clicked() {
            *selected = Some(Sel::Mesh(mi));
            ui.close();
        }
        let n = if picked.contains(&mi) { picked.len().max(1) } else { 1 };
        let label = if n > 1 {
            crate::i18n::trf("Group {count} Objects into New Part…", &[("count", &n)])
        } else {
            crate::i18n::tr("Group into New Part…").to_string()
        };
        if ui.button(label).clicked() {
            *cmd = Some(MeshRowCmd::Group(mi));
            ui.close();
        }
        if ui.add(egui::Button::new(crate::i18n::tr("Rename…")).shortcut_text(rename_sc)).clicked()
        {
            *cmd = Some(MeshRowCmd::Rename(mi));
            ui.close();
        }
        ui.menu_button(crate::i18n::tr("Flip"), |ui| {
            for (label, h) in [("Flip Horizontally", true), ("Flip Vertically", false)] {
                if ui.button(crate::i18n::tr(label)).clicked() {
                    *cmd = Some(MeshRowCmd::Flip(mi, h));
                    ui.close();
                }
            }
        });
        let model = s.puppet.model();
        let copy_of: Vec<usize> = if picked.contains(&mi) { picked.to_vec() } else { vec![mi] };
        let ids: Vec<&str> = copy_of
            .iter()
            .filter_map(|&m| model.art_meshes.get(m))
            .map(|m| m.id.as_str())
            .collect();
        let label = if ids.len() > 1 {
            crate::i18n::trf("Copy {count} IDs", &[("count", &ids.len())])
        } else {
            crate::i18n::tr("Copy ID").to_string()
        };
        if ui
            .button(label)
            .on_hover_text(crate::i18n::tr("Paste into another mesh's Clip by to clip by it"))
            .clicked()
        {
            ui.ctx().copy_text(ids.join(", "));
            ui.close();
        }
        if ui
            .button(crate::i18n::tr("Clip by…"))
            .on_hover_text(crate::i18n::tr("Pick this mesh's clipping masks on the canvas"))
            .clicked()
        {
            *cmd = Some(MeshRowCmd::ClipBy(mi));
            ui.close();
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Delete Art Mesh")).clicked() {
            *cmd = Some(MeshRowCmd::Delete(mi));
            ui.close();
        }
    });
    resp
}

/// What a Parts palette drag carries: parts, or (from a mesh row, whose
/// payload is the `Child::Mesh` the Deformer palette also takes) a mesh
/// and the pick it belongs to.
#[derive(Clone, Debug)]
enum Dragged {
    Parts(Vec<usize>),
    Mesh(usize),
}

/// A Deformer palette row as a drop place, the way the Parts palette's
/// are: the top or bottom edge of a row drops beside it, under the row's
/// own parent (deformers have no order among siblings, so above and below
/// are the same), marked with a line; the middle of a deformer row drops
/// into it, marked with a box, and so does the lower half of an open one,
/// whose first child shows just under it. `into` is the row's deformer
/// (None for a mesh row), `parent` the deformer its row sits under.
fn def_drop_target(
    ui: &Ui,
    resp: &egui::Response,
    into: Option<usize>,
    parent: Option<u32>,
    open: bool,
    out: &mut Option<DefCmd>,
) {
    let Some(dragged) = egui::DragAndDrop::payload::<Child>(ui.ctx()).map(|d| *d) else {
        return;
    };
    let rect = resp.rect;
    // the pointer must be on the row as shown: a row scrolled out of its
    // palette keeps a rectangle under whatever panel sits there, and a drop
    // in that panel must not land on it too
    let visible = ui.clip_rect().intersect(rect);
    let Some(ptr) = ui.input(|i| i.pointer.latest_pos()).filter(|p| visible.contains(*p)) else {
        return;
    };
    let f = (ptr.y - rect.min.y) / rect.height().max(1.0);
    let target = match into {
        Some(d) if f >= 0.3 && (open || f <= 0.7) => Some(d),
        _ => None,
    };
    // a deformer dropped on itself goes nowhere
    if target.is_some() && target.map(Child::Deformer) == Some(dragged) {
        return;
    }
    let stroke = Stroke::new(2.0, theme::pal().accent);
    match target {
        Some(_) => {
            ui.painter().rect_stroke(rect.shrink(1.0), 2.0, stroke, StrokeKind::Inside);
        }
        None if f < 0.5 => {
            ui.painter().hline(rect.x_range(), rect.min.y, stroke);
        }
        None => {
            ui.painter().hline(rect.x_range(), rect.max.y, stroke);
        }
    }
    if ui.input(|i| i.pointer.any_released()) {
        let to = target.or(parent.map(|p| p as usize));
        *out = Some(DefCmd::Reparent(dragged, to));
    }
}

/// A Parts palette row as a drop place, as in Cubism: the top of a row
/// drops above it and the bottom below it; the middle of a part row drops
/// into the part, at the bottom of its list, and so does the lower half of
/// an open part, whose first child shows just under it. Marks the place
/// while a drag hovers and reports it on release.
fn palette_drop_target(
    ui: &Ui,
    resp: &egui::Response,
    row: PRow,
    open: bool,
    out: &mut Option<(Dragged, PDrop)>,
) {
    let dragged = match egui::DragAndDrop::payload::<Dragged>(ui.ctx()) {
        Some(d) => (*d).clone(),
        None => match egui::DragAndDrop::payload::<Child>(ui.ctx()).as_deref() {
            Some(Child::Mesh(m)) => Dragged::Mesh(*m),
            _ => return,
        },
    };
    let rect = resp.rect;
    // the pointer must be on the row as shown: a row scrolled out of its
    // palette keeps a rectangle under whatever panel sits there, and a drop
    // in that panel must not land on it too
    let visible = ui.clip_rect().intersect(rect);
    let Some(ptr) = ui.input(|i| i.pointer.latest_pos()).filter(|p| visible.contains(*p)) else {
        return;
    };
    let f = (ptr.y - rect.min.y) / rect.height().max(1.0);
    let to = match row {
        PRow::Mesh(_) if f < 0.5 => PDrop::Above(row),
        PRow::Mesh(_) => PDrop::Below(row),
        PRow::Part(_) if f < 0.3 => PDrop::Above(row),
        PRow::Part(_) if f > 0.7 && !open => PDrop::Below(row),
        PRow::Part(p) => PDrop::Into(p),
    };
    let stroke = Stroke::new(2.0, theme::pal().accent);
    match to {
        PDrop::Above(_) => {
            ui.painter().hline(rect.x_range(), rect.min.y, stroke);
        }
        PDrop::Below(_) => {
            ui.painter().hline(rect.x_range(), rect.max.y, stroke);
        }
        PDrop::Into(_) => {
            ui.painter().rect_stroke(rect.shrink(1.0), 2.0, stroke, StrokeKind::Inside);
        }
    }
    if ui.input(|i| i.pointer.any_released()) {
        *out = Some((dragged, to));
    }
}

/// The keys to add, sorted, each once: `add_keys` would skip the repeats
/// anyway, but the log and the count should name what is really added.
fn distinct_keys(values: &[f32]) -> Vec<f32> {
    let mut k = values.to_vec();
    k.sort_by(f32::total_cmp);
    k.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
    k
}

/// Which end of the range the default sits on, if either, for the log.
fn default_on_end(min: f32, default: f32, max: f32) -> Option<&'static str> {
    if (default - min).abs() < 1e-5 {
        Some("minimum")
    } else if (default - max).abs() < 1e-5 {
        Some("maximum")
    } else {
        None
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars.saturating_sub(1)).chain(['…']).collect()
    }
}

/// How the sliders show their keys this frame, the way Cubism does: keys
/// every selected object has are green, yellow when only some of them have
/// one, and the key Motion Mirroring last wrote to carries a red glow.
#[derive(Default)]
struct KeyMarks {
    /// How many objects are selected.
    picked: usize,
    /// Per parameter: the selected objects' keys and how many have each.
    keys: Vec<Vec<(f32, usize)>>,
    mirrored: Option<(usize, f32)>,
    /// Colours picked for single keys.
    colors: Vec<(usize, f32, [u8; 3])>,
    /// Per parameter: drives blend shapes (its base key is drawn square).
    blend: Vec<bool>,
}

/// One slider's share of [`KeyMarks`].
#[derive(Default)]
struct KeyLook {
    picked: usize,
    keys: Vec<(f32, usize)>,
    mirrored: Option<f32>,
    colors: Vec<(f32, [u8; 3])>,
    blend: bool,
}

impl KeyMarks {
    fn look(&self, pi: usize) -> KeyLook {
        KeyLook {
            picked: self.picked,
            keys: self.keys.get(pi).cloned().unwrap_or_default(),
            mirrored: self.mirrored.filter(|m| m.0 == pi).map(|m| m.1),
            colors: self.colors.iter().filter(|c| c.0 == pi).map(|c| (c.1, c.2)).collect(),
            blend: self.blend.get(pi).copied().unwrap_or(false),
        }
    }
}

impl EditorUi {
    fn key_marks(&mut self) -> KeyMarks {
        use ayatsuri_core::edit::Target;
        let targets = self.param_targets();
        if self.mirror_mark.as_ref().is_some_and(|m| m.2 != targets) {
            self.mirror_mark = None;
        }
        let Some(s) = &self.session else { return KeyMarks::default() };
        let model = s.puppet.model();
        let mut keys: Vec<Vec<(f32, usize)>> = vec![Vec::new(); model.parameters.len()];
        for t in &targets {
            let binding = match *t {
                Target::ArtMesh(i) => model.art_meshes.get(i).map(|m| &m.binding),
                Target::Deformer(i) => model.deformers.get(i).map(|d| &d.binding),
                Target::Part(i) => model.parts.get(i).map(|p| &p.binding),
            };
            let axes = binding.map(|b| b.axes.as_slice()).unwrap_or_default();
            let shapes = match *t {
                Target::ArtMesh(i) => model.art_meshes.get(i).map(|m| m.blend_shapes.as_slice()),
                Target::Deformer(i) => model.deformers.get(i).map(|d| d.blend_shapes.as_slice()),
                Target::Part(i) => model.parts.get(i).map(|p| p.blend_shapes.as_slice()),
            };
            let held = axes.iter().map(|a| (a.parameter, a.keys.clone())).chain(
                shapes.unwrap_or_default().iter().map(|b| {
                    // a blend shape holds its base key too
                    let mut k = b.keys.clone();
                    k.push(0.0);
                    (b.parameter, k)
                }),
            );
            for (param, axis_keys) in held {
                let Some(list) = keys.get_mut(param as usize) else { continue };
                for k in axis_keys {
                    match list.iter_mut().find(|(e, _)| (*e - k).abs() < 1e-5) {
                        Some((_, n)) => *n += 1,
                        None => list.push((k, 1)),
                    }
                }
            }
        }
        KeyMarks {
            picked: targets.len(),
            keys,
            mirrored: self.mirror_mark.as_ref().map(|m| (m.0, m.1)),
            colors: s.key_colors.clone(),
            blend: model.parameters.iter().map(|p| p.blend_shape).collect(),
        }
    }
}

/// Pair colours for key dots: keys the same distance either side of the
/// default share one, so the pairs Motion Mirroring works on match up.
const PAIR_COLORS: [Color32; 6] = [
    Color32::from_rgb(0x4F, 0xC3, 0xF7),
    Color32::from_rgb(0xBA, 0x68, 0xC8),
    Color32::from_rgb(0xF0, 0x62, 0x92),
    Color32::from_rgb(0x4D, 0xB6, 0xAC),
    Color32::from_rgb(0xFF, 0xB7, 0x4D),
    Color32::from_rgb(0x90, 0xA4, 0xAE),
];

/// Key `k`'s pair colour: white at the default, else by how far from it,
/// nearest first.
fn pair_color(keys: &[f32], default: f32, span: f32, k: f32) -> Color32 {
    let tol = span * 1e-3;
    let d = (k - default).abs();
    if d <= tol {
        return Color32::WHITE;
    }
    let mut dists: Vec<f32> = Vec::new();
    for &e in keys {
        let de = (e - default).abs();
        if de > tol && !dists.iter().any(|&x| (x - de).abs() <= tol) {
            dists.push(de);
        }
    }
    dists.sort_by(f32::total_cmp);
    let i = dists.iter().position(|&x| (x - d).abs() <= tol).unwrap_or(0);
    PAIR_COLORS.get(i % PAIR_COLORS.len()).copied().unwrap_or(Color32::WHITE)
}

/// The Parameter palette's name column: its default width in points and
/// the range a drag on the boundary can take it to.
const NAME_W_DEFAULT: f32 = 92.0;
const NAME_W_RANGE: std::ops::RangeInclusive<f32> = 60.0..=400.0;

/// The name column width in effect for a saved preference.
fn name_col_w(saved: Option<f32>) -> f32 {
    saved.unwrap_or(NAME_W_DEFAULT).clamp(*NAME_W_RANGE.start(), *NAME_W_RANGE.end())
}

/// How many characters of a name fit the column at this width, at the
/// palette's 11.5 pt font (about 7 points a character).
fn name_chars(name_w: f32) -> usize {
    (name_w / 7.0).floor().max(4.0) as usize
}

/// The key a parameter's value sits on, if any: within a ten-thousandth
/// of the range, as the sliders judge it.
fn key_at(keys: &[f32], value: f32, span: f32) -> Option<f32> {
    let tol = span.max(1e-6) * 1e-4;
    keys.iter().copied().find(|k| (value - k).abs() <= tol)
}

/// How far from a key dot's centre, in points, a pointer still counts as
/// on it: the dot plus its hover ring.
const KEY_DOT_HIT: f32 = 7.0;

/// The key nearest `at` along one axis, within [`KEY_DOT_HIT`].
fn key_dot_near(keys: &[f32], at: f32, of: &dyn Fn(f32) -> f32) -> Option<f32> {
    keys.iter()
        .copied()
        .map(|k| (k, (of(k) - at).abs()))
        .filter(|&(_, d)| d <= KEY_DOT_HIT)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

/// The Cubism parameter slider: a track, a dot on every key, and the
/// filled handle at the current value. Returns whether the value moved
/// and the response. A right-click on a key dot sticks the slider onto
/// that key first (Cubism's key adhesion), so the menu that opens acts
/// on it.
fn param_slider(
    ui: &mut Ui,
    width: f32,
    value: &mut f32,
    (min, max, default): (f32, f32, f32),
    (keys, between): (&[f32], &[f32]),
    look: &KeyLook,
) -> (bool, egui::Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 16.0), Sense::click_and_drag());
    let painter = ui.painter();
    let pad = 6.0;
    let span = (max - min).max(1e-6);
    let x_of =
        |v: f32| rect.min.x + pad + ((v - min) / span).clamp(0.0, 1.0) * (rect.width() - pad * 2.0);
    let cy = rect.center().y;
    // the key dot under the pointer reads as clickable: a lighter ring
    // and the hand cursor
    let hover_key = resp.hover_pos().and_then(|p| key_dot_near(keys, p.x, &x_of));
    if hover_key.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    painter.line_segment(
        [pos2(x_of(min), cy), pos2(x_of(max), cy)],
        Stroke::new(1.0, theme::pal().track),
    );
    // the keyframes extended interpolation adds between keys: small hollow
    // marks, under the keys, as they are not keys you edit
    for &k in between {
        painter.circle_stroke(pos2(x_of(k), cy), 1.8, Stroke::new(1.0, theme::pal().text_faint));
    }
    for &k in keys {
        let at = pos2(x_of(k), cy);
        if look.mirrored.is_some_and(|m| (m - k).abs() < 1e-5) {
            // where the mirror wrote: a red glow under the dot
            for (r, a) in [(9.0, 40u8), (7.0, 70), (5.0, 110)] {
                painter.circle_filled(at, r, Color32::from_rgba_unmultiplied(0xE5, 0x39, 0x35, a));
            }
        }
        let held = look.keys.iter().find(|(e, _)| (*e - k).abs() < 1e-5).map_or(0, |e| e.1);
        // the fill tells keys apart: a picked colour, else the key's pair
        // colour (keys mirrored across the default share one)
        let fill = match look.colors.iter().find(|c| (c.0 - k).abs() < 1e-5) {
            Some(&(_, [r, g, b])) => Color32::from_rgb(r, g, b),
            None => pair_color(keys, default, span, k),
        };
        // the outline is Cubism's: green when every selected object has the
        // key, yellow when only some do
        let ring = if held == 0 {
            Stroke::new(1.0, theme::pal().key_ring)
        } else if held < look.picked {
            Stroke::new(1.6, Color32::from_rgb(0xF4, 0xD0, 0x3F))
        } else {
            Stroke::new(1.6, Color32::from_rgb(0x4C, 0xC0, 0x6A))
        };
        let selected = held > 0 && (*value - k).abs() <= span * 1e-4;
        let red = Stroke::new(1.4, Color32::from_rgb(0xE5, 0x39, 0x35));
        if hover_key.is_some_and(|h| (h - k).abs() < 1e-5) {
            let lighter = Stroke::new(1.2, ring.color.gamma_multiply(0.55));
            if look.blend {
                painter.rect_stroke(
                    Rect::from_center_size(at, vec2(12.0, 12.0)),
                    0.0,
                    lighter,
                    egui::StrokeKind::Middle,
                );
            } else {
                painter.circle_stroke(at, 6.0, lighter);
            }
        }
        if look.blend {
            // a blend shape parameter's keys are squares, as in Cubism, in the
            // key's colour like any other key
            painter.rect(
                Rect::from_center_size(at, vec2(7.2, 7.2)),
                0.0,
                fill,
                ring,
                egui::StrokeKind::Inside,
            );
            // the selected key: the slider sits on it
            if selected {
                painter.rect_stroke(
                    Rect::from_center_size(at, vec2(10.0, 12.0)),
                    0.0,
                    red,
                    egui::StrokeKind::Middle,
                );
            }
        } else {
            painter.circle(at, if held > 0 { 3.3 } else { 3.0 }, fill, ring);
            // the selected key: the slider sits on it
            if selected {
                painter.circle_stroke(at, 4.6, red);
            }
        }
    }
    // a faint tick at the default, the way Cubism hints the rest value
    let dx = x_of(default);
    painter.line_segment(
        [pos2(dx, cy - 4.0), pos2(dx, cy + 4.0)],
        Stroke::new(1.0, theme::pal().track),
    );
    // the handle: a square on a blend shape parameter, as its keys are
    let handle = pos2(x_of(*value), cy);
    if look.blend {
        painter.rect_filled(
            Rect::from_center_size(handle, vec2(7.2, 9.0)),
            0.0,
            theme::pal().accent,
        );
    } else {
        painter.circle_filled(handle, 4.5, theme::pal().accent);
    }

    let mut changed = false;
    // the left button only: a right-click opens the menu and must leave the
    // value where it is (bar the snap onto a key, below)
    if (resp.dragged_by(egui::PointerButton::Primary) || resp.clicked())
        && let Some(p) = resp.interact_pointer_pos()
    {
        let f = ((p.x - rect.min.x - pad) / (rect.width() - pad * 2.0)).clamp(0.0, 1.0);
        *value = min + f * span;
        changed = true;
    }
    // right-click on a key dot: the slider sticks to it, exactly, before
    // the menu opens, so the menu acts on that key
    if resp.secondary_clicked()
        && let Some(p) = resp.interact_pointer_pos()
        && let Some(k) = key_dot_near(keys, p.x, &x_of)
        && (*value - k).abs() > span * 1e-4
    {
        *value = k;
        changed = true;
    }
    (changed, resp)
}

fn paint_eye(ui: &Ui, rect: Rect, own: bool, effective: bool) {
    let icon = if own { egui_phosphor::regular::EYE } else { egui_phosphor::regular::EYE_CLOSED };
    let color = if effective { theme::pal().text } else { theme::pal().text_faint };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(12.0),
        color,
    );
}

fn paint_folder(ui: &Ui, at: Pos2) {
    let p = ui.painter();
    let r = Rect::from_min_size(at - vec2(0.0, 4.0), vec2(11.0, 8.0));
    p.rect_filled(r, 1.0, Color32::from_rgb(0xC9, 0xB4, 0x8A));
    p.rect_filled(
        Rect::from_min_size(r.min - vec2(0.0, 2.0), vec2(5.0, 3.0)),
        1.0,
        Color32::from_rgb(0xC9, 0xB4, 0x8A),
    );
}

/// The little green lattice Cubism marks warp deformers with.
fn paint_warp_glyph(ui: &Ui, at: Pos2) {
    let p = ui.painter();
    let r = Rect::from_center_size(at + vec2(5.0, 0.0), vec2(10.0, 10.0));
    let s = Stroke::new(1.0, theme::pal().warp_green);
    p.rect_stroke(r, 0.0, s, StrokeKind::Inside);
    p.line_segment([pos2(r.center().x, r.min.y), pos2(r.center().x, r.max.y)], s);
    p.line_segment([pos2(r.min.x, r.center().y), pos2(r.max.x, r.center().y)], s);
}

/// A bone: a small tapered shape, joint at the bottom.
fn paint_bone_glyph(ui: &Ui, at: Pos2) {
    let p = ui.painter();
    let c = at + vec2(5.0, 0.0);
    let s = Stroke::new(1.2, theme::pal().rotation_red);
    let pts =
        vec![c + vec2(0.0, 5.0), c + vec2(2.5, 2.0), c + vec2(0.0, -5.0), c + vec2(-2.5, 2.0)];
    p.add(egui::Shape::convex_polygon(pts, theme::pal().rotation_red.gamma_multiply(0.3), s));
}

/// The red fan Cubism marks rotation deformers with.
fn paint_rotation_glyph(ui: &Ui, at: Pos2) {
    let p = ui.painter();
    let c = at + vec2(5.0, 0.0);
    p.circle_stroke(c, 4.5, Stroke::new(1.3, theme::pal().rotation_red));
    p.line_segment([c, c + vec2(0.0, -4.5)], Stroke::new(1.3, theme::pal().rotation_red));
}

fn point_in_triangle(x: f32, y: f32, a: &[f32; 2], b: &[f32; 2], c: &[f32; 2]) -> bool {
    let sign = |p: &[f32; 2], q: &[f32; 2]| (x - q[0]) * (p[1] - q[1]) - (p[0] - q[0]) * (y - q[1]);
    let d1 = sign(a, b);
    let d2 = sign(b, c);
    let d3 = sign(c, a);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

// a tilted glue bottle with a falling drop, like the classic icon
fn paint_glue_bottle(ui: &Ui, rect: Rect, color: Color32) {
    let p = ui.painter();
    let c = rect.center() + vec2(1.0, -1.0);
    let rot = |v: Vec2| {
        let a = -0.785_f32;
        let (s, co) = a.sin_cos();
        c + vec2(v.x * co - v.y * s, v.x * s + v.y * co)
    };
    // body: a square outline standing on its corner
    let body: Vec<Pos2> = [vec2(-3.2, -7.8), vec2(3.2, -7.8), vec2(3.2, -1.8), vec2(-3.2, -1.8)]
        .into_iter()
        .map(rot)
        .collect();
    p.add(egui::Shape::convex_polygon(body, Color32::TRANSPARENT, Stroke::new(1.4, color)));
    // nozzle
    let nozzle: Vec<Pos2> = [vec2(-2.3, -1.0), vec2(2.3, -1.0), vec2(1.0, 4.2), vec2(-1.0, 4.2)]
        .into_iter()
        .map(rot)
        .collect();
    p.add(egui::Shape::convex_polygon(nozzle, color, Stroke::NONE));
    // the drop
    p.circle_filled(rot(vec2(0.0, 7.2)), 1.5, color);
}

/// The front-most mesh under a model-space point. Locked meshes, hidden
/// ones and fully transparent ones can't be picked: you can't select what
/// you can't see.
/// Every brush sizes the same way: hold B and drag (right or up grows it),
/// or press [ and ]. True while B is held, so that drag sizes the brush
/// instead of painting with it.
fn size_brush(ui: &Ui, resp: &egui::Response, size: &mut f32, min: f32) -> bool {
    if ui.ctx().egui_wants_keyboard_input() {
        return false;
    }
    let (b, delta, shrink, grow) = ui.ctx().input(|i| {
        (
            i.key_down(egui::Key::B),
            i.pointer.delta(),
            i.key_pressed(egui::Key::OpenBracket),
            i.key_pressed(egui::Key::CloseBracket),
        )
    });
    if b && (resp.dragged() || resp.drag_started()) {
        *size = (*size + delta.x - delta.y).clamp(min, 400.0);
    }
    if shrink {
        *size = (*size / 1.25).max(min);
    }
    if grow {
        *size = (*size * 1.25).min(400.0);
    }
    b
}

/// C + drag turns a square or line brush and V + drag sets its hardness,
/// the way B + drag sizes it (right or up turns or hardens). True while
/// either is held, so the drag adjusts the brush instead of painting.
/// Without a hardness, V is left to its own shortcut.
fn turn_brush(ui: &Ui, resp: &egui::Response, angle: &mut f32, hardness: Option<&mut f32>) -> bool {
    if ui.ctx().egui_wants_keyboard_input() {
        return false;
    }
    let (c, v, delta) = ui.ctx().input(|i| {
        let plain = !i.modifiers.command && !i.modifiers.alt;
        (plain && i.key_down(egui::Key::C), plain && i.key_down(egui::Key::V), i.pointer.delta())
    });
    let dragging = resp.dragged() || resp.drag_started();
    let amount = delta.x - delta.y;
    if c && dragging {
        // a line looks the same turned half way round; a square sooner
        *angle = (*angle + amount * 0.5).rem_euclid(180.0);
    }
    let Some(hard) = hardness else { return c };
    if v && dragging {
        *hard = (*hard + amount / 200.0).clamp(0.0, 0.95);
    }
    c || v
}

/// The ArtPath under a canvas point (pixels): inside a closed outline, or
/// within `slack` of an open one's stroke. Its mesh index.
fn art_path_at(model: &Model, px: f32, py: f32, slack: f32) -> Option<usize> {
    for path in model.art_paths.iter().rev() {
        let Some(mi) = model.art_meshes.iter().position(|m| m.id == path.mesh) else { continue };
        let pts = ayatsuri_core::artpath::sample(&path.anchors, path.closed, path.step);
        let n = pts.len();
        if path.closed && n >= 3 {
            let mut inside = false;
            for i in 0..n {
                let (Some(a), Some(b)) = (pts.get(i), pts.get((i + 1) % n)) else { continue };
                if (a[1] > py) != (b[1] > py)
                    && px < a[0] + (py - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    inside = !inside;
                }
            }
            if inside {
                return Some(mi);
            }
        }
        let reach = path.width * 0.5 + slack;
        let near = pts.windows(2).any(|w| {
            let [a, b] = w else { return false };
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = (dx * dx + dy * dy).max(1e-9);
            let t = (((px - a[0]) * dx + (py - a[1]) * dy) / len2).clamp(0.0, 1.0);
            let (qx, qy) = (a[0] + t * dx, a[1] + t * dy);
            (px - qx).powi(2) + (py - qy).powi(2) <= reach * reach
        });
        if near {
            return Some(mi);
        }
    }
    None
}

/// The colour the model shows at a point (model units): the top mesh there
/// whose art is solid enough, read from its full-size texture page. A mesh
/// clipped away at that point (outside its mask) doesn't count.
fn color_at(
    puppet: &ayatsuri_core::Puppet,
    pngs: &[Vec<u8>],
    cache: &mut std::collections::HashMap<usize, (usize, u32, u32, Vec<u8>)>,
    ux: f32,
    uy: f32,
) -> Option<[u8; 4]> {
    let mut texel = |mi: usize| -> Option<([u8; 4], f32)> {
        let g = puppet.mesh_geometry(mi)?;
        let (pos, _) = g.positions.as_chunks::<2>();
        let (uv, _) = g.uvs.as_chunks::<2>();
        let (tris, _) = g.indices.as_chunks::<3>();
        let [a, b, c] = *tris.iter().find(|&&[a, b, c]| {
            match (pos.get(a as usize), pos.get(b as usize), pos.get(c as usize)) {
                (Some(p0), Some(p1), Some(p2)) => point_in_triangle(ux, uy, p0, p1, p2),
                _ => false,
            }
        })?;
        let (p0, p1, p2) = (pos.get(a as usize)?, pos.get(b as usize)?, pos.get(c as usize)?);
        let det = (p1[1] - p2[1]) * (p0[0] - p2[0]) + (p2[0] - p1[0]) * (p0[1] - p2[1]);
        if det.abs() < 1e-12 {
            return None;
        }
        let w0 = ((p1[1] - p2[1]) * (ux - p2[0]) + (p2[0] - p1[0]) * (uy - p2[1])) / det;
        let w1 = ((p2[1] - p0[1]) * (ux - p2[0]) + (p0[0] - p2[0]) * (uy - p2[1])) / det;
        let w2 = 1.0 - w0 - w1;
        let (t0, t1, t2) = (uv.get(a as usize)?, uv.get(b as usize)?, uv.get(c as usize)?);
        let u = w0 * t0[0] + w1 * t1[0] + w2 * t2[0];
        let v = w0 * t0[1] + w1 * t1[1] + w2 * t2[1];
        let page = g.texture as usize;
        let png = pngs.get(page)?;
        let fresh = cache.get(&page).is_some_and(|(len, ..)| *len == png.len());
        if !fresh {
            if cache.len() >= 2 {
                cache.clear();
            }
            let img = image::load_from_memory(png).ok()?.into_rgba8();
            cache.insert(page, (png.len(), img.width(), img.height(), img.into_raw()));
        }
        let (_, w, h, px) = cache.get(&page)?;
        let x = ((u.clamp(0.0, 1.0) * *w as f32) as u32).min(w.saturating_sub(1));
        let y = ((v.clamp(0.0, 1.0) * *h as f32) as u32).min(h.saturating_sub(1));
        let at = ((y * w + x) * 4) as usize;
        let &[r, g, b, a] = px.get(at..at + 4)? else { return None };
        Some(([r, g, b, 255], a as f32 / 255.0))
    };
    let order: Vec<(usize, f32, Vec<u32>, bool)> = puppet
        .drawables()
        .filter(|d| d.opacity > 0.05)
        .map(|d| {
            let inverted = d.flags & ayatsuri_format::model::flags::INVERTED_MASK != 0;
            (d.mesh, d.opacity, d.masks.to_vec(), inverted)
        })
        .collect();
    for (mi, opacity, masks, inverted) in order.into_iter().rev() {
        let Some((rgb, alpha)) = texel(mi) else { continue };
        if alpha * opacity < 0.5 {
            continue;
        }
        if !masks.is_empty() {
            let in_mask = masks.iter().any(|&k| texel(k as usize).is_some_and(|(_, a)| a > 0.5));
            if in_mask == inverted {
                continue;
            }
        }
        return Some(rgb);
    }
    None
}

fn hit_mesh(
    puppet: &ayatsuri_core::Puppet,
    ux: f32,
    uy: f32,
    skip: &dyn Fn(usize) -> bool,
) -> Option<usize> {
    let order: Vec<_> = puppet.drawables().filter(|d| d.opacity > 0.004).map(|d| d.mesh).collect();
    for &mi in order.iter().rev() {
        if skip(mi) {
            continue;
        }
        let Some(g) = puppet.mesh_geometry(mi) else { continue };
        let (pos, _) = g.positions.as_chunks::<2>();
        let (tris, _) = g.indices.as_chunks::<3>();
        let inside = tris.iter().any(|&[a, b, cx]| {
            let (Some(p0), Some(p1), Some(p2)) =
                (pos.get(a as usize), pos.get(b as usize), pos.get(cx as usize))
            else {
                return false;
            };
            point_in_triangle(ux, uy, p0, p1, p2)
        });
        if inside {
            return Some(mi);
        }
    }
    None
}

/// Texture pages' alpha for picking, small enough to keep every page: the
/// largest of each block of texels, so thin strokes still count.
#[derive(Default)]
pub(crate) struct AlphaPages {
    pages: std::collections::HashMap<usize, (usize, u32, u32, Vec<u8>)>,
}

impl AlphaPages {
    const MAX: u32 = 1024;

    fn alpha(&mut self, pngs: &[Vec<u8>], page: usize, u: f32, v: f32) -> Option<f32> {
        let png = pngs.get(page)?;
        let fresh = self.pages.get(&page).is_some_and(|(len, ..)| *len == png.len());
        if !fresh {
            let img = image::load_from_memory(png).ok()?.into_rgba8();
            let (w, h) = img.dimensions();
            let step = w.max(h).div_ceil(Self::MAX).max(1);
            let (sw, sh) = (w.div_ceil(step), h.div_ceil(step));
            let mut small = vec![0u8; (sw * sh) as usize];
            for (x, y, px) in img.enumerate_pixels() {
                let at = ((y / step) * sw + x / step) as usize;
                if let Some(a) = small.get_mut(at) {
                    *a = (*a).max(px.0[3]);
                }
            }
            self.pages.insert(page, (png.len(), sw, sh, small));
        }
        let (_, w, h, px) = self.pages.get(&page)?;
        let x = ((u.clamp(0.0, 1.0) * *w as f32) as u32).min(w.saturating_sub(1));
        let y = ((v.clamp(0.0, 1.0) * *h as f32) as u32).min(h.saturating_sub(1));
        px.get((y * w + x) as usize).map(|&a| a as f32 / 255.0)
    }
}

/// Where a point lands in a mesh: its texture page and UV, or None outside.
fn uv_at(puppet: &ayatsuri_core::Puppet, mi: usize, ux: f32, uy: f32) -> Option<(usize, f32, f32)> {
    let g = puppet.mesh_geometry(mi)?;
    let (pos, _) = g.positions.as_chunks::<2>();
    let (uv, _) = g.uvs.as_chunks::<2>();
    let (tris, _) = g.indices.as_chunks::<3>();
    let [a, b, c] = *tris.iter().find(|&&[a, b, c]| {
        match (pos.get(a as usize), pos.get(b as usize), pos.get(c as usize)) {
            (Some(p0), Some(p1), Some(p2)) => point_in_triangle(ux, uy, p0, p1, p2),
            _ => false,
        }
    })?;
    let (p0, p1, p2) = (pos.get(a as usize)?, pos.get(b as usize)?, pos.get(c as usize)?);
    let det = (p1[1] - p2[1]) * (p0[0] - p2[0]) + (p2[0] - p1[0]) * (p0[1] - p2[1]);
    if det.abs() < 1e-12 {
        return None;
    }
    let w0 = ((p1[1] - p2[1]) * (ux - p2[0]) + (p2[0] - p1[0]) * (uy - p2[1])) / det;
    let w1 = ((p2[1] - p0[1]) * (ux - p2[0]) + (p0[0] - p2[0]) * (uy - p2[1])) / det;
    let w2 = 1.0 - w0 - w1;
    let (t0, t1, t2) = (uv.get(a as usize)?, uv.get(b as usize)?, uv.get(c as usize)?);
    let u = w0 * t0[0] + w1 * t1[0] + w2 * t2[0];
    let v = w0 * t0[1] + w1 * t1[1] + w2 * t2[1];
    Some((g.texture as usize, u, v))
}

/// The texture coordinate a point would have on this mesh, taken from the
/// nearest triangle even when the point lies outside it, as a point on the
/// mesh's edge does when it is nudged outward.
fn uv_near(puppet: &ayatsuri_core::Puppet, mi: usize, p: Pos2) -> Option<(f32, f32)> {
    let g = puppet.mesh_geometry(mi)?;
    let pts: Vec<Pos2> = g.positions.as_chunks::<2>().0.iter().map(|q| pos2(q[0], q[1])).collect();
    let (uv, _) = g.uvs.as_chunks::<2>();
    let (corners, weights) = mesh_weights(&pts, g.indices, p)?;
    let mut out = (0.0, 0.0);
    for (k, w) in corners.iter().zip(weights) {
        let t = uv.get(*k)?;
        out.0 += w * t[0];
        out.1 += w * t[1];
    }
    Some(out)
}

/// Every mesh drawn at a point, front first: shown with its parts, not
/// skipped, not clipped away there, and with its art drawn there (a
/// transparent margin of a mesh is not a hit). A model without its
/// textures picks by the triangles alone.
fn hits_visible(
    s: &Session,
    alpha: &mut AlphaPages,
    ux: f32,
    uy: f32,
    skip: &dyn Fn(usize) -> bool,
) -> Vec<usize> {
    let order: Vec<(usize, f32, Vec<u32>, bool)> = s
        .puppet
        .drawables()
        .filter(|d| d.opacity > 0.004)
        .map(|d| {
            let inverted = d.flags & ayatsuri_format::model::flags::INVERTED_MASK != 0;
            (d.mesh, d.opacity, d.masks.to_vec(), inverted)
        })
        .collect();
    let mut drawn = |mi: usize| -> Option<f32> {
        let (page, u, v) = uv_at(&s.puppet, mi, ux, uy)?;
        Some(alpha.alpha(&s.texture_pngs, page, u, v).unwrap_or(1.0))
    };
    let mut out = Vec::new();
    for (mi, opacity, masks, inverted) in order.into_iter().rev() {
        if skip(mi) || !mesh_pickable(s, mi) {
            continue;
        }
        let Some(a) = drawn(mi) else { continue };
        if a * opacity < 0.1 {
            continue;
        }
        if !masks.is_empty() {
            let in_mask = masks.iter().any(|&k| drawn(k as usize).is_some_and(|a| a > 0.1));
            if in_mask == inverted {
                continue;
            }
        }
        out.push(mi);
    }
    out
}

/// The front mesh drawn at a point (see hits_visible).
fn hit_visible(
    s: &Session,
    alpha: &mut AlphaPages,
    ux: f32,
    uy: f32,
    skip: &dyn Fn(usize) -> bool,
) -> Option<usize> {
    hits_visible(s, alpha, ux, uy, skip).first().copied()
}

/// A plain click: the front mesh, or, clicked again within a few points of
/// the last pick while the picked mesh is still under the pointer, the
/// mesh under it (round to the front after the back one).
fn cycle_pick(
    hits: &[usize],
    selected: Option<usize>,
    at: Pos2,
    last: Option<Pos2>,
) -> Option<usize> {
    let again = last.is_some_and(|l| l.distance(at) <= 4.0);
    match selected.and_then(|cur| hits.iter().position(|&h| h == cur)) {
        Some(i) if again => hits.get((i + 1) % hits.len()).copied(),
        _ => hits.first().copied(),
    }
}

/// The scale that fits the canvas in the view, at zoom 1.
/// The canvas zoom's range, as a multiple of the size that fits the view.
const ZOOM_MIN: f32 = 0.02;
const ZOOM_MAX: f32 = 400.0;

/// Zoom by `factor` keeping the canvas point under `pivot` where it is:
/// the new zoom and pan. The pan follows the zoom that happened, so at a
/// limit, where the zoom stops, the view stays put instead of flying off.
fn zoom_about(zoom: f32, pan: Vec2, view_center: Pos2, pivot: Pos2, factor: f32) -> (f32, Vec2) {
    let want = (zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
    let done = want / zoom.max(1e-6);
    let center = view_center + pan;
    (want, pan + (center - pivot) * (done - 1.0))
}

fn fit_scale(view: Rect, c: ayatsuri_format::model::Canvas) -> f32 {
    let (cw, ch) = (c.width.max(1.0), c.height.max(1.0));
    ((view.width() / cw).min(view.height() / ch) * 0.92).max(1e-4)
}

/// Where the canvas's top-left corner sits on screen, and screen points per
/// canvas pixel, at this zoom and pan.
fn view_origin_scale(
    view: Rect,
    c: ayatsuri_format::model::Canvas,
    zoom: f32,
    pan: Vec2,
) -> (Pos2, f32) {
    let (cw, ch) = (c.width.max(1.0), c.height.max(1.0));
    let scale = fit_scale(view, c) * zoom;
    (view.center() + pan - vec2(cw, ch) * scale * 0.5, scale)
}

/// Say something over the canvas for a few seconds (EditorUi::notice; a
/// free function so code holding the session can still set it).
fn set_notice(slot: &mut Option<(String, Option<f64>)>, text: &str) {
    log::info!("notice: {text}");
    *slot = Some((text.to_string(), None));
}

/// Why a mesh being edited cannot be finished yet: it needs three points and
/// a triangle to be drawn at all. Cancel still puts it back.
/// The rest of the mesh pick, when `mi` is in it: the other meshes a Mesh
/// Edit session on `mi` takes along.
fn mesh_pick_others(pick: &[usize], mi: usize) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    if pick.contains(&mi) {
        for &m in pick {
            if m != mi && !out.contains(&m) {
                out.push(m);
            }
        }
    }
    out
}

fn mesh_unfinished(verts: usize, tris: usize) -> Option<&'static str> {
    if verts < 3 {
        Some("A mesh needs at least three points. Add points, or Cancel to undo the edit.")
    } else if tris == 0 {
        Some(
            "This mesh has no triangles, so nothing would be drawn. Connect points, or Cancel to undo the edit.",
        )
    } else {
        None
    }
}

/// A mesh the canvas may pick: shown, and every part above it shown.
/// Every art mesh under deformer `d`, however deep, walking up each mesh's
/// deformer chain at most once per deformer so a loop cannot spin.
fn meshes_under_deformer(model: &Model, d: usize) -> Vec<usize> {
    (0..model.art_meshes.len())
        .filter(|&mi| {
            let mut at = model.art_meshes.get(mi).and_then(|m| m.parent_deformer);
            for _ in 0..=model.deformers.len() {
                match at {
                    Some(x) if x as usize == d => return true,
                    Some(x) => at = model.deformers.get(x as usize).and_then(|q| q.parent_deformer),
                    None => return false,
                }
            }
            false
        })
        .collect()
}

/// Solo as this frame draws it: the soloed meshes by index and the
/// inactive color, or None when Solo is off.
fn solo_view(s: &Session, prefs: &Prefs) -> Option<crate::gpu_view::Solo> {
    let ids = s.solo.as_ref()?;
    let meshes = s
        .puppet
        .model()
        .art_meshes
        .iter()
        .enumerate()
        .filter(|(_, m)| ids.contains(&m.id))
        .map(|(i, _)| i)
        .collect();
    Some(crate::gpu_view::Solo { meshes, tint: solo_tint(prefs) })
}

/// Solo's inactive color, as the renderer takes it.
fn solo_tint(prefs: &Prefs) -> [f32; 4] {
    let [r, g, b, a] = prefs.solo_tint.unwrap_or(SOLO_TINT);
    let f = |x: u8| x as f32 / 255.0;
    [f(r), f(g), f(b), f(a)]
}

/// While Solo is on, a badge in the view's lower left: click it to leave
/// Solo, or set the inactive color beside it. True when the color changed
/// (the caller saves the preferences).
fn solo_badge(ui: &mut Ui, view: Rect, s: &mut Session, prefs: &mut Prefs) -> bool {
    if s.solo.is_none() {
        return false;
    }
    let at = Rect::from_min_size(view.left_bottom() + vec2(12.0, -36.0), vec2(220.0, 24.0));
    let mut changed = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
        ui.horizontal(|ui| {
            let off = ui
                .add(
                    egui::Button::new(
                        // the icon font's X: the bold text font has no ✕ and drew a box
                        egui::RichText::new(format!(
                            "{}  {}",
                            crate::i18n::tr("Solo"),
                            egui_phosphor::regular::X
                        ))
                        .strong(),
                    )
                    .fill(theme::pal().accent),
                )
                .on_hover_text(crate::i18n::tr("Leave Solo (S)"));
            if off.clicked() {
                s.solo = None;
            }
            let mut c = prefs.solo_tint.unwrap_or(SOLO_TINT);
            let mut color = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
            ui.label(crate::i18n::tr("Inactive color"));
            if ui.color_edit_button_srgba(&mut color).changed() {
                c = color.to_srgba_unmultiplied();
                prefs.solo_tint = Some(c);
                changed = true;
            }
        });
    });
    changed
}

/// The inactive color Solo puts over everything else: dimmed and faded.
const SOLO_TINT: [u8; 4] = [90, 90, 100, 110];

/// Highlight Overlapping Polygons' default color: a strong red, half seen.
pub(crate) const OVERLAP_COLOR: [u8; 4] = [255, 64, 96, 120];

/// While Solo is on, only the soloed meshes can be picked (Cubism's Solo
/// keeps the rest from being deformed by mistake).
fn mesh_pickable(s: &Session, mi: usize) -> bool {
    let soloed = s
        .solo
        .as_ref()
        .is_none_or(|ids| s.puppet.model().art_meshes.get(mi).is_some_and(|m| ids.contains(&m.id)));
    soloed
        && s.mesh_shown.get(mi).copied().unwrap_or(true)
        && ancestors_shown(s, s.puppet.model().art_meshes.get(mi).and_then(|m| m.parent_part))
}

/// What the Brush Selection tool paints: the selected warp and the picked
/// meshes, minus anything the eye hides, a lock holds, or the pose fades
/// out. Keys as in `brush_w`: `(1, mesh)` or `(2, deformer)`.
fn brush_targets(
    s: &Session,
    selected: Option<Sel>,
    multi_sel: &[usize],
    locked: &std::collections::HashSet<usize>,
) -> Vec<(u8, usize)> {
    let mut out = Vec::new();
    if let Some(Sel::Deformer(di)) = selected
        && s.deformer_shown.get(di).copied().unwrap_or(true)
        && s.puppet.warp_grid(di).is_some()
    {
        out.push((2, di));
    }
    let drawn: std::collections::HashSet<usize> =
        s.puppet.drawables().filter(|d| d.opacity > 0.004).map(|d| d.mesh).collect();
    let mut meshes = multi_sel.to_vec();
    if let Some(Sel::Mesh(mi)) = selected
        && !meshes.contains(&mi)
    {
        meshes.push(mi);
    }
    for mi in meshes {
        if !locked.contains(&mi) && mesh_pickable(s, mi) && drawn.contains(&mi) {
            out.push((1, mi));
        }
    }
    out
}

fn ancestors_shown(s: &Session, mut parent: Option<u32>) -> bool {
    let mut guard = 0;
    while let Some(p) = parent {
        if !s.part_shown.get(p as usize).copied().unwrap_or(true) {
            return false;
        }
        parent = s.puppet.model().parts.get(p as usize).and_then(|q| q.parent_part);
        guard += 1;
        if guard > 64 {
            break;
        }
    }
    true
}

enum ParamAction {
    /// A click with its modifiers: Ctrl toggles, Shift picks a range.
    Pick(usize, egui::Modifiers),
    Cmd(ParamCmd),
}

fn parameter_row(
    ui: &mut Ui,
    s: &mut Session,
    pi: usize,
    sel_param: &mut Option<usize>,
    can_edit: bool,
    subject: Option<param_menu::Moving>,
    full: bool,
    name_w: f32,
    marks: &KeyMarks,
    actions: &mut Vec<ParamAction>,
) {
    let Some((min, max, default, decimals)) =
        s.puppet.model().parameters.get(pi).map(|p| (p.min, p.max, p.default, p.decimals))
    else {
        return;
    };
    let display = s.param_names.get(pi).cloned().unwrap_or_default();
    let keys = s.param_keys.get(pi).cloned().unwrap_or_default();
    let between = s.param_curve_points.get(pi).cloned().unwrap_or_default();
    let mut v = s.puppet.value(pi);
    ui.horizontal(|ui| {
        // Cubism's "link parameters below": joins this row with the next
        // one into a two-axis pad
        let (lr, lresp) = ui.allocate_exact_size(
            vec2(14.0, 16.0),
            if full { Sense::click() } else { Sense::hover() },
        );
        let lcol = if lresp.hovered() { theme::pal().text } else { theme::pal().text_faint };
        if full {
            ui.painter().text(
                lr.center(),
                Align2::CENTER_CENTER,
                egui_phosphor::regular::LINK_SIMPLE,
                FontId::proportional(11.0),
                lcol.gamma_multiply(if lresp.hovered() { 1.0 } else { 0.6 }),
            );
            if lresp
                .on_hover_text(crate::i18n::tr("Link with the parameter below (2D pad)"))
                .clicked()
            {
                actions.push(ParamAction::Cmd(ParamCmd::Combine(pi)));
            }
        }
        let (nr, nresp) = ui.allocate_exact_size(
            vec2(name_w, 16.0),
            if full { Sense::click_and_drag() } else { Sense::click() },
        );
        if *sel_param == Some(pi) || s.param_picked.contains(&pi) {
            ui.painter().rect_filled(nr, 2.0, theme::pal().select);
        }
        // names start clear of where a label colour's stripe goes
        ui.painter().text(
            nr.left_center() + vec2(6.0, 0.0),
            Align2::LEFT_CENTER,
            truncate(&display, name_chars(name_w)),
            FontId::proportional(11.5),
            theme::pal().text,
        );
        if let Some(Some([r, g, b])) = s.param_colors.get(pi) {
            ui.painter().rect_filled(
                Rect::from_min_size(nr.min, vec2(3.0, nr.height())),
                1.0,
                Color32::from_rgb(*r, *g, *b),
            );
        }
        if nresp.clicked() {
            actions.push(ParamAction::Pick(pi, ui.input(|i| i.modifiers)));
        }
        if nresp.double_clicked() {
            v = default;
            s.puppet.set_value(pi, v);
            s.dirty = true;
        }
        if full {
            nresp.context_menu(|ui| {
                if let Some(c) = param_menu::name_menu(ui, s, pi, subject) {
                    actions.push(ParamAction::Cmd(c));
                }
            });
            // drag the name to reorder; a drop lands before this row
            let mut drop = None;
            let line = Rect::from_min_max(nr.min, pos2(ui.max_rect().max.x, nr.max.y));
            let here = param_menu::Moving::Param(pi);
            param_menu::drag_target(ui, &nresp, line, here, param_menu::Row::Param(pi), &mut drop);
            if let Some(c) = drop {
                actions.push(ParamAction::Cmd(c));
            }
        }
        let slider_w = (ui.available_width() - 68.0).max(40.0);
        let (changed, slider_resp) = param_slider(
            ui,
            slider_w,
            &mut v,
            (min, max, default),
            (&keys, &between),
            &marks.look(pi),
        );
        if slider_resp.is_pointer_button_down_on() {
            s.params_held.push(pi);
        }
        if changed {
            s.puppet.set_value(pi, v);
            s.dirty = true;
        }
        if slider_resp.drag_stopped() {
            log::debug!("parameter {display} dragged to {v:.3}");
        }
        let span = (max - min).max(1e-6);
        let on = keys.iter().copied().find(|k| (v - k).abs() <= span * 1e-4).map(|k| {
            let now =
                s.key_colors.iter().find(|c| c.0 == pi && (c.1 - k).abs() < 1e-5).map(|c| c.2);
            (k, now)
        });
        if full {
            slider_resp.context_menu(|ui| {
                if let Some(c) = param_menu::slider_menu(ui, pi, v, on, can_edit) {
                    actions.push(ParamAction::Cmd(c));
                }
            });
        }
        let dec = decimals.clamp(1, 4) as usize;
        let step = 0.1f32.powi(dec as i32);
        let mut dv = v;
        // the value box sits flush with the row's right edge at a fixed
        // width, exactly where a pad row puts its boxes, so every value in
        // the palette lines up in one column
        let (rest, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        let vr = Rect::from_min_size(pos2(rest.max.x - 52.0, rest.min.y), vec2(52.0, 16.0));
        let vresp = ui.put(
            vr,
            egui::DragValue::new(&mut dv)
                .speed(step)
                .range(min..=max)
                .min_decimals(dec)
                .max_decimals(dec),
        );
        if vresp.is_pointer_button_down_on() || vresp.has_focus() {
            s.params_held.push(pi);
        }
        if vresp.changed() {
            s.puppet.set_value(pi, dv);
            s.dirty = true;
        }
    });
}

// the Cubism two-parameter pad: names left, the square pad centered in the
// slider column, value boxes right, each aligned with its name
fn combined_pad(
    ui: &mut Ui,
    s: &mut Session,
    pa: usize,
    pb: usize,
    sel_param: &mut Option<usize>,
    can_edit: bool,
    subject: Option<param_menu::Moving>,
    menus: bool,
    name_w: f32,
    actions: &mut Vec<ParamAction>,
) {
    let Some((amin, amax, adec)) =
        s.puppet.model().parameters.get(pa).map(|p| (p.min, p.max, p.decimals))
    else {
        return;
    };
    let Some((bmin, bmax, bdec)) =
        s.puppet.model().parameters.get(pb).map(|p| (p.min, p.max, p.decimals))
    else {
        return;
    };
    let name_a = s.param_names.get(pa).cloned().unwrap_or_default();
    let name_b = s.param_names.get(pb).cloned().unwrap_or_default();
    let keys_a = s.param_keys.get(pa).cloned().unwrap_or_default();
    let keys_b = s.param_keys.get(pb).cloned().unwrap_or_default();
    let va = s.puppet.value(pa);
    let vb = s.puppet.value(pb);

    let value_w = 52.0;
    let avail = ui.available_width();
    let slider_w = (avail - 14.0 - name_w - value_w - 18.0).max(60.0);
    let side = 96.0_f32.min(slider_w);
    let (full, _) = ui.allocate_exact_size(vec2(avail, side + 20.0), Sense::hover());
    // the bottom 10 px stay empty so the next row never crowds the pad
    let block = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - 10.0));
    let cy = block.center().y;

    // names align with the pad's top and bottom edges, like Cubism
    let edge = (side - 6.0) * 0.5 - 8.0;
    for (p, label, dy) in [(pa, &name_a, -edge), (pb, &name_b, edge)] {
        let nr = Rect::from_min_size(pos2(block.min.x + 14.0, cy + dy - 8.0), vec2(name_w, 16.0));
        let nresp = ui.interact(
            nr,
            egui::Id::new(("pad-name", pa, p)),
            if menus { Sense::click_and_drag() } else { Sense::click() },
        );
        if *sel_param == Some(p) || s.param_picked.contains(&p) {
            ui.painter().rect_filled(nr, 2.0, theme::pal().select);
        }
        ui.painter().text(
            nr.left_center() + vec2(2.0, 0.0),
            Align2::LEFT_CENTER,
            truncate(label, name_chars(name_w)),
            FontId::proportional(11.5),
            theme::pal().text,
        );
        if nresp.clicked() {
            actions.push(ParamAction::Pick(p, ui.input(|i| i.modifiers)));
        }
        if menus {
            nresp.context_menu(|ui| {
                if let Some(c) = param_menu::name_menu(ui, s, p, subject) {
                    actions.push(ParamAction::Cmd(c));
                }
            });
            let mut drop = None;
            let here = param_menu::Moving::Param(p);
            param_menu::drag_target(ui, &nresp, nr, here, param_menu::Row::Param(p), &mut drop);
            if let Some(c) = drop {
                actions.push(ParamAction::Cmd(c));
            }
        }
    }

    // the pad, centered in the slider column
    // the unlink button sits where the link button was, between the names
    let ur = Rect::from_center_size(pos2(block.min.x + 7.0, cy), vec2(14.0, 16.0));
    let uresp = ui.interact(ur, egui::Id::new(("pad-unlink", pa)), Sense::click());
    ui.painter().text(
        ur.center(),
        Align2::CENTER_CENTER,
        egui_phosphor::regular::LINK_SIMPLE_BREAK,
        FontId::proportional(11.0),
        if uresp.hovered() { theme::pal().text } else { theme::pal().text_faint },
    );
    if menus && uresp.on_hover_text(crate::i18n::tr("Unlink into two sliders")).clicked() {
        actions.push(ParamAction::Cmd(ParamCmd::Uncombine(pa)));
    }
    let col_left = block.min.x + 14.0 + name_w + 6.0;
    let pad =
        Rect::from_center_size(pos2(col_left + slider_w * 0.5, cy), vec2(side - 6.0, side - 6.0));
    let resp =
        ui.interact(pad.expand(5.0), egui::Id::new(("pad", pa, pb)), Sense::click_and_drag());
    let painter = ui.painter();
    // dashed border, the way Cubism draws its pads
    for (from, to) in [
        (pad.left_top(), pad.right_top()),
        (pad.right_top(), pad.right_bottom()),
        (pad.right_bottom(), pad.left_bottom()),
        (pad.left_bottom(), pad.left_top()),
    ] {
        painter.add(egui::Shape::dashed_line(
            &[from, to],
            Stroke::new(1.0, theme::pal().key_ring),
            3.0,
            3.0,
        ));
    }
    let xa =
        |v: f32| pad.min.x + ((v - amin) / (amax - amin).max(1e-6)).clamp(0.0, 1.0) * pad.width();
    // the second parameter grows upward, like Cubism's pads
    let yb =
        |v: f32| pad.max.y - ((v - bmin) / (bmax - bmin).max(1e-6)).clamp(0.0, 1.0) * pad.height();
    for k in &keys_a {
        painter.line_segment(
            [pos2(xa(*k), pad.min.y), pos2(xa(*k), pad.max.y)],
            Stroke::new(1.0, theme::pal().track.gamma_multiply(0.5)),
        );
    }
    for k in &keys_b {
        painter.line_segment(
            [pos2(pad.min.x, yb(*k)), pos2(pad.max.x, yb(*k))],
            Stroke::new(1.0, theme::pal().track.gamma_multiply(0.5)),
        );
    }
    // the key dot pair under the pointer reads as clickable: a lighter
    // ring and the hand cursor
    let hover_pair = resp
        .hover_pos()
        .and_then(|p| key_dot_near(&keys_a, p.x, &xa).zip(key_dot_near(&keys_b, p.y, &yb)));
    if hover_pair.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    for ka in &keys_a {
        for kb in &keys_b {
            let at = pos2(xa(*ka), yb(*kb));
            if hover_pair.is_some_and(|(ha, hb)| (ha - ka).abs() < 1e-5 && (hb - kb).abs() < 1e-5) {
                painter.circle_stroke(
                    at,
                    5.5,
                    Stroke::new(1.2, theme::pal().key_ring.gamma_multiply(0.55)),
                );
            }
            painter.circle(at, 2.6, theme::pal().panel_bg, Stroke::new(1.0, theme::pal().key_ring));
        }
    }
    painter.circle_filled(pos2(xa(va), yb(vb)), 4.5, theme::pal().accent);
    if resp.is_pointer_button_down_on() {
        s.params_held.push(pa);
        s.params_held.push(pb);
    }
    // the left button only: the right-click menu acts on the values as they
    // are, so opening it must not move the dot
    if (resp.dragged_by(egui::PointerButton::Primary) || resp.clicked())
        && let Some(ptr) = resp.interact_pointer_pos()
    {
        let fa = ((ptr.x - pad.min.x) / pad.width()).clamp(0.0, 1.0);
        let fb = ((pad.max.y - ptr.y) / pad.height()).clamp(0.0, 1.0);
        s.puppet.set_value(pa, amin + fa * (amax - amin));
        s.puppet.set_value(pb, bmin + fb * (bmax - bmin));
        s.dirty = true;
    }
    // right-click near a key dot: the pad sticks to it, exactly, the way a
    // slider does, so the menu that opens acts on that key
    if resp.secondary_clicked()
        && let Some(ptr) = resp.interact_pointer_pos()
        && let (Some(ka), Some(kb)) =
            (key_dot_near(&keys_a, ptr.x, &xa), key_dot_near(&keys_b, ptr.y, &yb))
        && ((va - ka).abs() > (amax - amin) * 1e-4 || (vb - kb).abs() > (bmax - bmin) * 1e-4)
    {
        s.puppet.set_value(pa, ka);
        s.puppet.set_value(pb, kb);
        s.dirty = true;
    }
    // the values as the menu sees them, after a snap onto a key dot pair
    let (va, vb) = (s.puppet.value(pa), s.puppet.value(pb));
    let on_pair = key_at(&keys_a, va, amax - amin).zip(key_at(&keys_b, vb, bmax - bmin));
    resp.context_menu(|ui| {
        // the slider popup for each of the pad's two parameters
        ui.menu_button(truncate(&name_a, 18), |ui| {
            if let Some(c) = param_menu::slider_menu(ui, pa, va, None, can_edit) {
                actions.push(ParamAction::Cmd(c));
            }
        });
        ui.menu_button(truncate(&name_b, 18), |ui| {
            if let Some(c) = param_menu::slider_menu(ui, pb, vb, None, can_edit) {
                actions.push(ParamAction::Cmd(c));
            }
        });
        // the keyform at the key dot pair the pad sits on
        let (ka, kb) = on_pair.unwrap_or((va, vb));
        let on_key = can_edit && on_pair.is_some();
        if ui
            .add_enabled(on_key, egui::Button::new(crate::i18n::tr("Copy form at this key")))
            .clicked()
        {
            actions.push(ParamAction::Cmd(ParamCmd::CopyFormAt(pa, ka, Some((pb, kb)))));
            ui.close();
        }
        if ui
            .add_enabled(on_key, egui::Button::new(crate::i18n::tr("Paste form to this key")))
            .clicked()
        {
            actions.push(ParamAction::Cmd(ParamCmd::PasteFormAt(pa, ka, Some((pb, kb)))));
            ui.close();
        }
        let mut mirror = None;
        param_menu::mirror_items(ui, on_key, pa, ka, Some((pb, kb)), &mut mirror);
        if let Some(c) = mirror {
            actions.push(ParamAction::Cmd(c));
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Reset both")).clicked() {
            let da = s.puppet.model().parameters.get(pa).map(|p| p.default).unwrap_or(0.0);
            let db = s.puppet.model().parameters.get(pb).map(|p| p.default).unwrap_or(0.0);
            s.puppet.set_value(pa, da);
            s.puppet.set_value(pb, db);
            s.dirty = true;
            ui.close();
        }
    });

    // value boxes, each on its name's line
    for (p, v, dec, dy) in [(pa, va, adec, -edge), (pb, vb, bdec, edge)] {
        let vr =
            Rect::from_min_size(pos2(block.max.x - value_w, cy + dy - 8.0), vec2(value_w, 16.0));
        let digits = dec.clamp(1, 4) as usize;
        let step = 0.1f32.powi(digits as i32);
        let mut dv = v;
        let vresp = ui.put(
            vr,
            egui::DragValue::new(&mut dv).speed(step).min_decimals(digits).max_decimals(digits),
        );
        if vresp.is_pointer_button_down_on() || vresp.has_focus() {
            s.params_held.push(p);
        }
        if vresp.changed() {
            s.puppet.set_value(p, dv);
            s.dirty = true;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct WashKey {
    pub(crate) w: u32,
    pub(crate) h: u32,
    pub(crate) base: [u8; 4],
    pub(crate) accent: [u8; 4],
}

/// The header wash as an opaque image: the accent laid over the header
/// colour at 6% on the left, easing to nothing on the right, with triangular
/// noise of about one shade so no stripes form.
pub(crate) fn dithered_wash(k: &WashKey) -> egui::ColorImage {
    let [br, bg, bb, _] = k.base;
    let [ar, ag, ab, _] = k.accent;
    let (w, h) = (k.w as usize, k.h as usize);
    let mut px = Vec::with_capacity(w.saturating_mul(h));
    for y in 0..h {
        for x in 0..w {
            let t = x as f32 / w.max(2).saturating_sub(1) as f32;
            let a = 0.06 * (1.0 - t * t * (3.0 - 2.0 * t));
            // two hashed uniforms summed give triangular noise in -1..1
            let n = noise(x as u32, y as u32, 0) + noise(x as u32, y as u32, 1) - 1.0;
            let mix = |b: u8, c: u8| {
                (f32::from(b) + (f32::from(c) - f32::from(b)) * a + n).round().clamp(0.0, 255.0)
                    as u8
            };
            px.push(Color32::from_rgb(mix(br, ar), mix(bg, ag), mix(bb, ab)));
        }
    }
    egui::ColorImage { size: [w, h], source_size: vec2(w as f32, h as f32), pixels: px }
}

/// A cheap integer hash to 0..1, stable per pixel so the grain never crawls.
fn noise(x: u32, y: u32, salt: u32) -> f32 {
    let mut v =
        x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ salt.wrapping_mul(0xcb1a_b31f);
    v ^= v >> 13;
    v = v.wrapping_mul(0x5bd1_e995);
    v ^= v >> 15;
    (v & 0xffff) as f32 / 65535.0
}

/// What a home card's context menu asked for, applied after the card loop.
enum HomeCmd {
    Open(PathBuf),
    OpenNewWindow(PathBuf),
    ShowInFolder(PathBuf),
    CopyPath(PathBuf),
    Rename(PathBuf),
    Duplicate(PathBuf),
    Remove(PathBuf),
    RemoveMissing,
    ClearAll,
}

fn home_card_menu(ui: &mut Ui, path: &Path, exists: bool, cmd: &mut Option<HomeCmd>) {
    let p = || path.to_path_buf();
    let mut pick = |ui: &mut Ui, label: &'static str, enabled: bool, c: HomeCmd| {
        if ui.add_enabled(enabled, egui::Button::new(crate::i18n::tr(label))).clicked() {
            *cmd = Some(c);
            ui.close();
        }
    };
    pick(ui, "Open", exists, HomeCmd::Open(p()));
    pick(ui, "Open in New Window", exists, HomeCmd::OpenNewWindow(p()));
    ui.separator();
    pick(ui, "Show in Folder", exists, HomeCmd::ShowInFolder(p()));
    pick(ui, "Copy Path", true, HomeCmd::CopyPath(p()));
    ui.separator();
    pick(ui, "Rename…", exists, HomeCmd::Rename(p()));
    pick(ui, "Duplicate", exists, HomeCmd::Duplicate(p()));
    ui.separator();
    pick(ui, "Remove from Recent", true, HomeCmd::Remove(p()));
    pick(ui, "Remove Missing Files", true, HomeCmd::RemoveMissing);
    pick(ui, "Clear Recent", true, HomeCmd::ClearAll);
}

/// Everything after the first dot of the file name, dot included, so
/// `ariu.model3.json` keeps `.model3.json` whole.
fn full_extension(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    name.find('.').filter(|&i| i > 0).map(|i| name[i..].to_string()).unwrap_or_default()
}

/// The file name without its full extension, as the cards show it.
fn card_name(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = full_extension(path);
    name.strip_suffix(ext.as_str()).unwrap_or(&name).to_string()
}

fn rename_file(path: &Path, stem: &str) -> std::io::Result<PathBuf> {
    use std::io::{Error, ErrorKind};
    if stem.is_empty() || stem.contains(['/', '\\']) || stem == "." || stem == ".." {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            crate::i18n::tr("that is not a valid file name"),
        ));
    }
    let target = path.with_file_name(format!("{stem}{}", full_extension(path)));
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        return Err(Error::new(
            ErrorKind::AlreadyExists,
            crate::i18n::tr("a file with that name already exists"),
        ));
    }
    let old_thumb = crate::thumb::cache_path(path);
    std::fs::rename(path, &target)?;
    // a rename keeps size and mtime, so the cached preview carries over
    if let (Some(from), Some(to)) = (old_thumb, crate::thumb::cache_path(&target)) {
        let _ = std::fs::rename(from, to);
    }
    Ok(target)
}

/// `name copy.ext`, then `name copy 2.ext` and so on, never overwriting.
fn duplicate_file(path: &Path) -> std::io::Result<PathBuf> {
    let (stem, ext) = (card_name(path), full_extension(path));
    let target = (1..1000)
        .map(|n| {
            let suffix = if n == 1 { " copy".to_string() } else { format!(" copy {n}") };
            path.with_file_name(format!("{stem}{suffix}{ext}"))
        })
        .find(|t| !t.exists())
        .ok_or_else(|| std::io::Error::other(crate::i18n::tr("too many copies")))?;
    std::fs::copy(path, &target)?;
    Ok(target)
}

/// Open the system file manager with the file selected where the platform
/// allows it, else on its folder.
fn show_in_folder(path: &Path) -> std::io::Result<()> {
    use std::process::Command;
    if cfg!(target_os = "macos") {
        return Command::new("open").arg("-R").arg(path).spawn().map(|_| ());
    }
    if cfg!(target_os = "windows") {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path);
        return Command::new("explorer").arg(arg).spawn().map(|_| ());
    }
    // the freedesktop file manager interface selects the file (Dolphin,
    // Nautilus, Nemo, Thunar...); plain xdg-open on the folder otherwise
    let uri = format!("file://{}", path.display());
    let selected = Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.FileManager1",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
        ])
        .arg(format!("array:string:{uri}"))
        .arg("string:")
        .output()
        .is_ok_and(|o| o.status.success());
    if selected {
        return Ok(());
    }
    let folder = path.parent().unwrap_or(path);
    Command::new("xdg-open").arg(folder).spawn().map(|_| ())
}

/// A brush's circle under the pointer, drawn above the canvas and the
/// mesh overlay with a dark edge, so it shows over any art.
fn brush_ring(ctx: &egui::Context, view: Rect, at: Pos2, r: f32, color: Color32) {
    let painter = ctx
        .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("brush-ring")))
        .with_clip_rect(view);
    painter.circle_stroke(at, r, Stroke::new(3.0, Color32::from_black_alpha(140)));
    painter.circle_stroke(at, r, Stroke::new(1.4, color));
}

/// The brush's outline in its shape: a ring for a circle, else its square
/// or line turned to its angle.
fn brush_outline(
    ctx: &egui::Context,
    view: Rect,
    at: Pos2,
    r: f32,
    shape: crate::brush::Shape,
    angle: f32,
    color: Color32,
) {
    let Some(corners) = crate::brush::outline(at, r, shape, angle) else {
        brush_ring(ctx, view, at, r, color);
        return;
    };
    let painter = ctx
        .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("brush-ring")))
        .with_clip_rect(view);
    let path = corners.to_vec();
    painter.add(egui::Shape::closed_line(
        path.clone(),
        Stroke::new(3.0, Color32::from_black_alpha(140)),
    ));
    painter.add(egui::Shape::closed_line(path, Stroke::new(1.4, color)));
}

#[cfg(test)]
mod name_column_tests {
    use super::*;

    #[test]
    fn the_saved_width_is_clamped_and_the_default_fits_thirteen_characters() {
        assert_eq!(name_col_w(None), NAME_W_DEFAULT);
        assert_eq!(name_col_w(Some(10.0)), 60.0);
        assert_eq!(name_col_w(Some(9999.0)), 400.0);
        assert_eq!(name_col_w(Some(150.0)), 150.0);
        assert_eq!(name_chars(NAME_W_DEFAULT), 13);
        assert!(name_chars(400.0) > name_chars(60.0));
        assert!(name_chars(0.0) >= 4);
    }
}

#[cfg(test)]
mod key_dot_tests {
    use super::*;

    #[test]
    fn a_click_within_the_dot_and_its_ring_finds_the_nearest_key() {
        let keys = [0.0, 0.5, 1.0];
        let x = |k: f32| 100.0 + k * 200.0;
        assert_eq!(key_dot_near(&keys, 100.0, &x), Some(0.0));
        assert_eq!(key_dot_near(&keys, 206.0, &x), Some(0.5));
        assert_eq!(key_dot_near(&keys, 300.0 - KEY_DOT_HIT, &x), Some(1.0));
        assert_eq!(key_dot_near(&keys, 150.0, &x), None);
        assert_eq!(key_dot_near(&[], 100.0, &x), None);
    }
}

#[cfg(test)]
mod distinct_keys_tests {
    use super::*;

    #[test]
    fn min_default_max_on_a_zero_to_one_parameter_is_two_keys() {
        assert_eq!(distinct_keys(&[0.0, 0.0, 1.0]), vec![0.0, 1.0]);
        assert_eq!(distinct_keys(&[1.0, 0.0, -1.0]), vec![-1.0, 0.0, 1.0]);
        assert_eq!(default_on_end(0.0, 0.0, 1.0), Some("minimum"));
        assert_eq!(default_on_end(0.0, 1.0, 1.0), Some("maximum"));
        assert_eq!(default_on_end(-1.0, 0.0, 1.0), None);
    }
}

#[cfg(test)]
mod pair_color_tests {
    use super::*;

    #[test]
    fn mirrored_keys_share_a_colour() {
        let keys = [-30.0, -15.0, 0.0, 15.0, 30.0];
        let c = |k| pair_color(&keys, 0.0, 60.0, k);
        assert_eq!(c(0.0), Color32::WHITE);
        assert_eq!(c(-30.0), c(30.0));
        assert_eq!(c(-15.0), c(15.0));
        assert_ne!(c(15.0), c(30.0));
    }
}

#[cfg(test)]
mod home_file_tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ayatsuri-home-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extensions_stay_whole() {
        assert_eq!(full_extension(Path::new("/m/ariu.model3.json")), ".model3.json");
        assert_eq!(card_name(Path::new("/m/ariu.model3.json")), "ariu");
        assert_eq!(full_extension(Path::new("/m/rig.aom")), ".aom");
        assert_eq!(card_name(Path::new("/m/.hidden")), ".hidden");
        assert_eq!(card_name(Path::new("/m/plain")), "plain");
    }

    #[test]
    fn rename_keeps_extension_and_refuses_clobber() {
        let dir = scratch("rename");
        let a = dir.join("a.model3.json");
        std::fs::write(&a, b"{}").unwrap();
        std::fs::write(dir.join("taken.model3.json"), b"{}").unwrap();
        let b = rename_file(&a, "b").unwrap();
        assert_eq!(b, dir.join("b.model3.json"));
        assert!(b.exists() && !a.exists());
        assert!(rename_file(&b, "taken").is_err());
        assert!(rename_file(&b, "../escape").is_err());
        assert!(rename_file(&b, "").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn duplicate_never_overwrites() {
        let dir = scratch("dup");
        let a = dir.join("rig.aom");
        std::fs::write(&a, b"x").unwrap();
        assert_eq!(duplicate_file(&a).unwrap(), dir.join("rig copy.aom"));
        assert_eq!(duplicate_file(&a).unwrap(), dir.join("rig copy 2.aom"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod param_pick_tests {
    use super::*;

    /// An editor holding a blank model with parameters 0..5 in one folder.
    fn editor() -> EditorUi {
        let mut model = Model::new();
        for i in 0..5 {
            model.parameters.push(ayatsuri_format::model::Parameter {
                id: format!("P{i}"),
                min: 0.0,
                max: 1.0,
                default: 0.0,
                repeat: false,
                decimals: 3,
                blend_shape: false,
            });
        }
        let ctx = egui::Context::default();
        let mut s = Session::create(&ctx, "t".into(), String::new(), model).unwrap();
        s.groups = vec![crate::session::ParamGroup {
            name: String::new(),
            params: (0..5).collect(),
            open: true,
            color: None,
        }];
        let mut ed = EditorUi::new();
        ed.session = Some(s);
        ed
    }

    fn picked(ed: &EditorUi) -> Vec<usize> {
        ed.session.as_ref().unwrap().param_picked.clone()
    }

    #[test]
    fn click_ctrl_and_shift_pick() {
        let mut ed = editor();
        ed.pick_param(1, egui::Modifiers::NONE);
        assert_eq!(picked(&ed), vec![1]);
        ed.pick_param(3, egui::Modifiers::COMMAND);
        assert_eq!(picked(&ed), vec![1, 3]);
        ed.pick_param(1, egui::Modifiers::COMMAND);
        assert_eq!(picked(&ed), vec![3]);
        // Shift runs from the last plain or Ctrl click (1, even though that
        // click unpicked it), in palette order, like a file manager
        ed.pick_param(0, egui::Modifiers::SHIFT);
        assert_eq!(picked(&ed), vec![0, 1]);
        ed.pick_param(4, egui::Modifiers::SHIFT);
        assert_eq!(picked(&ed), vec![1, 2, 3, 4]);
        ed.pick_param(2, egui::Modifiers::NONE);
        assert_eq!(picked(&ed), vec![2]);
    }

    #[test]
    fn picked_params_move_together_in_order() {
        let mut ed = editor();
        ed.session.as_mut().unwrap().groups.push(crate::session::ParamGroup {
            name: "Face".into(),
            params: Vec::new(),
            open: false,
            color: None,
        });
        ed.pick_param(3, egui::Modifiers::NONE);
        ed.pick_param(1, egui::Modifiers::COMMAND);
        // a menu on a picked row covers the whole pick, palette order
        assert_eq!(ed.picked_with(1), vec![1, 3]);
        // on an unpicked row only that row
        assert_eq!(ed.picked_with(0), vec![0]);
        ed.run_param_cmd(ParamCmd::MoveSelectedTo(1, 1));
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.groups[0].params, vec![0, 2, 4]);
        assert_eq!(s.groups[1].params, vec![1, 3]);
        assert!(s.groups[1].open);
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;
    use ayatsuri_format::model::{ArtMesh, Binding, Canvas, Parameter};

    /// A mesh under a warp whose grid is bent hard, so its map is far from
    /// linear.
    fn bent_rig() -> ayatsuri_core::Puppet {
        let mut m = Model::new();
        m.canvas = Canvas { pixels_per_unit: 1.0, ..Canvas::default() };
        m.parameters.push(Parameter {
            id: "P".into(),
            min: 0.0,
            max: 1.0,
            default: 0.0,
            repeat: false,
            decimals: 3,
            blend_shape: false,
        });
        m.art_meshes.push(ArtMesh {
            id: "M".into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            texture: 0,
            flags: 0,
            blend: Default::default(),
            vertex_count: 3,
            uvs: vec![0.0; 6],
            indices: vec![0, 1, 2],
            masks: vec![],
            binding: Binding::default(),
            opacities: vec![1.0],
            draw_orders: vec![500.0],
            positions: vec![0.2, 0.2, 0.8, 0.2, 0.5, 0.8],
            blend_shapes: Vec::new(),
            clip_group: None,
            clip_inherit: false,
            multiply: Vec::new(),
            screen: Vec::new(),
            skin: None,
        });
        let w = ayatsuri_core::edit::create_deformer(
            &mut m,
            ayatsuri_core::edit::NewDeformer::Warp { rows: 2, cols: 2 },
            &[Child::Mesh(0)],
            None,
            (0.0, 0.0, 1.0, 1.0),
            None,
            "W".into(),
        )
        .unwrap();
        // bend the grid: pull the centre point far up and right
        if let DeformerKind::Warp(g) = &mut m.deformers[w].kind {
            g.positions[8] += 0.35;
            g.positions[9] -= 0.3;
        }
        let mut p = ayatsuri_core::Puppet::new(m);
        p.update();
        p
    }

    #[test]
    fn a_live_warp_drag_moves_the_mesh_before_release() {
        let mut puppet = bent_rig();
        let before = puppet.drawables().next().map(|d| d.positions.to_vec()).unwrap();
        let live = LiveDrag::start(&mut puppet, LiveTarget::Warp(0)).expect("live drag starts");
        // the whole grid shifted right, as a Bezier drag would hand it over
        let grid: Vec<f32> = live.local.chunks(2).flat_map(|p| [p[0] + 0.1, p[1]]).collect();
        live.show_local(&mut puppet, &grid);
        puppet.update();
        let during = puppet.drawables().next().map(|d| d.positions.to_vec()).unwrap();
        assert!((during[0] - before[0] - 0.1).abs() < 1e-3, "{before:?} -> {during:?}");
        live.restore(&mut puppet);
        puppet.update();
        let after = puppet.drawables().next().map(|d| d.positions.to_vec()).unwrap();
        assert_eq!(after, before);
    }

    #[test]
    fn dragged_points_land_exactly_under_the_pointer() {
        let puppet = bent_rig();
        let parent = Some(0u32);
        // a vertex position in the warp's space and a long drag across the bend
        let (px, py) = (0.3, 0.35);
        let (mdx, mdy) = (0.45, 0.4);
        let (dx, dy) = parent_delta(&puppet, parent, px, py, mdx, mdy);
        let (sx, sy) = puppet.deformer_point(0, px, py);
        let (fx, fy) = puppet.deformer_point(0, px + dx, py + dy);
        let miss = ((fx - (sx + mdx)).powi(2) + (fy - (sy + mdy)).powi(2)).sqrt();
        assert!(miss < 1e-4, "landed {miss} away from the pointer");
        // what the old single linear step did: noticeably short or past
        let e = 1e-3;
        let (ax, ay) = puppet.deformer_point(0, px + e, py);
        let (bx, by) = puppet.deformer_point(0, px, py + e);
        let (j00, j10, j01, j11) = ((ax - sx) / e, (ay - sy) / e, (bx - sx) / e, (by - sy) / e);
        let det = j00 * j11 - j01 * j10;
        let (lx, ly) = ((j11 * mdx - j01 * mdy) / det, (j00 * mdy - j10 * mdx) / det);
        let (gx, gy) = puppet.deformer_point(0, px + lx, py + ly);
        let old_miss = ((gx - (sx + mdx)).powi(2) + (gy - (sy + mdy)).powi(2)).sqrt();
        assert!(old_miss > 0.01, "the bend should defeat one linear step, missed by {old_miss}");
        // no parent: canvas moves are moves
        assert_eq!(parent_delta(&puppet, None, px, py, mdx, mdy), (mdx, mdy));
    }
}

#[cfg(test)]
mod mesh_delete_tests {
    use super::*;
    use ayatsuri_format::model::{ArtMesh, Binding};

    /// An editor holding three named meshes, A, B and C.
    fn editor() -> EditorUi {
        let mut model = Model::new();
        for i in 0..3 {
            model.art_meshes.push(ArtMesh {
                id: format!("ArtMesh{i}"),
                parent_part: None,
                parent_deformer: None,
                visible: true,
                enabled: true,
                texture: 0,
                flags: 0,
                blend: Default::default(),
                vertex_count: 3,
                uvs: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
                indices: vec![0, 1, 2],
                masks: vec![],
                binding: Binding::default(),
                opacities: vec![1.0],
                draw_orders: vec![500.0],
                positions: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
                blend_shapes: Vec::new(),
                clip_group: None,
                clip_inherit: false,
                multiply: Vec::new(),
                screen: Vec::new(),
                skin: None,
            });
        }
        let ctx = egui::Context::default();
        let mut s = Session::create(&ctx, "t".into(), String::new(), model).unwrap();
        s.mesh_names = vec!["A".into(), "B".into(), "C".into()];
        s.mesh_shown = vec![true, false, true];
        let mut ed = EditorUi::new();
        ed.session = Some(s);
        ed
    }

    #[test]
    fn clip_by_on_a_pick_clips_every_mesh_in_it() {
        let mut ed = editor();
        ed.multi_sel = vec![0, 1];
        ed.selected = Some(Sel::Mesh(0));
        ed.start_clip_pick(0);
        assert_eq!((ed.clip_pick, ed.clip_also.clone()), (Some(0), vec![1]));
        assert_eq!(ed.multi_sel, vec![0, 1]);
        let s = ed.session.as_mut().unwrap();
        assert!(s.edit(|m| add_mask_to(m, &[0, 1], 2)));
        let masks: Vec<Vec<u32>> =
            s.puppet.model().art_meshes.iter().map(|m| m.masks.clone()).collect();
        assert_eq!(masks, vec![vec![2], vec![2], vec![]]);
        // once is enough, and it is one undo step
        assert!(!s.edit(|m| add_mask_to(m, &[0, 1], 2)));
        s.undo();
        assert!(s.puppet.model().art_meshes.iter().all(|m| m.masks.is_empty()));
    }

    #[test]
    fn draw_order_on_a_key_sets_that_key_and_between_keys_moves_them_all() {
        use ayatsuri_core::edit::Target;
        let mut ed = editor();
        let s = ed.session.as_mut().unwrap();
        assert!(s.edit(|m| {
            m.parameters.push(ayatsuri_format::model::Parameter {
                id: "P".into(),
                min: 0.0,
                max: 1.0,
                default: 0.0,
                repeat: false,
                decimals: 3,
                blend_shape: false,
            });
            true
        }));
        ed.selected = Some(Sel::Mesh(0));
        ed.sel_param = Some(0);
        ed.add_keys_to_selection(vec![0.0, 1.0]);
        let s = ed.session.as_mut().unwrap();
        let orders = |s: &Session| s.puppet.model().art_meshes[0].draw_orders.clone();
        assert_eq!(orders(s), [500.0, 500.0]);
        // on the key at 1: only that key
        s.puppet.set_value(0, 1.0);
        s.puppet.update();
        let at = DrawOrderEdit::read(s, Target::ArtMesh(0), None);
        assert!(s.edit(|m| at.apply(m, 700.0)));
        assert_eq!(orders(s), [500.0, 700.0]);
        // halfway: shows the blend, and a change moves both keys
        s.puppet.set_value(0, 0.5);
        s.puppet.update();
        let between = DrawOrderEdit::read(s, Target::ArtMesh(0), None);
        assert_eq!((between.keys.clone(), between.shown), (None, 600.0));
        assert!(s.edit(|m| between.apply(m, 610.0)));
        assert_eq!(orders(s), [510.0, 710.0]);
    }

    fn names(ed: &EditorUi) -> Vec<String> {
        let s = ed.session.as_ref().unwrap();
        (0..s.puppet.model().art_meshes.len()).map(|i| s.mesh_name(i)).collect()
    }

    #[test]
    fn names_and_visibility_follow_their_meshes_through_undo() {
        let mut ed = editor();
        ed.deform_paths.insert((2, 2), Vec::new());
        ed.selected = Some(Sel::Mesh(0));
        ed.delete_meshes(vec![0]);
        assert_eq!(names(&ed), ["B", "C"]);
        assert_eq!(ed.session.as_ref().unwrap().mesh_shown, vec![false, true]);
        assert!(ed.deform_paths.contains_key(&(1, 2)));
        assert!(ed.selected.is_none());
        ed.session.as_mut().unwrap().undo();
        assert_eq!(names(&ed), ["A", "B", "C"]);
        assert_eq!(ed.session.as_ref().unwrap().mesh_shown, vec![true, false, true]);
        ed.session.as_mut().unwrap().redo();
        assert_eq!(names(&ed), ["B", "C"]);
    }

    #[test]
    fn a_menu_on_a_picked_mesh_takes_the_whole_pick() {
        let mut ed = editor();
        ed.selected = Some(Sel::Mesh(2));
        ed.multi_sel = vec![0];
        assert_eq!(ed.mesh_pick_with(0), vec![0, 2]);
        assert_eq!(ed.mesh_pick_with(1), vec![1]);
        let pick = ed.mesh_pick_with(2);
        ed.delete_meshes(pick);
        assert_eq!(names(&ed), ["B"]);
    }

    #[test]
    fn a_deformer_tool_opens_its_dialog_at_once() {
        let mut ed = editor();
        // with nothing selected too: the dialog follows the selection
        ed.choose_tool(Tool::WarpCreate);
        assert_eq!(ed.pending_create, Some((true, None)));
        ed.pending_create = None;
        ed.selected = Some(Sel::Mesh(0));
        ed.choose_tool(Tool::RotationCreate);
        assert!(ed.tool == Tool::RotationCreate);
        assert_eq!(ed.pending_create, Some((false, None)));
    }

    #[test]
    fn done_waits_for_three_points_and_a_triangle() {
        assert!(mesh_unfinished(2, 0).is_some());
        assert!(mesh_unfinished(4, 0).is_some());
        assert_eq!(mesh_unfinished(3, 1), None);
    }

    #[test]
    fn picking_skips_hidden_meshes_and_cycles_on_a_second_click() {
        let mut ed = editor();
        ed.session.as_mut().unwrap().puppet.update();
        let s = ed.session.as_ref().unwrap();
        let mut alpha = AlphaPages::default();
        // three meshes on one spot, B hidden: only A and C are hits
        let hits = hits_visible(s, &mut alpha, 0.2, 0.2, &|_| false);
        assert_eq!(hits.len(), 2);
        assert!(!hits.contains(&1));
        assert!(hits_visible(s, &mut alpha, 5.0, 5.0, &|_| false).is_empty());
        // a first click takes the front; again on the spot, the one under it
        let at = pos2(10.0, 10.0);
        let front = cycle_pick(&hits, None, at, None);
        assert_eq!(front, hits.first().copied());
        let next = cycle_pick(&hits, front, at + vec2(1.0, 0.0), Some(at));
        assert_eq!(next, hits.get(1).copied());
        assert_eq!(cycle_pick(&hits, next, at, Some(at)), front);
        // a click somewhere else starts from the front again
        assert_eq!(cycle_pick(&hits, next, at + vec2(30.0, 0.0), Some(at)), front);
    }
}

#[cfg(test)]
mod key_cmd_tests {
    use super::*;
    use ayatsuri_format::model::{ArtMesh, Binding, BindingAxis, Parameter};

    /// One mesh keyed on P at -1, 0 and 1, its vertex at x = key value.
    fn editor() -> EditorUi {
        let mut model = Model::new();
        model.parameters.push(Parameter {
            id: "P".into(),
            min: -1.0,
            max: 1.0,
            default: 0.0,
            repeat: false,
            decimals: 3,
            blend_shape: false,
        });
        model.art_meshes.push(ArtMesh {
            id: "ArtMesh0".into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            texture: 0,
            flags: 0,
            blend: Default::default(),
            vertex_count: 1,
            uvs: vec![0.0, 0.0],
            indices: vec![0, 0, 0],
            masks: vec![],
            binding: Binding {
                curves: Vec::new(),
                axes: vec![BindingAxis { parameter: 0, keys: vec![-1.0, 0.0, 1.0] }],
            },
            opacities: vec![1.0; 3],
            draw_orders: vec![500.0; 3],
            positions: vec![-1.0, 0.0, 0.0, 0.0, 2.0, 0.0],
            blend_shapes: Vec::new(),
            clip_group: None,
            clip_inherit: false,
            multiply: Vec::new(),
            screen: Vec::new(),
            skin: None,
        });
        let ctx = egui::Context::default();
        let s = Session::create(&ctx, "t".into(), String::new(), model).unwrap();
        let mut ed = EditorUi::new();
        ed.session = Some(s);
        ed.selected = Some(Sel::Mesh(0));
        ed
    }

    #[test]
    fn mesh_edit_takes_the_rest_of_the_pick_and_solo_ends_with_it() {
        assert_eq!(mesh_pick_others(&[3, 1, 3, 2], 1), [3, 2]);
        assert!(mesh_pick_others(&[3, 2], 1).is_empty());
        let mut ed = editor();
        ed.multi_sel = vec![0];
        ed.enter_mesh_edit(0, true);
        assert_eq!(ed.mesh_edit_set(), [0]);
        // S in Mesh Edit is its own solo: the model's stays as it was
        let model_solo = ed.session.as_ref().unwrap().solo.clone();
        let ctx = egui::Context::default();
        ed.run_key_action(&ctx, "solo");
        assert!(ed.mesh_solo);
        assert_eq!(ed.session.as_ref().unwrap().solo, model_solo);
        let solo = ed.session.as_ref().unwrap().solo.clone().unwrap();
        assert!(solo.contains("ArtMesh0"));
        assert_eq!(ed.mesh_edit_solo, Some(None));
    }

    #[test]
    fn the_brush_paints_no_hidden_locked_or_faded_mesh() {
        let mut ed = editor();
        ed.multi_sel = vec![0];
        let locked = std::collections::HashSet::new();
        let s = ed.session.as_mut().unwrap();
        assert_eq!(brush_targets(s, ed.selected, &ed.multi_sel, &locked), [(1, 0)]);
        // the Parts palette's eye
        s.hide(&[0], &[], &[]);
        assert!(brush_targets(s, ed.selected, &ed.multi_sel, &locked).is_empty());
        if let Some(v) = s.mesh_shown.get_mut(0) {
            *v = true;
        }
        s.puppet.set_mesh_visible(0, true);
        s.puppet.update();
        assert_eq!(brush_targets(s, ed.selected, &ed.multi_sel, &locked), [(1, 0)]);
        // a lock
        let locked: std::collections::HashSet<usize> = [0].into_iter().collect();
        assert!(brush_targets(s, ed.selected, &ed.multi_sel, &locked).is_empty());
        // faded out by the pose: opacity 0 at every key
        let locked = std::collections::HashSet::new();
        assert!(s.edit(|m| {
            if let Some(mesh) = m.art_meshes.get_mut(0) {
                mesh.opacities = vec![0.0; 3];
            }
            true
        }));
        assert!(brush_targets(s, ed.selected, &ed.multi_sel, &locked).is_empty());
    }

    #[test]
    fn replicate_makes_one_copy_of_each_picked_parameter() {
        let mut ed = editor();
        let s = ed.session.as_mut().unwrap();
        let made = s.edit(|m| {
            ayatsuri_core::edit::create_parameter(m, "Q".into(), 0.0, 0.0, 1.0).is_some()
        });
        assert!(made);
        s.param_names.resize(2, String::new());
        s.param_names[0] = "Hair".into();
        s.param_names[1] = "Hair".into();
        s.param_picked = vec![0, 1];
        ed.run_param_cmd(param_menu::ParamCmd::Replicate(0));
        let s = ed.session.as_ref().unwrap();
        let ids: Vec<&str> = s.puppet.model().parameters.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["P", "Q", "P2", "Q3"]);
        // two parameters both called Hair still get copies with their own names
        assert_eq!(s.param_names, ["Hair", "Hair", "Hair 2", "Hair 3"]);
        assert_eq!(s.param_colors.len(), 4);
        assert_eq!(s.param_picked, [2, 3]);
    }

    #[test]
    fn select_all_in_mesh_edit_picks_the_points_not_the_meshes() {
        let mut ed = editor();
        ed.enter_mesh_edit(0, false);
        ed.run_key_action(&egui::Context::default(), "select-all");
        assert_eq!(ed.mesh_picked.len(), 1);
        assert!(ed.multi_sel.is_empty());
    }

    /// Select on a parameter picks every mesh and deformer keyed on it:
    /// the warp and the mesh here, not the deformer without keys, with
    /// the deformer as the selection so the pick counts as a group.
    #[test]
    fn select_on_a_parameter_picks_its_keyed_meshes_and_deformers() {
        use ayatsuri_core::edit::{NewDeformer, Target, add_keys, create_deformer};
        let mut ed = editor();
        let (warp, loose) = {
            let s = ed.session.as_mut().unwrap();
            let mut warp = 0;
            let mut loose = 0;
            s.edit(|m| {
                let kind = NewDeformer::Warp { rows: 1, cols: 1 };
                let make = |m: &mut Model, id: &str| {
                    create_deformer(m, kind, &[], None, (0.0, 0.0, 1.0, 1.0), None, id.into())
                        .unwrap()
                };
                warp = make(m, "Keyed");
                loose = make(m, "Loose");
                add_keys(m, Target::Deformer(warp), 0, &[-1.0, 1.0])
            });
            (warp, loose)
        };
        ed.selected = Some(Sel::Deformer(loose));
        ed.def_pick = vec![loose];
        ed.run_param_cmd(param_menu::ParamCmd::Select(0));
        assert_eq!(ed.multi_sel, vec![0]);
        assert_eq!(ed.def_pick, vec![warp]);
        assert_eq!(ed.selected, Some(Sel::Deformer(warp)));
        // what Reflect and friends act on is the whole pick
        let targets = ed.param_targets();
        assert!(targets.contains(&Target::ArtMesh(0)) && targets.contains(&Target::Deformer(warp)));
        assert!(!targets.contains(&Target::Deformer(loose)));
    }

    /// Select on a parameter nothing is keyed on shows a notice and keeps
    /// the selection as it was instead of emptying it.
    #[test]
    fn select_on_an_unkeyed_parameter_shows_a_notice() {
        let mut ed = editor();
        let pi = {
            let s = ed.session.as_mut().unwrap();
            let mut pi = 0;
            s.edit(|m| {
                let mut p = m.parameters[0].clone();
                p.id = "ParamUnused".into();
                m.parameters.push(p);
                pi = m.parameters.len() - 1;
                true
            });
            pi
        };
        ed.selected = Some(Sel::Mesh(0));
        ed.multi_sel = vec![0];
        ed.notice = None;
        ed.run_param_cmd(param_menu::ParamCmd::Select(pi));
        assert_eq!(ed.selected, Some(Sel::Mesh(0)));
        assert_eq!(ed.multi_sel, vec![0]);
        assert!(ed.notice.is_some());
    }

    #[test]
    fn a_replicated_blend_shape_is_still_a_blend_shape() {
        let mut ed = editor();
        let s = ed.session.as_mut().unwrap();
        s.edit(|m| {
            let p = &mut m.parameters[0];
            p.blend_shape = true;
            p.repeat = true;
            p.decimals = 1;
            true
        });
        ed.run_param_cmd(param_menu::ParamCmd::Replicate(0));
        let p = &ed.session.as_ref().unwrap().puppet.model().parameters[1];
        assert_eq!(p.id, "P2");
        assert!(p.blend_shape && p.repeat && p.decimals == 1);
    }

    fn mesh(ed: &EditorUi) -> ArtMesh {
        ed.session.as_ref().unwrap().puppet.model().art_meshes[0].clone()
    }

    #[test]
    fn zooming_at_the_limit_leaves_the_view_where_it_is() {
        let (c, pivot) = (pos2(400.0, 300.0), pos2(700.0, 100.0));
        // below the limit the point under the pointer stays under it
        let (z, pan) = zoom_about(2.0, vec2(10.0, -5.0), c, pivot, 1.5);
        assert_eq!(z, 3.0);
        let under = |z: f32, pan: Vec2| (pivot - (c + pan)) / z;
        let before = under(2.0, vec2(10.0, -5.0));
        assert!((under(z, pan) - before).length() < 1e-3);
        // at the limit nothing moves, however hard the wheel turns
        let (z, pan) = zoom_about(ZOOM_MAX, vec2(10.0, -5.0), c, pivot, 1.5);
        assert_eq!((z, pan), (ZOOM_MAX, vec2(10.0, -5.0)));
    }

    #[test]
    fn add_keys_goes_on_every_selected_mesh() {
        let mut ed = editor();
        // a second, unkeyed mesh beside the first
        if let Some(s) = ed.session.as_mut() {
            s.edit(|m| {
                let mut other = m.art_meshes[0].clone();
                other.id = "ArtMesh1".into();
                other.binding = Default::default();
                other.positions.truncate(2);
                other.opacities = vec![1.0];
                other.draw_orders = vec![500.0];
                m.art_meshes.push(other);
                true
            });
        }
        ed.selected = Some(Sel::Mesh(1));
        ed.multi_sel = vec![0, 1];
        ed.sel_param = Some(0);
        ed.add_keys_to_selection(vec![-1.0, 1.0]);
        let s = ed.session.as_ref().unwrap();
        let m = s.puppet.model();
        assert_eq!(m.art_meshes[1].binding.axes.len(), 1, "the second mesh got keys too");
        assert_eq!(m.art_meshes[1].opacities.len(), 2);
    }

    #[test]
    fn keys_go_on_every_picked_parameter_in_one_step() {
        let mut ed = editor();
        if let Some(s) = ed.session.as_mut() {
            s.edit(|m| {
                m.parameters.push(Parameter {
                    id: "Q".into(),
                    min: 0.0,
                    max: 10.0,
                    default: 0.0,
                    repeat: false,
                    decimals: 3,
                    blend_shape: false,
                });
                true
            });
            s.param_picked = vec![0, 1];
        }
        ed.selected = Some(Sel::Mesh(0));
        ed.sel_param = Some(0);
        let undo_before = ed.session.as_ref().unwrap().undo_depth();
        ed.add_keys_on_picked(edit_actions::KeysAt::MinMax);
        let s = ed.session.as_ref().unwrap();
        let axes = &s.puppet.model().art_meshes[0].binding.axes;
        let q = axes.iter().find(|a| a.parameter == 1).expect("Q got keys");
        assert_eq!(q.keys, [0.0, 10.0], "each parameter at its own min and max");
        assert_eq!(s.undo_depth(), undo_before + 1, "one undo step");
    }

    #[test]
    fn shortcuts_show_punctuation_as_its_symbol_and_read_back() {
        let sc = |m, k| egui::KeyboardShortcut::new(m, k);
        assert_eq!(format_shortcut(&sc(egui::Modifiers::NONE, egui::Key::OpenBracket)), "[");
        assert_eq!(
            format_shortcut(&sc(egui::Modifiers::COMMAND, egui::Key::CloseBracket)),
            "Ctrl+]"
        );
        assert_eq!(format_shortcut(&sc(egui::Modifiers::SHIFT, egui::Key::B)), "Shift+B");
        assert_eq!(format_shortcut(&sc(egui::Modifiers::NONE, egui::Key::ArrowLeft)), "Left");
        let back = parse_shortcut("Ctrl+]").map(|s| s.logical_key);
        assert_eq!(back, Some(egui::Key::CloseBracket));
    }

    #[test]
    fn a_combination_is_captured_whole_and_reads_back() {
        use egui::{Key as K, Modifiers as M};
        let ctrl_shift = M::COMMAND.plus(M::SHIFT);
        // holding Ctrl, then Shift, waits; S completes Ctrl+Shift+S
        assert_eq!(captured_key(K::ControlLeft, Some(K::ControlLeft), M::COMMAND), None);
        assert_eq!(captured_key(K::ShiftLeft, Some(K::ShiftLeft), ctrl_shift), None);
        let (k, m) = captured_key(K::S, Some(K::S), ctrl_shift).unwrap();
        let text = format_shortcut(&egui::KeyboardShortcut::new(m, k));
        assert_eq!(text, "Ctrl+Shift+S");
        assert_eq!(parse_shortcut(&text), Some(egui::KeyboardShortcut::new(ctrl_shift, K::S)));
        // Shift+1 types "!": the key under the finger is what binds
        assert_eq!(
            captured_key(K::Exclamationmark, Some(K::Num1), M::SHIFT),
            Some((K::Num1, M::SHIFT))
        );
        // Ctrl++ reads back as Plus; a lone modifier saved before does not bind
        assert_eq!(parse_shortcut("Ctrl++").map(|s| s.logical_key), Some(K::Plus));
        assert_eq!(parse_shortcut("Ctrl+ControlLeft"), None);
    }

    #[test]
    fn dragging_places_parameters_and_folders_like_layers() {
        use crate::session::ParamGroup;
        use param_menu::{Moving, Place};
        let mut ed = editor();
        let group = |name: &str, params: Vec<usize>| ParamGroup {
            name: name.into(),
            params,
            open: true,
            color: None,
        };
        let layout = |ed: &EditorUi| -> Vec<(String, Vec<usize>)> {
            let s = ed.session.as_ref().unwrap();
            s.groups.iter().map(|g| (g.name.clone(), g.params.clone())).collect()
        };
        let row = |n: &str, p: &[usize]| (n.to_string(), p.to_vec());
        let s = ed.session.as_mut().unwrap();
        s.groups = vec![group("A", vec![0, 1, 2]), group("B", vec![3])];
        // above and below a row: same folder
        ed.run_param_cmd(ParamCmd::Drop(Moving::Param(2), Place::Before(0)));
        ed.run_param_cmd(ParamCmd::Drop(Moving::Param(0), Place::After(1)));
        assert_eq!(layout(&ed), vec![row("A", &[2, 1, 0]), row("B", &[3])]);
        // above a folder: out of every folder, between them
        ed.run_param_cmd(ParamCmd::Drop(Moving::Param(1), Place::BeforeGroup(1)));
        assert_eq!(layout(&ed), vec![row("A", &[2, 0]), row("", &[1]), row("B", &[3])]);
        // below a collapsed folder: out, and the loose run grows
        ed.run_param_cmd(ParamCmd::Drop(Moving::Param(0), Place::AfterGroup(0)));
        assert_eq!(layout(&ed), vec![row("A", &[2]), row("", &[0, 1]), row("B", &[3])]);
        // into a folder: first inside it; the emptied run goes
        ed.run_param_cmd(ParamCmd::Drop(Moving::Param(0), Place::Into(2)));
        ed.run_param_cmd(ParamCmd::Drop(Moving::Param(1), Place::Into(2)));
        assert_eq!(layout(&ed), vec![row("A", &[2]), row("B", &[1, 0, 3])]);
        // under the last row: the end, outside every folder
        ed.run_param_cmd(ParamCmd::Drop(Moving::Param(3), Place::End));
        assert_eq!(layout(&ed), vec![row("A", &[2]), row("B", &[1, 0]), row("", &[3])]);
        // a folder dropped beside a loose parameter splits the run
        ed.run_param_cmd(ParamCmd::Drop(Moving::Param(2), Place::After(3)));
        ed.run_param_cmd(ParamCmd::Drop(Moving::Group(1), Place::After(3)));
        assert_eq!(
            layout(&ed),
            vec![row("A", &[]), row("", &[3]), row("B", &[1, 0]), row("", &[2])]
        );
        // and folders reorder around each other
        ed.run_param_cmd(ParamCmd::Drop(Moving::Group(2), Place::BeforeGroup(0)));
        assert_eq!(layout(&ed), vec![row("B", &[1, 0]), row("A", &[]), row("", &[3, 2])]);
    }

    #[test]
    fn deleting_a_used_parameter_asks_then_unbinds_and_deletes() {
        let mut ed = editor();
        ed.delete_parameter(0);
        // still used by the mesh: nothing deleted yet, the question is up
        assert_eq!(ed.pmenu.delete_ask, Some((0, 1, 0)));
        assert_eq!(ed.session.as_ref().unwrap().puppet.model().parameters.len(), 1);
        ed.pmenu.delete_ask = None;
        ed.delete_parameter_unbinding(0);
        let s = ed.session.as_mut().unwrap();
        assert!(s.puppet.model().parameters.is_empty());
        assert!(s.puppet.model().art_meshes[0].binding.axes.is_empty());
        // one undo brings the parameter and the keys back
        s.undo();
        assert_eq!(s.puppet.model().parameters.len(), 1);
        assert_eq!(s.puppet.model().art_meshes[0].binding.axes.len(), 1);
    }

    #[test]
    fn copy_and_paste_form_act_on_the_key_asked_for_and_leave_the_slider() {
        let mut ed = editor();
        // the slider sits between keys; the menu asks for the keys themselves
        ed.session.as_mut().unwrap().puppet.set_value(0, 0.5);
        ed.run_param_cmd(ParamCmd::CopyFormAt(0, 1.0, None));
        assert_eq!(ed.form_clip.as_ref().map(|(_, l)| l.clone()), Some(vec![2.0, 0.0]));
        ed.run_param_cmd(ParamCmd::PasteFormAt(0, -1.0, None));
        let m = mesh(&ed);
        // the keyform at -1 now holds the shape from the key at 1
        assert_eq!(m.positions, vec![2.0, 0.0, 0.0, 0.0, 2.0, 0.0]);
        // and the slider is where it was
        assert_eq!(ed.session.as_ref().unwrap().puppet.value(0), 0.5);
    }

    #[test]
    fn mirrored_paste_keeps_the_key_in_place_and_flipping_a_key_leaves_the_rest() {
        // the mesh is one point, so its shape is just where it sits: a
        // mirrored paste mirrors the copied shape about its own centre and
        // sets it where the key's shape is, which leaves this point be (the
        // shape itself is checked in keyform's mirrored_form test)
        let mut ed = editor();
        ed.run_param_cmd(ParamCmd::CopyFormAt(0, 1.0, None));
        let depth = ed.session.as_ref().unwrap().undo_depth();
        ed.run_param_cmd(ParamCmd::PasteMirroredAt(0, -1.0, None, true));
        assert_eq!(mesh(&ed).positions, vec![-1.0, 0.0, 0.0, 0.0, 2.0, 0.0]);
        assert!(ed.session.as_ref().unwrap().undo_depth() <= depth + 1, "one undo step at most");
        // flipping the key at 1 alone: the keys at -1 and 0 stay
        let mut ed = editor();
        let depth = ed.session.as_ref().unwrap().undo_depth();
        ed.run_param_cmd(ParamCmd::FlipKeyAt(0, 1.0, None, true));
        assert_eq!(mesh(&ed).positions, vec![-1.0, 0.0, 0.0, 0.0, -2.0, 0.0]);
        assert_eq!(ed.session.as_ref().unwrap().undo_depth(), depth + 1, "one undo step");
        // and twice gives it back, the slider where it was
        ed.run_param_cmd(ParamCmd::FlipKeyAt(0, 1.0, None, true));
        assert_eq!(mesh(&ed).positions, vec![-1.0, 0.0, 0.0, 0.0, 2.0, 0.0]);
        assert_eq!(ed.session.as_ref().unwrap().puppet.value(0), 0.0);
    }

    #[test]
    fn key_at_judges_within_the_sliders_tolerance() {
        assert_eq!(key_at(&[-1.0, 0.0, 1.0], 0.00001, 2.0), Some(0.0));
        assert_eq!(key_at(&[-1.0, 0.0, 1.0], 0.5, 2.0), None);
        assert_eq!(key_at(&[], 0.0, 2.0), None);
    }

    #[test]
    fn delete_keyform_removes_the_key_at_the_value() {
        let mut ed = editor();
        ed.session.as_mut().unwrap().puppet.set_value(0, 1.0);
        ed.run_param_cmd(ParamCmd::DeleteKey(0));
        let m = mesh(&ed);
        assert_eq!(m.binding.axes[0].keys, vec![-1.0, 0.0]);
        assert_eq!(m.positions, vec![-1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn reset_all_evaluates_the_model_again() {
        let mut ed = editor();
        let s = ed.session.as_mut().unwrap();
        s.puppet.set_value(0, 1.0);
        s.dirty = false;
        ed.run_param_cmd(ParamCmd::ResetAll);
        let s = ed.session.as_ref().unwrap();
        assert_eq!(s.puppet.value(0), 0.0);
        assert!(s.dirty);
    }

    #[test]
    fn reflect_turns_the_key_values_around() {
        let mut ed = editor();
        ed.selected = Some(Sel::Mesh(0));
        // keyed x - 1 at -1, x at 0, x + 2 at 1: Reflect swaps the ends
        ed.run_param_cmd(ParamCmd::Reflect(0));
        let m = mesh(&ed);
        assert_eq!(m.binding.axes[0].keys, vec![-1.0, 0.0, 1.0]);
        assert_eq!(m.positions, vec![2.0, 0.0, 0.0, 0.0, -1.0, 0.0]);
        // Batch Reflect does it again for every object on the parameter
        ed.selected = None;
        ed.batch_reflect(&[true]);
        assert_eq!(mesh(&ed).positions, vec![-1.0, 0.0, 0.0, 0.0, 2.0, 0.0]);
    }
}

#[cfg(test)]
mod point_paste_tests {
    use super::*;

    #[test]
    fn a_point_shows_the_art_where_it_draws_not_where_it_was_dropped() {
        // one triangle of art, uv = position / 10
        let art = MeshArt {
            mesh: 0,
            positions: vec![0.0, 0.0, 10.0, 0.0, 0.0, 10.0],
            uvs: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            indices: vec![0, 1, 2],
            reference: ayatsuri_format::model::ArtMesh {
                id: "A".into(),
                parent_part: None,
                parent_deformer: None,
                visible: true,
                enabled: true,
                texture: 0,
                flags: 0,
                blend: Default::default(),
                vertex_count: 3,
                uvs: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
                indices: vec![0, 1, 2],
                masks: vec![],
                binding: Default::default(),
                opacities: vec![1.0],
                draw_orders: vec![500.0],
                positions: vec![0.0, 0.0, 10.0, 0.0, 0.0, 10.0],
                blend_shapes: Vec::new(),
                clip_group: None,
                clip_inherit: false,
                multiply: Vec::new(),
                screen: Vec::new(),
                skin: None,
            },
        };
        // dropped at (4, 4) but the warp drew it at (5, 3)
        let drawn = [0.0, 0.0, 10.0, 0.0, 0.0, 10.0, 5.0, 3.0];
        let spots = art_spots_where_drawn(&art, &drawn, &[3]);
        assert_eq!(spots.len(), 1);
        let (v, (u, t)) = spots[0];
        assert_eq!(v, 3);
        assert!((u - 0.5).abs() < 1e-6 && (t - 0.3).abs() < 1e-6, "{u} {t}");
    }

    #[test]
    fn mesh_edit_reads_the_texture_spot_from_the_art_as_shown() {
        // a 3x3 grid under a bending warp: on screen the art is bent, while
        // its uv is the straight grid
        let bend = |u: f32, v: f32| pos2(u + 0.3 * u * v, v + 0.25 * u * (1.0 - v));
        let mut uvs = Vec::new();
        let mut art = Vec::new();
        for j in 0..3 {
            for i in 0..3 {
                let (u, v) = (i as f32 / 2.0, j as f32 / 2.0);
                uvs.extend([u, v]);
                art.push(bend(u, v));
            }
        }
        let mut idx = Vec::new();
        for j in 0..2u16 {
            for i in 0..2u16 {
                let a = j * 3 + i;
                idx.extend([a, a + 1, a + 4, a, a + 4, a + 3]);
            }
        }
        // sixty small drags of the middle point, each spot read two ways
        let (mut pts, mut old_uvs) = (art.clone(), uvs.clone());
        let mut new_uvs = uvs.clone();
        for k in 0..60 {
            let drop = art[4] + vec2(0.03 * (k as f32).cos(), 0.03 * (k as f32).sin());
            let (t, w) = mesh_weights(&pts, &idx, drop).unwrap();
            let old = mix_uv(&old_uvs, t, w).unwrap();
            let new = art_uv(&art, &idx, &uvs, drop).unwrap();
            (old_uvs[8], old_uvs[9]) = old;
            (new_uvs[8], new_uvs[9]) = new;
            pts[4] = drop;
        }
        // the last drop: read from the art as shown, the point takes the
        // spot the user saw there; read from the mesh as edited, the edits'
        // error has piled up into it
        let shown = art_uv(&art, &idx, &uvs, pts[4]).unwrap();
        assert!((new_uvs[8] - shown.0).abs() < 1e-6 && (new_uvs[9] - shown.1).abs() < 1e-6);
        let drift = (old_uvs[8] - shown.0).abs() + (old_uvs[9] - shown.1).abs();
        assert!(drift > 1e-3, "the old reading drifted only {drift}");
    }

    #[test]
    fn basis_weights_skip_points_in_a_line() {
        // the two nearest and the third are in a line; the fourth is not
        let pts = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(2.0, 0.0), pos2(0.0, 3.0)];
        let (c, w) = basis_weights(&pts, pos2(0.5, 0.5)).unwrap();
        assert_eq!(c, [0, 1, 3]);
        let x: f32 = c.iter().zip(w).map(|(&i, wi)| pts[i].x * wi).sum();
        let y: f32 = c.iter().zip(w).map(|(&i, wi)| pts[i].y * wi).sum();
        assert!((x - 0.5).abs() < 1e-5 && (y - 0.5).abs() < 1e-5, "{x},{y}");
        assert!(basis_weights(&pts[..3], pos2(0.5, 0.5)).is_none());
    }
}

#[cfg(test)]
mod palette_pick_tests {
    use super::*;

    #[test]
    fn click_ctrl_and_shift_pick_parts_in_palette_order() {
        let mut ed = EditorUi::new();
        // palette order differs from index order on purpose
        let order = [4, 1, 3, 0, 2];
        ed.pick_rows(1, false, false, &order, true);
        assert_eq!(ed.part_pick, vec![1]);
        ed.pick_rows(0, true, false, &order, true);
        assert_eq!(ed.part_pick, vec![1, 3, 0]);
        // Ctrl toggles one off and moves the anchor there
        ed.pick_rows(3, false, true, &order, true);
        assert_eq!(ed.part_pick, vec![1, 0]);
        ed.pick_rows(4, true, false, &order, true);
        assert_eq!(ed.part_pick, vec![4, 1, 3]);
        ed.pick_rows(2, false, false, &order, true);
        assert_eq!(ed.part_pick, vec![2]);
    }

    #[test]
    fn deformer_rows_pick_with_ctrl_and_shift_as_in_cubism() {
        let order = [4, 2, 7, 1];
        let mut ed = EditorUi::new();
        ed.pick_def_rows(2, false, false, &order);
        assert!(ed.selected == Some(Sel::Deformer(2)) && ed.def_pick == vec![2]);
        // Ctrl adds just the one clicked, and takes it off again
        ed.pick_def_rows(1, false, true, &order);
        assert_eq!(def_group(ed.selected, &ed.def_pick), vec![2, 1]);
        ed.pick_def_rows(1, false, true, &order);
        assert!(ed.selected == Some(Sel::Deformer(2)) && ed.def_pick == vec![2]);
        // Shift takes every row from the last click to this one
        ed.pick_def_rows(2, false, false, &order);
        ed.pick_def_rows(1, true, false, &order);
        assert_eq!(def_group(ed.selected, &ed.def_pick), vec![2, 7, 1]);
        // a plain click starts over
        ed.pick_def_rows(4, false, false, &order);
        assert_eq!(def_group(ed.selected, &ed.def_pick), vec![4]);
        // a mesh selection does not count as a deformer pick
        ed.selected = Some(Sel::Mesh(0));
        assert!(def_group(ed.selected, &ed.def_pick).is_empty());
        // and one click on a deformer row takes over from a picked mesh,
        // with nothing to clear on the canvas first
        ed.multi_sel = vec![0];
        ed.part_pick = vec![3];
        ed.pick_def_rows(7, false, false, &order);
        assert!(ed.selected == Some(Sel::Deformer(7)) && ed.def_pick == vec![7]);
        assert!(ed.multi_sel.is_empty() && ed.part_pick.is_empty());
        assert!(ed.selection_meshes().is_empty());
    }

    #[test]
    fn shift_click_reaches_across_mesh_and_deformer_rows() {
        // deformer 0 holding mesh 5, then deformer 1 holding meshes 6 and 7
        let rows = [(true, 0), (false, 5), (true, 1), (false, 6), (false, 7)];
        let mut ed = EditorUi::new();
        // a mesh clicked, then Shift on a deformer above it: the deformers
        // between them are picked
        ed.def_row_anchor = Some((false, 7));
        assert!(ed.pick_across(true, 0, &rows));
        assert_eq!(def_group(ed.selected, &ed.def_pick), vec![0, 1]);
        assert!(ed.multi_sel.is_empty());
        // from a deformer down to a mesh: every row between, and the
        // deformers still count as picked
        ed.def_row_anchor = Some((true, 0));
        assert!(ed.pick_across(false, 6, &rows));
        assert_eq!(ed.multi_sel, vec![5, 6]);
        assert_eq!(def_group(ed.selected, &ed.def_pick), vec![0, 1]);
        // the same kind keeps the usual range
        assert!(!ed.pick_across(true, 1, &rows));
    }

    #[test]
    fn only_top_level_deformers_join_a_pick() {
        use ayatsuri_core::edit::{NewDeformer, create_deformer};
        let mut m = Model::new();
        let warp = |m: &mut Model, parent: Option<u32>, id: &str| {
            let kind = NewDeformer::Warp { rows: 1, cols: 1 };
            create_deformer(m, kind, &[], parent, (0.0, 0.0, 1.0, 1.0), None, id.into()).unwrap()
        };
        let a = warp(&mut m, None, "A");
        let b = warp(&mut m, Some(a as u32), "B");
        let c = warp(&mut m, Some(b as u32), "C");
        let d = warp(&mut m, None, "D");
        // siblings at the top, as in Cubism, all move
        assert_eq!(outermost(&m, &[a, d]), vec![a, d]);
        // lower levels can be picked too; inside a picked one they ride along
        assert_eq!(outermost(&m, &[c, a, d]), vec![a, d]);
        assert_eq!(outermost(&m, &[c, b]), vec![b]);
        let ids = |v: Vec<usize>| -> Vec<String> {
            v.into_iter().map(|i| m.deformers[i].id.clone()).collect()
        };
        assert_eq!(ids(outermost(&m, &[c])), vec!["C"]);
        // in the palette: Ctrl+click on a child of a picked deformer is
        // refused, and on its parent drops the child
        let mut ed = EditorUi::new();
        let ctx = egui::Context::default();
        ed.session = Some(Session::create(&ctx, "t".into(), String::new(), m).unwrap());
        let order = [a, b, c, d];
        ed.pick_def_rows(b, false, false, &order);
        ed.pick_def_rows(c, false, true, &order);
        assert_eq!(def_group(ed.selected, &ed.def_pick), vec![b]);
        ed.pick_def_rows(d, false, true, &order);
        ed.pick_def_rows(a, false, true, &order);
        assert_eq!(def_group(ed.selected, &ed.def_pick), vec![d, a]);
        // a Shift run over a branch keeps its top: A and D, not B and C
        ed.pick_def_rows(a, false, false, &order);
        ed.pick_def_rows(d, true, false, &order);
        assert_eq!(def_group(ed.selected, &ed.def_pick), vec![a, d]);
    }

    #[test]
    fn a_picked_group_flips_in_place_or_across_the_canvas_centre() {
        use ayatsuri_core::edit::{NewDeformer, create_deformer};
        let mut m = Model::new();
        // model units: the canvas centre is at x = 1.5
        m.canvas = ayatsuri_format::model::Canvas {
            pixels_per_unit: 1.0,
            origin_x: 0.0,
            origin_y: 0.0,
            width: 3.0,
            height: 1.0,
        };
        for (id, x) in [("Left", 0.0), ("Right", 2.5)] {
            let kind = NewDeformer::Warp { rows: 1, cols: 1 };
            create_deformer(&mut m, kind, &[], None, (x, 0.0, x + 1.0, 1.0), None, id.into())
                .unwrap();
        }
        let ctx = egui::Context::default();
        let mut ed = EditorUi::new();
        ed.session = Some(Session::create(&ctx, "t".into(), String::new(), m).unwrap());
        ed.selected = Some(Sel::Deformer(0));
        ed.def_pick = vec![0, 1];
        let span = |ed: &mut EditorUi, d: usize| {
            let s = ed.session.as_mut().unwrap();
            s.puppet.update();
            world_extent(&s.puppet, ayatsuri_core::edit::Target::Deformer(d))
                .map(|e| (e.0, e.2))
                .unwrap()
        };
        let (l, r) = (span(&mut ed, 0), span(&mut ed, 1));
        let mid2 = 3.0;
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4;
        // the menu's flip: each in place, so a symmetric grid keeps its span
        ed.flip_selection(true);
        let (l1, r1) = (span(&mut ed, 0), span(&mut ed, 1));
        assert!(near(l1, l) && near(r1, r), "{l:?} {r:?} -> {l1:?} {r1:?}");
        // the dialog's within-the-parent flip: each across the canvas
        // centre, as under no deformer, so they swap sides
        ed.flip_selection_with(true, false, false, &[]);
        let (l2, r2) = (span(&mut ed, 0), span(&mut ed, 1));
        assert!(near(l2, (mid2 - l.1, mid2 - l.0)), "{l:?} -> {l2:?}");
        assert!(near(r2, (mid2 - r.1, mid2 - r.0)), "{r:?} -> {r2:?}");
        assert!(l2.0 > r2.1, "they swapped sides");
    }

    #[test]
    fn an_unassigned_shortcut_has_no_key() {
        let sc = parse_shortcut(UNSET_KEY).unwrap();
        assert_eq!(format_shortcut(&sc), "");
        let mut ed = EditorUi::new();
        ed.prefs.keybinds.push(("auto-connect".into(), UNSET_KEY.into()));
        assert_eq!(format_shortcut(&ed.bound("auto-connect")), "");
    }

    #[test]
    fn default_shortcuts_never_share_a_key() {
        // Modeling and the Timeline split a few keys by workspace
        let mut seen: Vec<(&str, egui::Modifiers, egui::Key)> = Vec::new();
        for &(_, id, _, m, k) in KEY_ACTIONS {
            if k == egui::Key::F35 {
                continue;
            }
            for &(other, om, ok) in &seen {
                let split = id.starts_with("anim-") != other.starts_with("anim-");
                assert!(om != m || ok != k || split, "{id} and {other} share a key");
            }
            seen.push((id, m, k));
        }
    }

    #[test]
    fn mesh_rows_extend_what_the_canvas_selected() {
        let mut ed = EditorUi::new();
        ed.selected = Some(Sel::Mesh(5));
        ed.pick_rows(7, false, true, &[5, 6, 7], false);
        assert_eq!(ed.multi_sel, vec![5, 7]);
        // Shift from a canvas selection runs from that mesh
        let mut ed = EditorUi::new();
        ed.selected = Some(Sel::Mesh(6));
        ed.pick_rows(8, true, false, &[5, 6, 7, 8], false);
        assert_eq!(ed.multi_sel, vec![6, 7, 8]);
    }
}

#[cfg(test)]
mod palette_search_tests {
    use super::*;

    #[test]
    fn a_search_keeps_matches_their_ancestors_and_whats_inside_a_match() {
        // 0 Head > 1 Face > 2 Eyes ; 3 Body
        let parents = [None, Some(0), Some(1), None];
        // meshes: iris (in Eyes), mouth (in Face), shirt (in Body)
        let leaf_parent = [Some(2), Some(1), Some(3)];
        // searching "iris": only the iris and the folders above it
        let (nodes, leaves) = search_keep(
            &parents,
            &[false, false, false, false],
            &leaf_parent,
            &[true, false, false],
        );
        assert_eq!(nodes, vec![true, true, true, false]);
        assert_eq!(leaves, vec![true, false, false]);
        // searching "face": the Face folder shows all it holds
        let (nodes, leaves) = search_keep(
            &parents,
            &[false, true, false, false],
            &leaf_parent,
            &[false, false, false],
        );
        assert_eq!(nodes, vec![true, true, true, false]);
        assert_eq!(leaves, vec![true, true, false]);
        assert!(matches_search("ey", &["Eye L", "ArtMesh3"]));
        assert!(!matches_search("ey", &["Mouth"]));
    }
}

#[cfg(test)]
mod eyedropper_tests {
    use super::*;
    use ayatsuri_format::model::{ArtMesh, Binding, Canvas};

    #[test]
    fn the_eyedropper_reads_the_texel_under_the_point() {
        let mut m = Model::new();
        m.canvas = Canvas { pixels_per_unit: 1.0, ..Canvas::default() };
        m.art_meshes.push(ArtMesh {
            id: "Q".into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            texture: 0,
            flags: 0,
            blend: Default::default(),
            vertex_count: 4,
            uvs: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
            indices: vec![0, 1, 2, 0, 2, 3],
            masks: vec![],
            binding: Binding::default(),
            opacities: vec![1.0],
            draw_orders: vec![500.0],
            positions: vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
            blend_shapes: Vec::new(),
            clip_group: None,
            clip_inherit: false,
            multiply: Vec::new(),
            screen: Vec::new(),
            skin: None,
        });
        let mut puppet = ayatsuri_core::Puppet::new(m);
        puppet.update();
        let px = vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        let mut png = Vec::new();
        image::RgbaImage::from_raw(2, 2, px)
            .unwrap()
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let pages = vec![png];
        let mut cache = std::collections::HashMap::new();
        let at = |x, y, cache: &mut _| color_at(&puppet, &pages, cache, x, y);
        assert_eq!(at(0.25, 0.25, &mut cache), Some([255, 0, 0, 255]));
        assert_eq!(at(0.75, 0.25, &mut cache), Some([0, 255, 0, 255]));
        assert_eq!(at(0.25, 0.75, &mut cache), Some([0, 0, 255, 255]));
        assert_eq!(at(2.0, 2.0, &mut cache), None);
    }
}

/// The colour blends as the Properties menu lists them: Cubism's order,
/// with the two modes from before 5.3 last.
const COLOR_BLEND_MENU: [ayatsuri_format::model::ColorBlend; 18] = {
    use ayatsuri_format::model::ColorBlend::*;
    [
        Normal,
        Add,
        AddGlow,
        Darken,
        Multiply,
        ColorBurn,
        LinearBurn,
        Lighten,
        Screen,
        ColorDodge,
        Overlay,
        SoftLight,
        HardLight,
        LinearLight,
        Hue,
        Color,
        AddCompatible,
        MultiplyCompatible,
    ]
};

/// What the Clip by row asks for.
struct ClipRow {
    /// The masks after an edit, when they changed.
    masks: Option<Vec<u32>>,
    /// Pick on canvas was clicked.
    toggle_pick: bool,
}

/// Clip by, in one row like Cubism's clipping field: the masks as chips,
/// then a field to type a name or ID into (suggestions drop down, Enter
/// adds the top one or every ID in an `A, B` list), paste IDs or a mesh
/// copied with Ctrl+C into, Backspace on it empty to take the last mask
/// off; then picking on the canvas and copying the masks' IDs.
/// Add `mask` to every target's clipping masks; false when none changed.
fn add_mask_to(model: &mut ayatsuri_format::Model, targets: &[usize], mask: usize) -> bool {
    let mut changed = false;
    for &t in targets {
        let Some(mut list) = model.art_meshes.get(t).map(|m| m.masks.clone()) else { continue };
        if !list.contains(&(mask as u32)) {
            list.push(mask as u32);
            changed |= ayatsuri_core::edit::set_masks(model, t, &list);
        }
    }
    changed
}

fn clip_by_row(
    ui: &mut Ui,
    s: &Session,
    mesh: usize,
    masks: &[u32],
    buf: &mut Option<(usize, String)>,
    picking: bool,
) -> ClipRow {
    let model = s.puppet.model();
    let mut want: Vec<u32> = masks.to_vec();
    let mut toggle_pick = false;
    let mut text = match buf {
        Some((m, t)) if *m == mesh => t.clone(),
        _ => String::new(),
    };
    let field = ui.make_persistent_id(("clip-by", mesh));
    let suggest = field.with("suggest");
    let add = |want: &mut Vec<u32>, mi: usize| {
        if mi != mesh && !want.contains(&(mi as u32)) {
            want.push(mi as u32);
        }
    };
    let index_of = |id: &str| model.art_meshes.iter().position(|m| m.id == id);
    if ui.memory(|m| m.has_focus(field)) {
        // a whole copied mesh would paste as its JSON: it adds its IDs
        let ids = ui.ctx().input_mut(|i| {
            let mut ids = Vec::new();
            i.events.retain(|e| match e {
                egui::Event::Paste(t) => match crate::mesh_clip::ClipFile::from_text(t) {
                    Some(clip) => {
                        ids.extend(clip.meshes.iter().map(|c| c.mesh.id.clone()));
                        false
                    }
                    None => true,
                },
                _ => true,
            });
            ids
        });
        for id in ids {
            match index_of(&id) {
                Some(mi) => add(&mut want, mi),
                None => log::warn!("Clip by: no mesh has the ID {id}"),
            }
        }
    }
    ui.horizontal(|ui| {
        ui.add_sized(
            [74.0, 16.0],
            egui::Label::new(
                egui::RichText::new(crate::i18n::tr("Clip by"))
                    .color(theme::pal().text_faint)
                    .size(11.0),
            ),
        );
        let hint = crate::i18n::tr("Type or paste an ID");
        let r = ui
            .add(
                egui::TextEdit::singleline(&mut text)
                    .id(field)
                    .hint_text(hint)
                    .desired_width((ui.available_width() - 60.0).max(80.0)),
            )
            .on_hover_text(crate::i18n::tr(
                "Type a mesh's name or ID and pick it from the list, or paste IDs separated by \
                 commas (Copy ID on a mesh, or Ctrl+C) and press Enter. Backspace on an empty \
                 field takes the last mask off.",
            ));
        let (enter, esc, back) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Backspace),
            )
        });
        if r.has_focus() && back && text.is_empty() && buf.as_ref().is_some_and(|b| b.1.is_empty())
        {
            want.pop();
        }
        // the meshes the text matches, by name or ID; paths first
        let needle = text.trim().to_lowercase();
        let is_path = |mi: usize| ayatsuri_core::edit::art_path_of(model, mi).is_some();
        let mut matches: Vec<usize> = (0..model.art_meshes.len())
            .filter(|&mi| mi != mesh && !want.contains(&(mi as u32)))
            .filter(|&mi| {
                needle.is_empty()
                    || s.mesh_name(mi).to_lowercase().contains(&needle)
                    || model
                        .art_meshes
                        .get(mi)
                        .is_some_and(|m| m.id.to_lowercase().contains(&needle))
            })
            .collect();
        matches.sort_by_key(|&mi| !is_path(mi));
        // a press on the list takes the focus off the field first: that is
        // a pick on its way, not the end of typing, so the list stays and
        // the text waits for the click
        let hover = suggest.with("hover");
        let over_list = ui.ctx().data(|d| d.get_temp::<bool>(hover)).unwrap_or(false);
        ui.ctx().data_mut(|d| d.insert_temp(hover, false));
        if r.lost_focus() && !(over_list && !enter && !esc) {
            if esc {
                text.clear();
            } else if !text.trim().is_empty() {
                let (found, unknown) = crate::mesh_clip::resolve_ids(model, mesh, &text);
                // a whole name or ID (names have spaces), else the top suggestion
                let exact = matches.iter().copied().find(|&mi| {
                    s.mesh_name(mi).to_lowercase() == needle
                        || model.art_meshes.get(mi).is_some_and(|m| m.id.to_lowercase() == needle)
                });
                if let Some(mi) = exact.filter(|_| found.is_empty() || !unknown.is_empty()) {
                    add(&mut want, mi);
                } else if found.is_empty() {
                    if let Some(&mi) = matches.first() {
                        add(&mut want, mi);
                    }
                } else {
                    for mi in found {
                        add(&mut want, mi as usize);
                    }
                    if !unknown.is_empty() {
                        log::warn!("Clip by: no other mesh has the ID {}", unknown.join(", "));
                    }
                }
                text.clear();
            }
            if enter {
                r.request_focus();
            } else {
                egui::Popup::close_id(ui.ctx(), suggest);
            }
        }
        if r.has_focus() {
            egui::Popup::open_id(ui.ctx(), suggest);
        }
        let mut picked = None;
        egui::Popup::from_response(&r)
            .id(suggest)
            .open_memory(None)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_width(240.0);
                let over = ui.ui_contains_pointer();
                ui.ctx().data_mut(|d| d.insert_temp(hover, over));
                if matches.is_empty() {
                    ui.weak(crate::i18n::tr("No other mesh matches"));
                    return;
                }
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    let mut heading = None;
                    for &mi in matches.iter().take(60) {
                        let path = is_path(mi);
                        if heading != Some(path) {
                            heading = Some(path);
                            ui.weak(if path {
                                crate::i18n::tr("ArtPaths")
                            } else {
                                crate::i18n::tr("Meshes")
                            });
                        }
                        let name = s.mesh_name(mi);
                        let id = model.art_meshes.get(mi).map_or("", |m| m.id.as_str());
                        // a row like the other dropdowns': the name, its ID
                        // faint at the right when the two differ
                        let row = egui::Button::selectable(false, name.as_str())
                            .right_text(
                                egui::RichText::new(if name == id { "" } else { id })
                                    .color(theme::pal().text_faint)
                                    .size(11.0),
                            )
                            .min_size(vec2(ui.available_width(), 0.0));
                        if ui.add(row).clicked() {
                            picked = Some(mi);
                        }
                    }
                });
            });
        if let Some(mi) = picked {
            add(&mut want, mi);
            text.clear();
            r.request_focus();
        }
        if ui
            .selectable_label(picking, egui_phosphor::regular::CROSSHAIR)
            .on_hover_text(crate::i18n::tr(
                "Pick on canvas: click the mask mesh. Shift+click adds several, Esc ends.",
            ))
            .clicked()
        {
            toggle_pick = true;
        }
        if !want.is_empty()
            && ui
                .small_button(egui_phosphor::regular::COPY)
                .on_hover_text(crate::i18n::tr(
                    "Copy these masks' IDs, to paste into another mesh's Clip by",
                ))
                .clicked()
        {
            let ids: Vec<&str> = want
                .iter()
                .filter_map(|&x| model.art_meshes.get(x as usize))
                .map(|m| m.id.as_str())
                .collect();
            ui.ctx().copy_text(ids.join(", "));
        }
        *buf = (r.has_focus() || !text.is_empty()).then(|| (mesh, text.clone()));
    });
    // the masks as chips under the field (x takes one off)
    if !want.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(78.0);
            let mut drop: Option<usize> = None;
            for (at, &x) in want.iter().enumerate() {
                let name = s.mesh_name(x as usize);
                let id = model.art_meshes.get(x as usize).map_or("", |m| m.id.as_str());
                let chip = egui::Button::new((
                    egui::RichText::new(truncate(&name, 22)).size(12.0),
                    egui::RichText::new(egui_phosphor::regular::X).size(12.5),
                ))
                .corner_radius(10.0)
                .min_size(vec2(0.0, 22.0));
                if ui
                    .add(chip)
                    .on_hover_text(format!(
                        "{id}\n{}",
                        crate::i18n::tr("Stop clipping by this mesh")
                    ))
                    .clicked()
                {
                    drop = Some(at);
                }
            }
            if let Some(at) = drop {
                want.remove(at);
            }
        });
    }
    ClipRow { masks: (want != masks).then_some(want), toggle_pick }
}

/// Below a mesh's Clip by: inheriting its masks' clip, the chain that
/// gives, and the clip group it shares its masks through.
/// Clip groups and inherit are experimental (Settings > Experimental):
/// offered when switched on there, and kept visible on a mesh that already
/// uses one so it can be undone.
fn clip_rows(
    ui: &mut Ui,
    s: &mut Session,
    mesh: usize,
    name_buf: &mut String,
    groups_on: bool,
    inherit_on: bool,
) {
    use ayatsuri_core::clip::{ChainStop, chain_of};
    let model = s.puppet.model();
    let Some(m) = model.art_meshes.get(mesh) else { return };
    let (masks, inherit, group) = (m.masks.clone(), m.clip_inherit, m.clip_group);
    let (chain, stop) = chain_of(model, mesh);
    let groups: Vec<String> = model.clip_groups.iter().map(|g| g.name.clone()).collect();
    let shared =
        group.map_or(0, |g| model.art_meshes.iter().filter(|x| x.clip_group == Some(g)).count());
    let names =
        |set: &[u32]| set.iter().map(|&x| s.mesh_name(x as usize)).collect::<Vec<_>>().join(", ");

    let mut want_inherit = inherit;
    if !masks.is_empty() && (inherit_on || inherit) {
        ui.horizontal(|ui| {
            ui.add_space(78.0);
            let label = if masks.len() == 1 {
                crate::i18n::trf("Inherit {mask}'s clip", &[("mask", &names(&masks))])
            } else {
                crate::i18n::tr("Inherit the masks' clip").into()
            };
            ui.checkbox(&mut want_inherit, label).on_hover_text(crate::i18n::tr(
                "Also clip by whatever the masks are clipped by, so a highlight clipped by \
                 the iris stays inside the eye white. moc3 export cannot store it yet: it \
                 exports clipped by its own masks only, and says so.",
            ));
            ui.label(
                egui::RichText::new(crate::i18n::tr("experimental"))
                    .size(10.0)
                    .color(theme::pal().accent),
            );
        });
        if inherit && chain.len() > 1 {
            let mut line = format!("→ {}", s.mesh_name(mesh));
            for set in &chain {
                line.push_str(" ⊂ ");
                line.push_str(&names(set));
            }
            ui.horizontal_wrapped(|ui| {
                ui.add_space(78.0);
                ui.weak(egui::RichText::new(line).size(10.5));
            });
        }
        if inherit {
            let why = match stop {
                Some(ChainStop::MasksDisagree) => Some(
                    "The masks are clipped differently, so there is no one clip to inherit past here",
                ),
                Some(ChainStop::Loop) => {
                    Some("The masks clip each other in a loop; the chain stops there")
                }
                Some(ChainStop::TooDeep) => Some("Inherited clips stop after eight levels"),
                None if chain.len() < 2 => Some("The masks are not clipped by anything yet"),
                None => None,
            };
            if let Some(why) = why {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(78.0);
                    ui.weak(egui::RichText::new(crate::i18n::tr(why)).size(10.5));
                });
            }
        }
    }

    let mut want_group = group;
    let mut save_as: Option<String> = None;
    let mut delete_group = false;
    if groups_on || group.is_some() {
        ui.horizontal(|ui| {
            ui.add_sized(
                [74.0, 16.0],
                egui::Label::new(
                    egui::RichText::new(crate::i18n::tr("Clip group"))
                        .color(theme::pal().text_faint)
                        .size(11.0),
                ),
            );
            let current = want_group
                .and_then(|g| groups.get(g as usize).cloned())
                .unwrap_or_else(|| crate::i18n::tr("none").into());
            egui::ComboBox::from_id_salt(("clip-group", mesh)).selected_text(current).show_ui(
                ui,
                |ui| {
                    ui.selectable_value(&mut want_group, None, crate::i18n::tr("none"));
                    for (g, name) in groups.iter().enumerate() {
                        ui.selectable_value(&mut want_group, Some(g as u32), name);
                    }
                },
            );
            if want_group.is_some()
                && ui
                    .small_button(egui_phosphor::regular::TRASH)
                    .on_hover_text(crate::i18n::tr(
                        "Delete this clip group; its meshes keep the masks they have",
                    ))
                    .clicked()
            {
                delete_group = true;
            }
        });
    }
    if group.is_some() && shared > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(78.0);
            ui.weak(
                egui::RichText::new(crate::i18n::trf(
                    "Changing these masks changes them on all {count} meshes in the group",
                    &[("count", &shared)],
                ))
                .size(10.5),
            );
        });
    }
    if groups_on && group.is_none() && !masks.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(78.0);
            search_menu(ui, crate::i18n::tr("Save as group…"), |ui| {
                ui.add(
                    egui::TextEdit::singleline(name_buf)
                        .hint_text(crate::i18n::tr("Group name, e.g. Eye L"))
                        .desired_width(160.0),
                );
                let name = name_buf.trim().to_string();
                if ui
                    .add_enabled(!name.is_empty(), egui::Button::new(crate::i18n::tr("Save")))
                    .clicked()
                {
                    save_as = Some(name);
                    ui.close();
                }
            })
            .on_hover_text(crate::i18n::tr(
                "Name these masks so other meshes can clip by them too, and change with them",
            ));
        });
    }

    if want_inherit != inherit
        && s.edit(|m| ayatsuri_core::edit::set_clip_inherit(m, mesh, want_inherit))
    {
        log::info!("{} inherits its masks' clip: {want_inherit}", s.mesh_name(mesh));
    }
    if delete_group {
        if let Some(g) = group
            && s.edit(|m| ayatsuri_core::edit::delete_clip_group(m, g as usize))
        {
            log::info!("clip group {g} deleted");
        }
    } else if want_group != group
        && s.edit(|m| ayatsuri_core::edit::set_clip_group(m, mesh, want_group.map(|g| g as usize)))
    {
        log::info!("{} clip group: {want_group:?}", s.mesh_name(mesh));
    }
    if let Some(name) = save_as
        && s.edit(|m| ayatsuri_core::edit::create_clip_group(m, mesh, name.clone()).is_some())
    {
        log::info!("clip group {name} saved from {}", s.mesh_name(mesh));
        name_buf.clear();
    }
}

/// The Inspector's Blend mode and Alpha blend rows, for a mesh or an
/// offscreen part's layer. The two modes from before 5.3 ignore the alpha
/// blend, so it greys out and stays Over with them.
fn blend_rows(ui: &mut Ui, salt: (&str, usize), blend: &mut ayatsuri_format::model::Blend) {
    use ayatsuri_format::model::{AlphaBlend, ColorBlend};
    let label = |ui: &mut egui::Ui, text: &'static str| {
        ui.add_sized(
            [74.0, 16.0],
            egui::Label::new(
                egui::RichText::new(crate::i18n::tr(text))
                    .color(theme::pal().text_faint)
                    .size(11.0),
            ),
        );
    };
    ui.horizontal(|ui| {
        label(ui, "Blend mode");
        egui::ComboBox::from_id_salt(("blend", salt))
            .selected_text(crate::i18n::trc(color_blend_name(blend.color)))
            .show_ui(ui, |ui| {
                for c in COLOR_BLEND_MENU {
                    ui.selectable_value(&mut blend.color, c, crate::i18n::trc(color_blend_name(c)));
                }
            });
    });
    let compatible =
        matches!(blend.color, ColorBlend::AddCompatible | ColorBlend::MultiplyCompatible);
    ui.horizontal(|ui| {
        label(ui, "Alpha blend");
        ui.add_enabled_ui(!compatible, |ui| {
            egui::ComboBox::from_id_salt(("alpha-blend", salt))
                .selected_text(crate::i18n::trc(alpha_blend_name(blend.alpha)))
                .show_ui(ui, |ui| {
                    for a in AlphaBlend::ALL {
                        ui.selectable_value(
                            &mut blend.alpha,
                            a,
                            crate::i18n::trc(alpha_blend_name(a)),
                        );
                    }
                });
        });
    });
    if compatible {
        blend.alpha = AlphaBlend::Over;
    }
}

fn color_blend_name(c: ayatsuri_format::model::ColorBlend) -> &'static str {
    use ayatsuri_format::model::ColorBlend::*;
    match c {
        Normal => "blend|Normal",
        Add => "blend|Add",
        AddGlow => "blend|Add (Glow)",
        Darken => "blend|Darken",
        Multiply => "blend|Multiply",
        ColorBurn => "blend|Color Burn",
        LinearBurn => "blend|Linear Burn",
        Lighten => "blend|Lighten",
        Screen => "blend|Screen",
        ColorDodge => "blend|Color Dodge",
        Overlay => "blend|Overlay",
        SoftLight => "blend|Soft Light",
        HardLight => "blend|Hard Light",
        LinearLight => "blend|Linear Light",
        Hue => "blend|Hue",
        Color => "blend|Color",
        AddCompatible => "blend|Add (Before 5.3)",
        MultiplyCompatible => "blend|Multiply (Before 5.3)",
    }
}

fn alpha_blend_name(a: ayatsuri_format::model::AlphaBlend) -> &'static str {
    use ayatsuri_format::model::AlphaBlend::*;
    match a {
        Over => "blend|Over",
        Atop => "blend|Atop",
        Out => "blend|Out",
        Conjoint => "blend|Conjoint",
        Disjoint => "blend|Disjoint",
    }
}

/// A selected palette row: the selection fill and an accent bar down its
/// left edge, so what is selected (one row or many) reads at a glance.
fn paint_picked_row(ui: &Ui, rect: Rect) {
    let pal = theme::pal();
    ui.painter().rect_filled(rect, 0.0, pal.select);
    let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
    ui.painter().rect_filled(bar, 0.0, pal.accent);
}

#[cfg(test)]
mod atlas_leak_tests {
    use super::*;
    use crate::session::Session;
    use ayatsuri_import::{Document, Layer};

    fn layer(name: &str, x: i32, rgb: [u8; 3]) -> Layer {
        Layer {
            name: name.into(),
            groups: vec![],
            x,
            y: 10,
            width: 30,
            height: 30,
            rgba: [rgb[0], rgb[1], rgb[2], 255].repeat(30 * 30),
            visible: true,
            opacity: 1.0,
            clip_to_below: false,
            blend: ayatsuri_import::Blend::NORMAL,
        }
    }

    #[test]
    fn a_mesh_grown_over_its_neighbour_is_repacked_with_only_its_own_art() {
        let ctx = egui::Context::default();
        let doc = Document {
            width: 200,
            height: 100,
            layers: vec![layer("Red", 10, [255, 0, 0]), layer("Blue", 60, [0, 0, 255])],
            folders: Vec::new(),
        };
        let art = ayatsuri_import::from_layers(&doc).unwrap();
        let mut s = Session::create(&ctx, "t".into(), String::new(), Model::new()).unwrap();
        s.add_imported(&ctx, art, std::path::Path::new("a.psd")).unwrap();
        // the layers come in on pages of their own; the atlas is made first
        assert!(s.atlas_pending());
        let sizes = s.page_sizes();
        let pieces = crate::atlas::pieces(s.puppet.model(), &sizes, &s.art_boxes());
        let layout = crate::atlas::auto_layout(&pieces, 256, false).unwrap();
        s.apply_atlas(&ctx, &pieces, &layout).unwrap();
        assert!(!s.atlas_pending());
        let red = (0..2).find(|&i| s.mesh_name(i) == "Red").unwrap();
        let blue = 1 - red;
        // the red mesh's right edge moves out over the blue layer's art
        let blue_u1 =
            s.puppet.model().art_meshes[blue].uvs.chunks(2).map(|p| p[0]).fold(0.0f32, f32::max);
        assert!(s.edit(|m| {
            let r = &mut m.art_meshes[red];
            let right = r.uvs.chunks(2).map(|p| p[0]).fold(0.0f32, f32::max);
            for uv in r.uvs.chunks_mut(2) {
                if (uv[0] - right).abs() < 1e-6 {
                    uv[0] = blue_u1;
                }
            }
            true
        }));
        let mut ed = EditorUi::new();
        ed.session = Some(s);
        // the export sees the outgrown mesh, and nothing after the layout
        assert_eq!(ed.outgrown_meshes(), vec![red]);
        ed.repack_if_outgrown(&ctx);
        assert!(ed.outgrown_meshes().is_empty());
        let s = ed.session.as_ref().unwrap();
        let m = &s.puppet.model().art_meshes[red];
        let page = image::load_from_memory(&s.texture_pngs[m.texture as usize]).unwrap().to_rgba8();
        let (w, h) = (page.width() as f32, page.height() as f32);
        let (mut u0, mut v0, mut u1, mut v1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for uv in m.uvs.chunks(2) {
            (u0, v0, u1, v1) = (u0.min(uv[0]), v0.min(uv[1]), u1.max(uv[0]), v1.max(uv[1]));
        }
        let (mut reds, mut blues) = (0, 0);
        for y in (v0 * h) as u32..(v1 * h) as u32 {
            for x in (u0 * w) as u32..(u1 * w) as u32 {
                let p = page.get_pixel(x, y);
                if p[3] > 0 && p[2] > 128 {
                    blues += 1;
                }
                if p[3] > 0 && p[0] > 128 {
                    reds += 1;
                }
            }
        }
        assert!(reds > 0, "its own art came along");
        assert_eq!(blues, 0, "the neighbour's did not");
    }
}
