// Keyboard actions and what they do to the selection: flips, forms, locks, visibility, export.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    pub(super) fn run_key_action(&mut self, ctx: &egui::Context, id: &str) {
        log::debug!("shortcut: {id}");
        let have = self.session.is_some();
        match id {
            "new-model" => self.new_model = Some(ModelNew::default()),
            "open" => self.import_dialog(ctx),
            "save" if have => self.save_session(false),
            "save-as" if have => self.save_session(true),
            "close" if have => {
                if self.session.as_ref().is_some_and(|s| s.modified) {
                    self.confirm_close = Some(2);
                } else {
                    self.close_session();
                }
            }
            "export-image" if have => self.open_export(2),
            "export-moc3" if have => self.open_export(0),
            "shortcuts" => {
                self.show_settings = true;
                self.settings_tab = crate::windows::settings::TAB_KEYBOARD;
            }
            "undo" => self.undo_any(),
            "redo" | "redo-alt" => self.redo_any(),
            "select-parent" => self.select_parent(),
            "mesh-edit" => {
                if self.mesh_edit.is_some() {
                    self.mesh_edit = None;
                    self.mesh_drag = None;
                } else if let Some(Sel::Mesh(mi)) = self.selected {
                    self.enter_mesh_edit(mi, false);
                }
            }
            "auto-mesh" if have => self.run_mesh_action(MeshAction::AutoMesh),
            "auto-connect" if have => self.run_mesh_action(MeshAction::AutoConnect),
            "glue-bind" if have => self.run_mesh_action(MeshAction::Bind),
            "glue-unbind" if have => self.run_mesh_action(MeshAction::Unbind),
            "reset-params" => self.reset_parameters(),
            "random-pose" => self.open_random_pose(),
            "rotate-3d" if self.session.is_some() => self.open_rotate3d_dialog(),
            "random-pose-play" => self.random_pose_toggle(),
            "four-corners" if have => self.run_param_cmd(ParamCmd::FourCorners),
            "motion-mirror" if have => {
                if let Some(pi) = self.sel_param {
                    self.run_param_cmd(ParamCmd::Mirror(pi));
                }
            }
            "toggle-visible" => self.toggle_selected_visibility(),
            "lock-selected" => self.toggle_selected_lock(),
            "hide-unselected" => self.set_unselected_visible(false),
            "show-all" => self.set_unselected_visible(true),
            "tool-arrow" => self.tool = Tool::Arrow,
            "tool-lasso" => self.tool = Tool::Lasso,
            // B also sizes a brush (B + drag): with a brush already in hand
            // the switch waits for B to come up without a drag
            "tool-brush" if self.mesh_edit.is_some() => {}
            "tool-brush" if matches!(self.tool, Tool::DeformBrush | Tool::Glue) => {
                // held B repeats the press; the first one counts
                self.brush_tap.get_or_insert(false);
            }
            "tool-brush" => self.tool = Tool::BrushSelect,
            "tool-path" => self.tool = Tool::DeformPath,
            "tool-deform-brush" | "tool-glue" | "tool-artpath" | "tool-auto-mesh" | "tool-warp"
            | "tool-rotation" | "tool-atlas"
                if self.mesh_edit.is_none() =>
            {
                self.choose_tool(match id {
                    "tool-deform-brush" => Tool::DeformBrush,
                    "tool-glue" => Tool::Glue,
                    "tool-artpath" => Tool::ArtPath,
                    "tool-auto-mesh" => Tool::MeshAuto,
                    "tool-warp" => Tool::WarpCreate,
                    "tool-rotation" => Tool::RotationCreate,
                    _ => Tool::TextureAtlas,
                });
            }
            "tool-param-controller" if self.workspace == Workspace::Animation => {
                self.choose_tool(Tool::ParamController);
            }
            "pctrl-follow-target" => {
                self.pc.follow = !self.pc.follow;
                self.anim_applied = f32::NAN;
            }
            "level-1" => self.edit_level = 1,
            "level-2" => self.edit_level = 2,
            "level-3" => self.edit_level = 3,
            "display-all" => {
                self.view_zoom = 1.0;
                self.view_pan = Vec2::ZERO;
            }
            "focus" => self.focus_request = true,
            "rename" if have => self.rename_selected(),
            "rename-deformer" if have => {
                let d = match self.selected {
                    Some(Sel::Deformer(d)) => Some(d),
                    Some(Sel::Mesh(m)) => self.session.as_ref().and_then(|s| {
                        s.puppet.model().art_meshes.get(m)?.parent_deformer.map(|d| d as usize)
                    }),
                    _ => None,
                };
                if let Some(d) = d {
                    self.open_def_rename(d);
                }
            }
            "mirror-edit" => self.mirror_edit = !self.mirror_edit,
            // in Mesh Edit, S solos the mesh being edited; the model's
            // Solo is left alone
            "solo" if self.mesh_edit.is_some() => {
                self.mesh_solo = !self.mesh_solo;
                log::debug!("Mesh Edit solo {}", if self.mesh_solo { "on" } else { "off" });
            }
            "solo" => self.toggle_solo(),
            "highlight-children" => self.highlight_children = !self.highlight_children,
            "guides-clear" => {
                if let Some(s) = &mut self.session
                    && !s.guides.is_empty()
                {
                    s.guides.clear();
                    s.modified = true;
                    log::info!("guide lines cleared");
                }
            }
            // V + drag sets the Deform Brush's hardness, so with that brush
            // in hand the guide waits for V to come up without a drag
            "guide-v-mouse"
                if have && self.tool == Tool::DeformBrush && self.mesh_edit.is_none() =>
            {
                self.guide_tap.get_or_insert((false, ctx.pointer_latest_pos()));
            }
            "guide-h-mouse" | "guide-v-mouse" | "guide-both-mouse" if have => {
                let which = match id {
                    "guide-h-mouse" => Some(false),
                    "guide-v-mouse" => Some(true),
                    _ => None,
                };
                if let Some(p) = ctx.pointer_latest_pos() {
                    self.pending_guide = Some(GuideCmd::Mouse(which, p));
                }
            }
            "zoom-in" => self.view_zoom = (self.view_zoom * 1.25).clamp(ZOOM_MIN, ZOOM_MAX),
            "zoom-out" => self.view_zoom = (self.view_zoom / 1.25).clamp(ZOOM_MIN, ZOOM_MAX),
            "search" => self.focus_search = true,
            // in Mesh Edit, every point of the mesh being edited
            "select-all" if have && self.mesh_edit.is_some() => {
                let n = self
                    .mesh_edit
                    .and_then(|mi| self.session.as_ref()?.puppet.model().art_meshes.get(mi))
                    .map_or(0, |m| m.vertex_count as usize);
                self.mesh_picked = (0..n).collect();
                self.mesh_picked_on = self.mesh_edit;
                log::info!("picked all {n} points");
            }
            "select-all" if have => {
                if let Some(s) = &self.session {
                    self.multi_sel = (0..s.puppet.model().art_meshes.len())
                        .filter(|&m| mesh_pickable(s, m) && !self.mesh_locked.contains(&m))
                        .collect();
                    self.selected = self.multi_sel.last().copied().map(Sel::Mesh);
                    log::info!("selected all {} meshes", self.multi_sel.len());
                }
            }
            "select-children" => {
                if let Some(Sel::Deformer(d)) = self.selected {
                    self.select_children(d);
                }
            }
            "delete-deformer-content" => {
                if let Some(Sel::Deformer(d)) = self.selected {
                    self.delete_deformer_with_content(d);
                }
            }
            "lock-unselected" => {
                let keep = self.selection_meshes();
                if let Some(s) = &self.session {
                    for m in 0..s.puppet.model().art_meshes.len() {
                        if !keep.contains(&m) {
                            self.mesh_locked.insert(m);
                        }
                    }
                }
                log::info!("{} locked mesh(es)", self.mesh_locked.len());
            }
            "temp-zoom" => self.start_temp_deform(temp_deform::Method::Zoom),
            "temp-rotation" => self.start_temp_deform(temp_deform::Method::Rotation),
            "temp-free" => self.start_temp_deform(temp_deform::Method::Free),
            "temp-perspective" => self.start_temp_deform(temp_deform::Method::Perspective),
            "temp-distort" => self.start_temp_deform(temp_deform::Method::Distort),
            "temp-warp" => self.start_temp_deform(temp_deform::Method::Warp),
            "temp-path" => self.start_temp_deform(temp_deform::Method::Path),
            "temp-deselect" => self.end_temp_deform(),
            "unlock-all" => {
                self.mesh_locked.clear();
                self.def_locked.clear();
                log::info!("everything unlocked");
            }
            "copy-form" => self.copy_form(),
            "paste-form" => self.paste_form(),
            "paste-form-mirror-h" => self.paste_form_mirrored(Some(true)),
            "paste-form-mirror-v" => self.paste_form_mirrored(Some(false)),
            "flip-key-h" => self.flip_key(true),
            "flip-key-v" => self.flip_key(false),
            "blend-form" => self.open_blend_form(),
            "revert-original" | "update-original" | "clear-originals" if have => {
                self.original_cmd(id);
            }
            "new-animation" if have => self.open_new_anim(false),
            "new-composition" if have => self.open_new_anim(true),
            "export-animation" if have => {
                self.open_render(ctx, crate::windows::render::Source::Animation);
            }
            "export-timelapse" if have && self.prefs.extras_on() => {
                self.open_render(ctx, crate::windows::render::Source::Timelapse);
            }
            "import-motion" if have => self.pick_motion(),
            "import-audio" if have => self.pick_audio(),
            "import-artwork" if have => self.pick_artwork(false),
            "import-image" if have => self.pick_image(false),
            "import-guide-image" if have => self.pick_image(true),
            "reimport-artwork" if have => self.pick_artwork(true),
            "project-info" if have => self.show_model_info = true,
            "model-stats" if have => self.show_stats = true,
            "settings" => self.show_settings = true,
            "exit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "highlight-overlap" => self.highlight_overlap = !self.highlight_overlap,
            "atlas-view" if have => {
                self.atlas_view = !self.atlas_view;
                log::info!("texture atlas view {}", if self.atlas_view { "on" } else { "off" });
            }
            "guides-show" => self.show_guides = !self.show_guides,
            "guide-images-show" => self.show_guide_images = !self.show_guide_images,
            "guide-images" if have => self.show_guide_image_settings = true,
            "guides-center" if have => self.pending_guide = Some(GuideCmd::Center),
            "guide-at-vertex" if have => self.pending_guide = Some(GuideCmd::AtVertex),
            "guide-settings" if have => self.show_guide_settings = true,
            "guide-snap" => {
                self.prefs.guide_snap_off = !self.prefs.guide_snap_off;
                self.prefs.save();
            }
            "smooth-drag" if self.prefs.extras_on() => {
                self.prefs.smooth_drag = !self.prefs.smooth_drag;
                self.prefs.save();
            }
            "rulers" => {
                self.prefs.rulers_off = !self.prefs.rulers_off;
                self.prefs.save();
            }
            "workspace-modeling" => self.set_workspace(Workspace::Modeling),
            "create-warp" if !self.selection_meshes().is_empty() => {
                self.pending_create = Some((true, None));
            }
            "create-rotation" if !self.selection_meshes().is_empty() => {
                self.pending_create = Some((false, None));
            }
            "conversion-divisions" => {
                if let Some(Sel::Deformer(d)) = self.selected {
                    self.open_def_division(d);
                }
            }
            "new-part" if have => self.open_new_part(false),
            "group-into-part" if have => self.open_new_part(true),
            "clip-by" => {
                if let Some(Sel::Mesh(mi)) = self.selected {
                    self.start_clip_pick(mi);
                }
            }
            "copy-ids" => {
                if let Some(s) = &self.session {
                    let model = s.puppet.model();
                    let ids: Vec<&str> = self
                        .selection_meshes()
                        .into_iter()
                        .filter_map(|m| model.art_meshes.get(m))
                        .map(|m| m.id.as_str())
                        .collect();
                    if !ids.is_empty() {
                        ctx.copy_text(ids.join(", "));
                    }
                }
            }
            "skinning" if matches!(self.selected, Some(Sel::Mesh(_))) => {
                self.open_skin_dialog(false);
            }
            "skin-params" if have => self.open_skin_dialog(true),
            "sphere-warp" if self.selected_warp().is_some() && self.prefs.extras_on() => {
                self.open_sphere_dialog()
            }
            "skin-path" if self.skin_path().is_some() => self.apply_skin(),
            "texture-atlas" if have => self.open_atlas(),
            "artpath-create" if have => {
                self.tool = Tool::ArtPath;
                self.art_draft = None;
            }
            "flip-h" if self.edit_target().is_some() => self.flip_selection(true),
            "flip-v" if self.edit_target().is_some() => self.flip_selection(false),
            "flip-dlg" if self.edit_target().is_some() => self.open_flip_dialog(true),
            "flip-h-only" if have => self.flip_warps_only(true),
            "merge-vertices" if have => self.merge_picked_points(),
            "flip-v-only" if have => self.flip_warps_only(false),
            "physics" if have => self.show_physics = true,
            "template-apply" if have => self.template_dlg = Some(TemplateDlg::apply(false)),
            "template-save" if have => {
                self.template_dlg =
                    Some(TemplateDlg::Save { name: String::new(), description: String::new() });
            }
            "param-create" if have => self.run_param_cmd(ParamCmd::Create(None)),
            "param-folder" if have => self.run_param_cmd(ParamCmd::CreateFolder),
            "batch-reflect" if have => self.run_param_cmd(ParamCmd::BatchReflect),
            "weight-limits" if have => self.run_param_cmd(ParamCmd::WeightLimits),
            "delete-empty-params" if have => self.run_param_cmd(ParamCmd::DeleteEmptyParams),
            "delete-empty-groups" if have => self.run_param_cmd(ParamCmd::DeleteEmptyGroups),
            "params-expand" | "params-collapse" => {
                if let Some(s) = &mut self.session {
                    let open = id == "params-expand";
                    s.groups.iter_mut().for_each(|g| g.open = open);
                }
            }
            "keys-min-max"
            | "keys-min-default-max"
            | "key-add-single"
            | "key-delete-nearest"
            | "extended-interpolation"
            | "param-edit"
            | "param-replicate"
            | "param-delete"
            | "param-link"
            | "param-group"
            | "param-reset"
            | "param-select"
            | "param-reflect"
            | "param-adjust"
            | "param-change" => self.selected_param_action(id),
            "workspace-animation" => self.set_workspace(Workspace::Animation),
            "animation-details" if have => self.open_anim_details(),
            "auto-key" => self.anim_autokey = !self.anim_autokey,
            "timelapse" if have && self.prefs.extras_on() => self.open_timelapse(),
            "work-time" if have && self.prefs.extras_on() => self.show_work_time = true,
            "workspace-save" => self.show_ws_save = true,
            "workspace-manage" => self.show_ws_manage = true,
            "layout-export" => self.pick_layout(true),
            "layout-import" => self.pick_layout(false),
            "layout-reset" => self.reset_workspace(),
            "whats-new" => self.show_whats_new = true,
            "check-updates" => self.check_updates(),
            "anim-first" | "anim-last" | "anim-prev-frame" | "anim-next-frame"
            | "anim-prev-key" | "anim-next-key" | "anim-play"
                if self.workspace == Workspace::Animation =>
            {
                self.timeline_key(id);
            }
            id if id.starts_with("anim-") && self.workspace == Workspace::Animation => {
                self.timeline.act(id);
            }
            _ => {}
        }
    }

    /// Keep Discord Rich Presence in step with what's on screen. Starting and
    /// stopping follow the settings; text only goes out when it changes.
    pub(super) fn update_presence(&mut self) {
        let custom = self.prefs.discord_app_id.trim();
        let id = if custom.is_empty() { crate::discord::APP_ID } else { custom }.to_string();
        let want = !self.prefs.discord_off;
        if !want {
            self.rpc = None;
            return;
        }
        if self.rpc.is_none() || self.rpc_id != id {
            self.rpc = crate::discord::Presence::start(id.clone());
            self.rpc_id = id;
        }
        let details = match &self.session {
            None => "On the home screen".to_string(),
            Some(s) if self.prefs.discord_show_name => format!("Editing {}", s.name),
            Some(_) => "Editing a model".to_string(),
        };
        let state = if self.session.is_none() {
            "Idle"
        } else if self.show_physics {
            "Physics Settings"
        } else if self.mesh_edit.is_some() {
            "Editing a mesh"
        } else {
            match self.workspace {
                Workspace::Animation => "Animation",
                _ => "Modeling",
            }
        };
        if let Some(p) = &mut self.rpc {
            p.show(&details, state);
        }
    }

    /// Whether undo reaches the Timeline's key edits first: in the
    /// Animation workspace, or wherever the Timeline or the Templates
    /// palette is docked, since both edit scene keys.
    fn timeline_undo_here(&self) -> bool {
        self.workspace == Workspace::Animation
            || self.layout.contains(PanelKind::Timeline)
            || self.layout.contains(PanelKind::Templates)
    }

    pub(super) fn can_undo_any(&self) -> bool {
        (self.timeline_undo_here() && self.timeline.can_undo())
            || self.session.as_ref().is_some_and(|s| s.can_undo())
    }

    pub(super) fn can_redo_any(&self) -> bool {
        (self.timeline_undo_here() && self.timeline.can_redo())
            || self.session.as_ref().is_some_and(|s| s.can_redo())
    }

    /// The Timeline's key edits come back first, the model's own history
    /// behind them.
    pub(super) fn undo_any(&mut self) {
        let here = self.timeline_undo_here();
        if let Some(s) = &mut self.session {
            if here && self.timeline.undo(s) {
                self.anim_applied = f32::NAN;
            } else {
                s.undo();
            }
        }
    }

    pub(super) fn redo_any(&mut self) {
        let here = self.timeline_undo_here();
        if let Some(s) = &mut self.session {
            if here && self.timeline.redo(s) {
                self.anim_applied = f32::NAN;
            } else {
                s.redo();
            }
        }
    }

    /// A shortcut on the selected parameter, as its menus would do it.
    pub(super) fn selected_param_action(&mut self, id: &str) {
        let Some(pi) = self.sel_param else { return };
        let Some(s) = &self.session else { return };
        let Some(meta) = s.puppet.model().parameters.get(pi).cloned() else { return };
        let (value, linked) =
            (s.puppet.value(pi), s.combined.iter().any(|&(a, b)| a == pi || b == pi));
        let can_keys = self.edit_target().is_some();
        let cmd = match id {
            "keys-min-max" if can_keys => {
                self.add_keys_on_picked(super::edit_actions::KeysAt::MinMax);
                None
            }
            "keys-min-default-max" if can_keys => {
                self.add_keys_on_picked(super::edit_actions::KeysAt::MinDefaultMax);
                None
            }
            "key-add-single" if can_keys => Some(ParamCmd::AddSingle(pi, value)),
            "key-delete-nearest" if can_keys => {
                self.delete_key_on_selection();
                None
            }
            "extended-interpolation" => Some(ParamCmd::Curve(pi)),
            "param-edit" => Some(ParamCmd::Edit(pi)),
            "param-replicate" => Some(ParamCmd::Replicate(pi)),
            "param-delete" => Some(ParamCmd::Delete(pi)),
            "param-link" => {
                Some(if linked { ParamCmd::Uncombine(pi) } else { ParamCmd::Combine(pi) })
            }
            "param-group" => Some(ParamCmd::GroupSelected(pi)),
            "param-reset" => {
                if let Some(s) = &mut self.session {
                    s.puppet.set_value(pi, meta.default);
                    s.dirty = true;
                }
                None
            }
            "param-select" => Some(ParamCmd::Select(pi)),
            "param-reflect" if can_keys => Some(ParamCmd::Reflect(pi)),
            "param-adjust" if can_keys => Some(ParamCmd::Adjust(pi)),
            "param-change" if can_keys => Some(ParamCmd::Change(pi)),
            _ => None,
        };
        if let Some(c) = cmd {
            self.run_param_cmd(c);
        }
    }

    /// New Animation or New Composition, with the menus' starting values.
    pub(super) fn open_new_anim(&mut self, comp: bool) {
        self.new_anim = Some(if comp {
            AnimNew { name: "comp".into(), fps: 30.0, duration: 5.0, looped: false, comp: true }
        } else {
            AnimNew { name: "idle".into(), fps: 30.0, duration: 3.0, looped: true, comp: false }
        });
    }

    pub(super) fn pick_motion(&mut self) {
        self.pick_async(PickFor::ImportMotion, || {
            rfd::FileDialog::new()
                .add_filter(crate::i18n::tr("Live2D motion"), &["json"])
                .set_title(crate::i18n::tr("Import motion3.json"))
                .pick_files()
                .map(|v| v.into_iter().next())
                .unwrap_or_default()
        });
    }

    /// Import Artwork, or Re-import Artwork over the model's own art.
    pub(super) fn pick_artwork(&mut self, reimport: bool) {
        let exts = self.prefs.art_exts();
        if reimport {
            self.pick_async(PickFor::ReimportPaint, || {
                rfd::FileDialog::new()
                    .add_filter(crate::i18n::tr("Artwork"), exts)
                    .set_title(crate::i18n::tr("Re-import artwork"))
                    .pick_file()
            });
        } else {
            self.pick_async(PickFor::ImportPaint, || {
                rfd::FileDialog::new()
                    .add_filter(crate::i18n::tr("Artwork"), exts)
                    .set_title(crate::i18n::tr("Import artwork into this model"))
                    .pick_file()
            });
        }
    }

    /// Import Image as Layer, or Import Guide Image.
    pub(super) fn pick_image(&mut self, guide: bool) {
        let what = if guide { PickFor::ImportGuideImage } else { PickFor::ImportImage };
        self.pick_async(what, move || {
            rfd::FileDialog::new()
                .add_filter(crate::i18n::tr("Image (PNG, JPEG)"), &["png", "jpg", "jpeg"])
                .set_title(if guide {
                    crate::i18n::tr("Import guide image")
                } else {
                    crate::i18n::tr("Import image as a layer")
                })
                .pick_file()
        });
    }

    /// Export Current Layout, or Import Layout.
    pub(super) fn pick_layout(&mut self, export: bool) {
        if export {
            self.pick_async(PickFor::WorkspaceExport, || {
                rfd::FileDialog::new()
                    .add_filter(crate::i18n::tr("Workspace"), &["json"])
                    .set_file_name("workspace.json")
                    .save_file()
            });
        } else {
            self.pick_async(PickFor::WorkspaceImport, || {
                rfd::FileDialog::new()
                    .add_filter(crate::i18n::tr("Workspace"), &["json"])
                    .pick_file()
            });
        }
    }

    pub(super) fn check_updates(&mut self) {
        self.update.start();
        self.update_win = crate::whats_new::UpdateWindow::default();
        self.prefs.update_dismissed = None;
    }

    /// An action's current shortcut as menu text, from the keybind settings.
    pub(super) fn sc(&self, action: &str) -> String {
        format_shortcut(&self.bound(action))
    }

    /// Ctrl+D: the selection's parent deformer.
    pub(super) fn select_parent(&mut self) {
        let Some(s) = &self.session else { return };
        let m = s.puppet.model();
        let parent = match self.selected {
            Some(Sel::Mesh(mi)) => m.art_meshes.get(mi).and_then(|a| a.parent_deformer),
            Some(Sel::Deformer(d)) => m.deformers.get(d).and_then(|x| x.parent_deformer),
            _ => None,
        };
        if let Some(p) = parent {
            self.selected = Some(Sel::Deformer(p as usize));
            self.multi_sel.clear();
        }
    }

    /// Hide everything but the selection, or show everything again.
    pub(super) fn set_unselected_visible(&mut self, show_all: bool) {
        let keep = self.selection_meshes();
        let Some(s) = &mut self.session else { return };
        for mi in 0..s.puppet.model().art_meshes.len() {
            let on = show_all || keep.contains(&mi);
            if let Some(f) = s.mesh_shown.get_mut(mi) {
                *f = on;
            }
            s.puppet.set_mesh_visible(mi, on);
        }
        s.dirty = true;
        if show_all {
            log::info!("all meshes shown");
        } else {
            log::info!("meshes hidden but the {} selected", keep.len());
        }
    }

    /// What Edit Form > Flip works on: the selected deformers (only the
    /// outermost, one inside another flips with it already; a selected
    /// deformer flips with its pick, never with meshes left picked from
    /// before), else the selected meshes.
    pub(super) fn flip_targets(&self) -> Vec<ayatsuri_core::edit::Target> {
        use ayatsuri_core::edit::Target;
        let defs = match &self.session {
            Some(s) => outermost(s.puppet.model(), &def_group(self.selected, &self.def_pick)),
            None => Vec::new(),
        };
        if defs.is_empty() {
            self.selection_meshes().into_iter().map(Target::ArtMesh).collect()
        } else {
            defs.into_iter().map(Target::Deformer).collect()
        }
    }

    /// Edit Form > Flip Horizontally / Vertically on the selected mesh(es)
    /// or warp: each in place, across its own centre, one undo step.
    pub(super) fn flip_selection(&mut self, horizontal: bool) {
        self.flip_selection_with(horizontal, !horizontal, true, &[]);
    }

    /// The Flip dialog's run: horizontally and/or vertically, each object
    /// `in_place` across its own centre or else across its parent's frame
    /// (Cubism's Invert, which carries a copied eye to the other side),
    /// then the keys on `reflect` turned around on the flipped objects and
    /// everything inside them, one undo step.
    pub(super) fn flip_selection_with(
        &mut self,
        horizontal: bool,
        vertical: bool,
        in_place: bool,
        reflect: &[usize],
    ) {
        let targets = self.flip_targets();
        let Some(s) = &mut self.session else { return };
        let mut n = 0;
        let mut reflected = 0;
        let flip = if in_place {
            ayatsuri_core::edit::flip_object_in_place
        } else {
            ayatsuri_core::edit::flip_object
        };
        s.edit(|m| {
            for &t in &targets {
                let mut did = false;
                if horizontal {
                    did |= flip(m, t, true);
                }
                if vertical {
                    did |= flip(m, t, false);
                }
                if did {
                    n += 1;
                    for &p in reflect {
                        reflected += ayatsuri_core::edit::reflect_keys_under(m, t, p);
                    }
                }
            }
            n > 0
        });
        if n == 0 {
            log::warn!("flip works on meshes and deformers");
        } else {
            let how = match (horizontal, vertical) {
                (true, true) => "both ways",
                (true, false) => "horizontally",
                _ => "vertically",
            };
            log::info!("flipped {n} object(s) {how}, keys reflected on {reflected}");
        }
    }

    /// The Flip dialog, offering the parameters the flip targets (and what
    /// is inside them) are keyed on.
    pub(super) fn open_flip_dialog(&mut self, horizontal: bool) {
        use ayatsuri_core::edit::Target;
        let targets = self.flip_targets();
        let Some(s) = &self.session else { return };
        let m = s.puppet.model();
        let mut params: Vec<usize> = Vec::new();
        let mut note = |b: &ayatsuri_format::model::Binding| {
            for a in &b.axes {
                let p = a.parameter as usize;
                if !params.contains(&p) {
                    params.push(p);
                }
            }
        };
        for &t in &targets {
            match t {
                Target::ArtMesh(i) => {
                    if let Some(a) = m.art_meshes.get(i) {
                        note(&a.binding);
                    }
                }
                Target::Deformer(d) => {
                    for x in m.deformers.iter().filter(|x| {
                        x.parent_deformer
                            .is_some_and(|p| ayatsuri_core::edit::deformer_under(m, p as usize, d))
                    }) {
                        note(&x.binding);
                    }
                    if let Some(x) = m.deformers.get(d) {
                        note(&x.binding);
                    }
                    for a in m.art_meshes.iter().filter(|a| {
                        a.parent_deformer
                            .is_some_and(|p| ayatsuri_core::edit::deformer_under(m, p as usize, d))
                    }) {
                        note(&a.binding);
                    }
                }
                Target::Part(_) => {}
            }
        }
        params.sort_unstable();
        self.pmenu.flip = Some(param_menu::FlipDlg::new(horizontal, params));
    }

    /// Flip from a mesh row's menu: the pick it is in, or the mesh alone.
    pub(super) fn flip_mesh_row(&mut self, mi: usize, horizontal: bool) {
        let pick = self.mesh_pick_with(mi);
        if pick.len() < 2 {
            self.multi_sel = vec![mi];
        }
        self.selected = Some(Sel::Mesh(mi));
        self.def_pick.clear();
        self.flip_selection(horizontal);
    }

    /// Flip only the selected warps (the whole pick), each across its own
    /// centre, while what they hold stays where it is.
    pub(super) fn flip_warps_only(&mut self, horizontal: bool) {
        let defs = def_group(self.selected, &self.def_pick);
        let Some(s) = &mut self.session else { return };
        let values: Vec<f32> =
            (0..s.puppet.model().parameters.len()).map(|i| s.puppet.value(i)).collect();
        let plan: Vec<(usize, usize)> = defs
            .into_iter()
            .filter(|&d| {
                matches!(
                    s.puppet.model().deformers.get(d).map(|x| &x.kind),
                    Some(DeformerKind::Warp(_))
                )
            })
            .filter_map(|d| {
                let t = ayatsuri_core::edit::Target::Deformer(d);
                Some((d, ayatsuri_core::keyform::keyform_at(s.puppet.model(), t, &values)?))
            })
            .collect();
        if plan.is_empty() {
            log::warn!("select a warp deformer, with the parameters on a key, to flip it alone");
            return;
        }
        let n = plan.len();
        if s.edit(|m| {
            let mut any = false;
            for &(d, k) in &plan {
                any |= ayatsuri_core::edit::flip_warp_keep_children(m, d, k, horizontal);
            }
            any
        }) {
            log::info!(
                "flipped {n} warp(s) alone {}",
                if horizontal { "horizontally" } else { "vertically" }
            );
        }
    }

    /// Ctrl+2: lock or unlock the selection.
    /// Window > Timelapse: the open model's steps, once it has a file.
    pub(super) fn open_timelapse(&mut self) {
        let Some(s) = &self.session else { return };
        let Some(path) = s.aom_path.clone() else {
            log::info!(
                "save the model first: its timelapse is kept and written with the first save"
            );
            return;
        };
        match crate::timelapse::View::open(&path) {
            Ok(v) => self.timelapse_view = Some(v),
            Err(e) => log::warn!("timelapse: {e}"),
        }
    }

    /// The deformer's own meshes as the selection.
    pub(super) fn select_children(&mut self, d: usize) {
        let Some(s) = &self.session else { return };
        self.multi_sel = s
            .puppet
            .model()
            .art_meshes
            .iter()
            .enumerate()
            .filter(|(mi, m)| m.parent_deformer == Some(d as u32) && mesh_pickable(s, *mi))
            .map(|(mi, _)| mi)
            .collect();
        self.selected = self.multi_sel.last().copied().map(Sel::Mesh);
    }

    /// Delete a deformer with everything under it, deformers and meshes,
    /// as one undo step.
    pub(super) fn delete_deformer_with_content(&mut self, d: usize) {
        let Some(s) = &mut self.session else { return };
        let model = s.puppet.model();
        let mut under = vec![d];
        let mut grew = true;
        while grew {
            grew = false;
            for (i, def) in model.deformers.iter().enumerate() {
                if let Some(p) = def.parent_deformer
                    && under.contains(&(p as usize))
                    && !under.contains(&i)
                {
                    under.push(i);
                    grew = true;
                }
            }
        }
        let meshes: Vec<usize> = model
            .art_meshes
            .iter()
            .enumerate()
            .filter(|(_, m)| m.parent_deformer.is_some_and(|p| under.contains(&(p as usize))))
            .map(|(mi, _)| mi)
            .collect();
        let ids: Vec<String> = under
            .iter()
            .rev()
            .filter_map(|&i| model.deformers.get(i).map(|x| x.id.clone()))
            .collect();
        let (nd, nm) = (ids.len(), meshes.len());
        if s.edit(|m| {
            let mut any = ayatsuri_core::edit::delete_art_meshes(m, &meshes);
            for id in &ids {
                if let Some(i) = m.deformers.iter().position(|x| &x.id == id) {
                    any |= ayatsuri_core::edit::delete_deformer(m, i);
                }
            }
            any
        }) {
            self.selected = None;
            self.multi_sel.clear();
            self.def_locked.clear();
            self.def_collapsed.clear();
            log::info!("deleted {nd} deformer(s) and {nm} mesh(es) under them");
        }
    }

    /// Copy Form: the selected mesh's or warp's shape as it stands now.
    pub(super) fn copy_form(&mut self) {
        let Some(s) = &self.session else { return };
        self.form_clip = match self.selected {
            Some(Sel::Mesh(mi)) => s.puppet.mesh_local_positions(mi).map(|l| (1, l)),
            Some(Sel::Deformer(d)) => s.puppet.warp_local_grid(d).map(|l| (2, l)),
            _ => None,
        };
        self.form_clip_full = self.edit_target().and_then(|(target, _)| {
            let s = self.session.as_ref()?;
            let values: Vec<f32> =
                (0..s.puppet.model().parameters.len()).map(|i| s.puppet.value(i)).collect();
            let k = ayatsuri_core::keyform::keyform_at(s.puppet.model(), target, &values)?;
            let mut m = s.puppet.model().clone();
            ayatsuri_core::keyform::copy_form(&mut m, target, k)
        });
        if let Some((_, l)) = &self.form_clip {
            log::info!("form copied ({} points)", l.len() / 2);
        }
    }

    /// Copy Form, Paste Form (plain or mirrored) or Flip Key at a key of
    /// `param` (and `other`'s key on a 2D pad) instead of where the slider
    /// sits: the parameters step onto the key for it and come back after,
    /// so the view does not move.
    pub(super) fn form_at(
        &mut self,
        param: usize,
        key: f32,
        other: Option<(usize, f32)>,
        op: param_menu::FormOp,
    ) {
        let at: Vec<(usize, f32)> = std::iter::once((param, key)).chain(other).collect();
        let Some(s) = &mut self.session else { return };
        let before: Vec<(usize, f32)> = at.iter().map(|&(p, _)| (p, s.puppet.value(p))).collect();
        for &(p, k) in &at {
            s.puppet.set_value(p, k);
        }
        match op {
            param_menu::FormOp::Copy => self.copy_form(),
            param_menu::FormOp::Paste => self.paste_form(),
            param_menu::FormOp::PasteMirrored(h) => self.paste_form_mirrored(Some(h)),
            param_menu::FormOp::Flip(h) => self.flip_key(h),
        }
        if let Some(s) = &mut self.session {
            for (p, v) in before {
                s.puppet.set_value(p, v);
            }
        }
    }

    /// Paste Form: the copied shape into the keyform the parameters sit on,
    /// for an object with the same number of points.
    pub(super) fn paste_form(&mut self) {
        self.paste_form_mirrored(None);
    }

    /// Paste Form, mirrored when `mirror` says so (horizontally on true,
    /// vertically on false): the copied shape comes across mirrored and set
    /// where the key's shape is, each point taking the copied point that
    /// mirrors onto it, so a left eye's key pastes onto the right eye
    /// without turning its art over. One undo step.
    pub(super) fn paste_form_mirrored(&mut self, mirror: Option<bool>) {
        let (Some(s), Some((kind, from))) = (&mut self.session, &self.form_clip) else { return };
        let (target, now) = match (self.selected, kind) {
            (Some(Sel::Mesh(mi)), 1) => {
                (ayatsuri_core::edit::Target::ArtMesh(mi), s.puppet.mesh_local_positions(mi))
            }
            (Some(Sel::Deformer(d)), 2) => {
                (ayatsuri_core::edit::Target::Deformer(d), s.puppet.warp_local_grid(d))
            }
            _ => {
                log::warn!("paste form: select an object of the kind the form came from");
                return;
            }
        };
        let Some(now) = now.filter(|n| n.len() == from.len()) else {
            log::warn!("paste form: the object has a different number of points");
            return;
        };
        let values: Vec<f32> =
            (0..s.puppet.model().parameters.len()).map(|i| s.puppet.value(i)).collect();
        let Some(k) = ayatsuri_core::keyform::keyform_at(s.puppet.model(), target, &values) else {
            log::warn!("the parameters are between keys: move them onto a key to paste a form");
            return;
        };
        let grid = match target {
            ayatsuri_core::edit::Target::Deformer(d) => {
                s.puppet.warp_grid(d).map(|(_, rows, cols)| (rows, cols))
            }
            _ => None,
        };
        let from = match mirror {
            Some(h) => {
                let Some(m) = ayatsuri_core::keyform::mirrored_form(from, &now, h, grid) else {
                    return;
                };
                m
            }
            None => from.clone(),
        };
        let moves: Vec<(usize, f32, f32)> = from
            .chunks(2)
            .zip(now.chunks(2))
            .enumerate()
            .filter_map(|(i, (a, b))| match (a, b) {
                ([ax, ay], [bx, by]) => Some((i, ax - bx, ay - by)),
                _ => None,
            })
            .collect();
        if s.edit(|m| match target {
            ayatsuri_core::edit::Target::ArtMesh(mi) => {
                ayatsuri_core::edit::move_vertices_in(m, mi, Some(k), &moves)
            }
            ayatsuri_core::edit::Target::Deformer(d) => {
                ayatsuri_core::edit::move_warp_points(m, d, Some(k), &moves)
            }
            _ => false,
        }) {
            match mirror {
                Some(true) => log::info!("form pasted mirrored horizontally into keyform {k}"),
                Some(false) => log::info!("form pasted mirrored vertically into keyform {k}"),
                None => log::info!("form pasted into keyform {k}"),
            }
        }
    }

    /// Flip Key: mirror only the keyform the parameters sit on, of the
    /// selected mesh, warp, rotation deformer or bone, across the object's
    /// own centre (a rotation turns the other way there), horizontally on
    /// true. The other keys stay as they are. One undo step.
    pub(super) fn flip_key(&mut self, horizontal: bool) {
        let Some((target, _)) = self.edit_target() else {
            log::warn!("flip key: select a mesh or deformer");
            return;
        };
        let Some(s) = &mut self.session else { return };
        let values: Vec<f32> =
            (0..s.puppet.model().parameters.len()).map(|i| s.puppet.value(i)).collect();
        let Some(k) = ayatsuri_core::keyform::keyform_at(s.puppet.model(), target, &values) else {
            log::warn!("the parameters are between keys: move them onto a key to flip it");
            return;
        };
        if s.edit(|m| ayatsuri_core::edit::flip_keyform(m, target, k, horizontal)) {
            let how = if horizontal { "horizontally" } else { "vertically" };
            log::info!("keyform {k} flipped {how}");
        } else {
            log::warn!("flip key works on meshes, warps, rotation deformers and bones");
        }
    }

    /// Timeline keys: first/last frame, a frame back or on, the previous or
    /// next key of any curve, play/pause.
    pub(super) fn timeline_key(&mut self, id: &str) {
        let Some(s) = &self.session else { return };
        // in a composition the layers' ends stand in for keys
        let (fps, duration, mut keys): (f32, f32, Vec<f32>) =
            if let Some(c) = s.current_comp.and_then(|i| s.compositions.get(i)) {
                let ends = c
                    .layers
                    .iter()
                    .flat_map(|l| [l.start, ayatsuri_core::comp::layer_end(l)])
                    .collect();
                (c.fps, c.duration, ends)
            } else if let Some(anim) = s.current_anim.and_then(|i| s.animations.get(i)) {
                let ks = anim.curves.iter().flat_map(|c| c.keys.iter().map(|k| k.time)).collect();
                (anim.fps, anim.duration, ks)
            } else {
                return;
            };
        let frame = 1.0 / fps.max(1.0);
        let t = self.anim_time;
        keys.sort_by(f32::total_cmp);
        self.anim_time = match id {
            "anim-first" => 0.0,
            "anim-last" => duration,
            "anim-prev-frame" => (t - frame).max(0.0),
            "anim-next-frame" => (t + frame).min(duration),
            "anim-prev-key" => keys.iter().rev().copied().find(|k| *k < t - 1e-4).unwrap_or(t),
            "anim-next-key" => keys.iter().copied().find(|k| *k > t + 1e-4).unwrap_or(t),
            _ => t,
        };
        if id == "anim-play" {
            self.anim_playing = !self.anim_playing;
        }
    }

    pub(super) fn toggle_selected_lock(&mut self) {
        let meshes = self.selection_meshes();
        let all_locked = !meshes.is_empty() && meshes.iter().all(|m| self.mesh_locked.contains(m));
        for mi in meshes {
            if all_locked {
                self.mesh_locked.remove(&mi);
            } else {
                self.mesh_locked.insert(mi);
            }
        }
        let defs = def_group(self.selected, &self.def_pick);
        let all = !defs.is_empty() && defs.iter().all(|d| self.def_locked.contains(d));
        for d in defs {
            if all {
                self.def_locked.remove(&d);
            } else {
                self.def_locked.insert(d);
            }
        }
        log::info!("{} locked mesh(es)", self.mesh_locked.len());
    }

    pub(super) fn toggle_selected_visibility(&mut self) {
        let meshes = self.selection_meshes();
        let defs = def_group(self.selected, &self.def_pick);
        if let Some(s) = &mut self.session {
            for d in defs {
                if let Some(f) = s.deformer_shown.get_mut(d) {
                    *f = !*f;
                    s.puppet.set_deformer_visible(d, *f);
                    s.dirty = true;
                }
            }
            log::info!("visibility toggled on {} mesh(es)", meshes.len());
            for mi in meshes {
                if let Some(f) = s.mesh_shown.get_mut(mi) {
                    *f = !*f;
                    s.puppet.set_mesh_visible(mi, *f);
                }
            }
        }
    }

    /// Render the current pose to a PNG at canvas resolution.
    /// File > Export Model: the window on the tab asked for, settings kept
    /// from the last time it was open.
    pub(crate) fn open_export(&mut self, tab: usize) {
        let Some(s) = &self.session else { return };
        let mut dlg = self.export_dlg.take().unwrap_or_else(|| ExportDlg {
            name: s.name.clone(),
            version: ayatsuri_import::ExportVersion::default_index(),
            physics: true,
            motions: true,
            expressions: true,
            tab: 0,
            image_width: s.puppet.model().canvas.width.max(1.0) as u32,
            jpeg: false,
            transparent: true,
            texture_size: None,
            warnings: None,
            cmo3_editor: ayatsuri_import::Cmo3Editor::default(),
        });
        dlg.tab = tab;
        dlg.warnings = None;
        self.export_dlg = Some(dlg);
    }

    /// The Image tab's Export: pick the file, then render at the size asked for.
    pub(crate) fn export_image(&mut self, width: u32, jpeg: bool, transparent: bool) {
        let Some(s) = &self.session else { return };
        let (ext, label) = if jpeg { ("jpg", "JPEG image") } else { ("png", "PNG image") };
        let file = format!("{}.{ext}", s.name);
        let start = self.prefs.export_folder.clone().filter(|d| d.is_dir());
        self.pick_async(PickFor::ExportImage(width, jpeg, transparent), move || {
            let mut d = rfd::FileDialog::new().add_filter(crate::i18n::tr(label), &[ext]);
            if let Some(s) = start {
                d = d.set_directory(s);
            }
            d.set_file_name(file).save_file()
        });
    }

    pub(super) fn export_image_to(
        &mut self,
        path: PathBuf,
        width: u32,
        jpeg: bool,
        transparent: bool,
    ) {
        if let Some(dir) = path.parent() {
            self.prefs.export_folder = Some(dir.to_path_buf());
            self.prefs.save();
        }
        let Some(s) = &self.session else { return };
        let mut tex = Vec::new();
        for png in &s.texture_pngs {
            match image::load_from_memory(png) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    tex.push(ayatsuri_render::TexData {
                        width: rgba.width(),
                        height: rgba.height(),
                        rgba: rgba.into_raw(),
                    });
                }
                Err(e) => {
                    log::error!("image export: texture decode failed: {e}");
                    tex.push(ayatsuri_render::TexData { width: 1, height: 1, rgba: vec![255; 4] });
                }
            }
        }
        let width = (width.clamp(16, 16384)) as usize;
        let (w, h, mut rgba) = crate::thumb::render(&s.puppet, &tex, width);
        // JPEG has no alpha, and an opaque PNG was asked for: over white
        if jpeg || !transparent {
            for px in rgba.as_chunks_mut::<4>().0 {
                let a = px[3] as u32;
                for c in px.iter_mut().take(3) {
                    *c = ((*c as u32 * a + 255 * (255 - a)) / 255) as u8;
                }
                px[3] = 255;
            }
        }
        let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) else {
            log::error!("image export: buffer size mismatch");
            return;
        };
        let result = if jpeg {
            image::DynamicImage::ImageRgba8(img)
                .to_rgb8()
                .save_with_format(&path, image::ImageFormat::Jpeg)
        } else {
            img.save(&path)
        };
        match result {
            Ok(()) => log::info!("image exported to {}", path.display()),
            Err(e) => log::error!("image export: {e}"),
        }
    }
}
