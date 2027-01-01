// The top-level frame: menu bar, docks, overlays and the floating windows that live on the frame.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    /// Closing with unsaved work stops at a dialog first. Runs from the
    /// app's logic hook, not `ui`: a window that is minimized or hidden
    /// behind another (closed from the taskbar) gets no `ui` pass, and
    /// the close would go through unasked.
    pub fn guard_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.force_close
            && self.session.as_ref().is_some_and(|s| s.modified)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // bring the window back so the dialog can be seen
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
            self.confirm_close = Some(1);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        self.limit_frame();
        // the real time since the last frame; after a pause (the editor was
        // asleep) one ordinary frame, so play and physics pick up smoothly
        let now = std::time::Instant::now();
        let gap = self.frame_at.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        self.frame_dt = if gap > 0.0 && gap <= 0.1 { gap } else { 1.0 / 60.0 };
        self.frame_at = Some(now);
        self.count_work(ui.ctx(), now);
        self.random_pose_step(ui.ctx());
        // where undo stood when this frame began, for the crash rollback
        self.frame_undo_depth = self.session.as_ref().map_or(0, |s| s.undo_depth());
        // overlay colours: saved choices, else the theme, so mesh lines follow
        // a primary colour changed in Settings
        self.disp = tool_details::DisplayOpts::from_prefs(&self.prefs.overlay);
        // the edit level decides how warps are edited, as in Cubism: level 1
        // division points only, 2 the Bezier control points, 3 a 1x1 Bezier
        // on the outer frame
        self.warp_bezier = self.edit_level >= 2;
        self.update_presence();
        if !self.prefs.extras_on() {
            // a layout saved with extras on may still hold their palettes
            for p in [PanelKind::Templates, PanelKind::Mixer, PanelKind::Bones] {
                if self.layout.contains(p) {
                    self.layout.close(p);
                }
            }
            self.timeline.templates = false;
        }
        self.poll_background(&ui.ctx().clone());
        self.loading_overlay(ui);
        self.export_overlay(ui);
        // apps driving parameters through the API go first, so what they
        // hold is kept off physics below
        self.api_frame(&ui.ctx().clone());
        // whatever slider was held last frame is kept off physics this frame,
        // so a physics-driven parameter can be dragged by hand
        // and so is whatever the scene on show baked from physics: its keys
        // drive it, not the live pendulums
        if let Some(s) = &mut self.session {
            let mut held = std::mem::take(&mut s.params_held);
            if self.workspace == Workspace::Animation {
                for id in s.physics_baked() {
                    if let Some(pi) = s.puppet.model().parameters.iter().position(|p| p.id == id)
                        && !held.contains(&pi)
                    {
                        held.push(pi);
                    }
                }
            }
            s.puppet.hold_physics_params(&held);
        }
        if !self.startup_done {
            self.startup_done = true;
            if self.prefs.start_fullscreen {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
            // developer hook for screenshots: AYATSURI_SHOW_SETTINGS=1 (page)
            if let Some(page) = std::env::var_os("AYATSURI_SHOW_SETTINGS") {
                self.show_settings = true;
                self.settings_tab = page.to_string_lossy().parse().unwrap_or(0);
            }
            // developer hook for screenshots: AYATSURI_SHOW_DIALOG=new
            match std::env::var("AYATSURI_SHOW_DIALOG").as_deref() {
                Ok("new") => self.new_model = Some(ModelNew::default()),
                Ok("api") => self.show_api_window = true,
                _ => {}
            }
            // developer hook for screenshots: AYATSURI_SHOW_ABOUT=credits
            if let Some(tab) = std::env::var_os("AYATSURI_SHOW_ABOUT") {
                self.show_about = true;
                self.about.open_tab(&tab.to_string_lossy());
            }
        }
        // developer hook for testing deformer drags: AYATSURI_DEV_DEFORMER=<i>
        // selects that deformer once a model is loaded
        if let Some(s) = &self.session
            && !self.dev_def_done
            && let Some(di) =
                std::env::var("AYATSURI_DEV_DEFORMER").ok().and_then(|v| v.parse::<usize>().ok())
            && di < s.puppet.model().deformers.len()
        {
            self.dev_def_done = true;
            self.selected = Some(Sel::Deformer(di));
        }
        // developer hook for testing Mesh Edit: AYATSURI_DEV_MESHEDIT=<mesh>
        // opens that mesh in Mesh Edit once a model is loaded
        if let Some(s) = &self.session
            && !self.dev_mesh_done
            && let Some(mi) =
                std::env::var("AYATSURI_DEV_MESHEDIT").ok().and_then(|v| v.parse::<usize>().ok())
            && mi < s.puppet.model().art_meshes.len()
        {
            self.dev_mesh_done = true;
            self.selected = Some(Sel::Mesh(mi));
            self.mesh_edit = Some(mi);
            self.mesh_snapshot = Some(s.puppet.model().clone());
        }
        // developer hook for screenshots: AYATSURI_SHOW_PHYSICS=1 opens the
        // physics page once, as soon as a model is loaded
        if !self.dev_physics_done
            && self.session.is_some()
            && std::env::var_os("AYATSURI_SHOW_PHYSICS").is_some()
        {
            self.dev_physics_done = true;
            self.show_physics = true;
        }
        // a crash caught outside this frame (the GPU callback) surfaces here
        if logging::has_crash() {
            self.on_crash();
        }
        self.crash_window(ui);
        self.recovery_window(ui);
        self.api_prompt_window(&ui.ctx().clone());
        self.api_window(ui);
        self.def_rename_window(&ui.ctx().clone());
        self.bone_folder_window(&ui.ctx().clone());
        if std::mem::take(&mut self.stroke_confirm) {
            self.apply_stroke_mesh();
        }
        if self.mesh_edit.is_some() {
            self.mesh_edit_was = self.mesh_edit;
        } else if self.mesh_edit_was.take().is_some() && self.prefs.atlas_repack_auto {
            self.repack_if_outgrown(&ui.ctx().clone());
        }
        self.def_division_window(&ui.ctx().clone());
        self.pc_windows(&ui.ctx().clone());
        self.whats_new_window(&ui.ctx().clone());
        self.temp_deform_error_window(&ui.ctx().clone());
        self.notice_area(&ui.ctx().clone());
        self.blend_edit_label(&ui.ctx().clone());
        self.update_window(&ui.ctx().clone());
        // render-time crashes skip the rescue save, so unsaved work also
        // goes to an autosave file every couple of minutes
        if self.last_autosave.elapsed().as_secs() >= 120 {
            self.last_autosave = std::time::Instant::now();
            if let Some(s) = &self.session
                && s.modified
            {
                s.autosave();
            }
        }
        // follow the desktop's light/dark switch while asked to
        if self.prefs.follow_system
            && let Some(sys) = ui.ctx().system_theme()
        {
            let want = sys == egui::Theme::Dark;
            if want != theme::is_dark() {
                theme::set_dark(&ui.ctx().clone(), want);
            }
        }
        if !self.theme_applied {
            let ctx = ui.ctx().clone();
            if let Some(c) = self.prefs.accent_color() {
                theme::set_accent(&ctx, Some(c));
            }
            theme::set_look(&ctx, self.prefs.look());
            theme::set_dark(&ctx, self.prefs.dark.unwrap_or(true));
            if let Some(z) = self.prefs.ui_scale {
                ctx.set_zoom_factor(z.clamp(0.5, 3.0));
            }
            if let Some(level) = self.prefs.log_level.as_deref() {
                logging::set_level(logging::level_from_str(level));
            }
            self.theme_applied = true;
        }
        if let Some(path) = self.pending_import.take() {
            self.import(&ui.ctx().clone(), path);
        }
        // one-line debug logs for every state change, so the Log panel can
        // tell the whole story when something misbehaves
        if self.selected != self.logged_sel {
            if let Some(s) = &self.session {
                let m = s.puppet.model();
                let what = match self.selected {
                    Some(Sel::Mesh(i)) => format!("mesh {i} ({})", s.mesh_name(i)),
                    Some(Sel::Deformer(i)) => format!(
                        "deformer {i} ({})",
                        m.deformers.get(i).map(|d| d.id.as_str()).unwrap_or("?")
                    ),
                    Some(Sel::Part(i)) => format!(
                        "part {i} ({})",
                        m.parts.get(i).map(|p| p.id.as_str()).unwrap_or("?")
                    ),
                    Some(Sel::Parameter(i)) => format!(
                        "parameter {i} ({})",
                        m.parameters.get(i).map(|p| p.id.as_str()).unwrap_or("?")
                    ),
                    None => "nothing".into(),
                };
                log::debug!("selection: {what}");
            }
            if self.tool != Tool::Glue {
                self.selected_glue = None;
            }
            self.logged_sel = self.selected;
        }
        if self.sel_param != self.logged_param {
            if let (Some(s), Some(pi)) = (&self.session, self.sel_param) {
                log::debug!(
                    "parameter row selected: {pi} ({})",
                    s.puppet.model().parameters.get(pi).map(|p| p.id.as_str()).unwrap_or("?")
                );
            }
            self.logged_param = self.sel_param;
        }
        self.log_state_changes();
        if self.tool != self.logged_tool {
            log::info!("tool: {}", self.tool.label());
            self.logged_tool = self.tool;
        }

        // the title carries the unsaved marker, like every other editor
        {
            let title = match &self.session {
                Some(s) if s.modified => format!("Ayatsuri2D · {} *", s.name),
                Some(s) => format!("Ayatsuri2D · {}", s.name),
                None => "Ayatsuri2D".into(),
            };
            if title != self.sent_title {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
                self.sent_title = title;
            }
        }
        self.drop_stale_selection();
        if let Some(c) = self.canvas_cmd.take() {
            self.run_canvas_cmd(&ui.ctx().clone(), c);
        }
        self.pen.read(ui.ctx());
        crate::pen::apply_click_options(ui.ctx(), self.prefs.pen_mode);
        // shortcuts: the more modifiers a binding has, the earlier it gets a
        // look, so Ctrl+Shift+Z is taken before Ctrl+Z and Ctrl+1 before 1.
        // While a text field has the keyboard only Save gets through: a
        // capital letter is Shift+key and Ctrl+Z or Ctrl+C belong to the
        // field, so any other binding would fire while typing a name. With
        // a dialog open, keys with no Ctrl or Alt (tool picks) stay quiet.
        // Everything waits while Settings is capturing a new binding.
        if self.rebind.is_none() {
            let typing = ui.ctx().egui_wants_keyboard_input();
            let dialog = crate::windows::dialog_shown_lately(ui.ctx());
            let weight = |m: egui::Modifiers| {
                usize::from(m.command || m.ctrl) + usize::from(m.shift) + usize::from(m.alt)
            };
            let mut fired: Vec<&'static str> = Vec::new();
            let mut bound: Vec<(&'static str, egui::KeyboardShortcut)> =
                KEY_ACTIONS.iter().map(|a| (a.1, self.bound(a.1))).collect();
            // with the Timeline focused its actions go first, so B keys the
            // work area there and picks the brush tool anywhere else
            let anim_first = self.workspace == Workspace::Animation && self.timeline.focused;
            bound.sort_by_key(|(id, sc)| {
                (std::cmp::Reverse(weight(sc.modifiers)), !(anim_first && id.starts_with("anim-")))
            });
            for (id, sc) in bound {
                if typing && !shortcut_while_typing(id) {
                    continue;
                }
                if dialog && !(sc.modifiers.command || sc.modifiers.ctrl || sc.modifiers.alt) {
                    continue;
                }
                // S keys the parameter in Animation; Solo is a modeling view
                if matches!(id, "solo" | "highlight-children")
                    && self.workspace == Workspace::Animation
                {
                    continue;
                }
                // a held key repeats its press; actions that add something
                // (guide lines) take the first press only, or holding V
                // lays down a guide on every repeat
                let fresh = !fires_once(id)
                    || ui.ctx().input(|i| {
                        i.events.iter().any(|e| {
                            matches!(e, egui::Event::Key { key, pressed: true, repeat: false, .. }
                                if *key == sc.logical_key)
                        })
                    });
                if ui.ctx().input_mut(|i| i.consume_shortcut(&sc)) && fresh {
                    fired.push(id);
                }
            }
            // a tap on Space plays or pauses, as in After Effects; held with
            // a drag it pans the view instead, so the tap counts on release
            let (space_up, any_down) =
                ui.ctx().input(|i| (i.key_released(egui::Key::Space), i.pointer.any_down()));
            if space_up {
                if !self.space_dragged
                    && !any_down
                    && !typing
                    && self.workspace == Workspace::Animation
                {
                    fired.push("anim-play");
                }
                self.space_dragged = false;
            }
            for id in fired {
                log::debug!("shortcut: {id}");
                self.run_key_action(&ui.ctx().clone(), id);
            }
        }
        self.update.poll();
        if let Some(dragged) = self.brush_tap {
            let (down, moved) =
                ui.ctx().input(|i| (i.key_down(egui::Key::B), i.pointer.is_decidedly_dragging()));
            if down {
                self.brush_tap = Some(dragged || moved);
            } else {
                self.brush_tap = None;
                if !dragged && matches!(self.tool, Tool::DeformBrush | Tool::Glue) {
                    self.tool = Tool::BrushSelect;
                }
            }
        }
        if let Some((dragged, at)) = self.guide_tap {
            let (down, moved) =
                ui.ctx().input(|i| (i.key_down(egui::Key::V), i.pointer.is_decidedly_dragging()));
            if down {
                self.guide_tap = Some((dragged || moved, at));
            } else {
                self.guide_tap = None;
                if !dragged && let Some(p) = at {
                    self.pending_guide = Some(GuideCmd::Mouse(Some(true), p));
                }
            }
        }
        if self.update.checking() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        let timeline_has_keys = self.workspace == Workspace::Animation && self.timeline.focused;
        // a press anywhere ends the parameter list's hold on Delete; a
        // click on a parameter takes it again when it is released
        if ui.ctx().input(|i| i.pointer.primary_pressed()) {
            self.param_focus = false;
        }
        // Delete takes the picked parameter controllers first
        if self.workspace == Workspace::Animation
            && !self.pc.selected.is_empty()
            && !timeline_has_keys
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.ctx().input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
            })
        {
            let ids = self.pc.selected.clone();
            self.pc_run(param_ctrl::PcCmd::Delete(ids));
        }
        if let Some(gi) = self.selected_glue
            && self.mesh_edit.is_none()
            && !timeline_has_keys
            && !ui.ctx().egui_wants_keyboard_input()
            && ui
                .ctx()
                .input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
            && let Some(s) = &mut self.session
            && s.edit(|m| ayatsuri_core::edit::unbind_glue(m, gi))
        {
            log::info!("glue {gi} deleted");
            self.selected_glue = None;
        } else if self.selected_glue.is_none()
            && self.mesh_edit.is_none()
            && !timeline_has_keys
            && self.tool == Tool::Arrow
            && self.pts.picked.is_empty()
            && !ui.ctx().egui_wants_keyboard_input()
            && !self.param_focus
            && let Some(Sel::Mesh(mi)) = self.selected
            && ui.ctx().input(|i| i.key_pressed(egui::Key::Delete) && !i.modifiers.command)
        {
            let meshes = self.mesh_pick_with(mi);
            self.delete_meshes(meshes);
        } else if self.selected_glue.is_none()
            && self.mesh_edit.is_none()
            && !timeline_has_keys
            && self.tool == Tool::Arrow
            && !ui.ctx().egui_wants_keyboard_input()
            && !self.param_focus
            && let Some(Sel::Part(p)) = self.selected
            && ui.ctx().input(|i| {
                (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
                    && !i.modifiers.command
            })
        {
            let parts = if self.part_pick.contains(&p) { self.part_pick.clone() } else { vec![p] };
            self.delete_parts(parts, false);
        }
        // in the Animation workspace Ctrl+C and Ctrl+V carry the picked
        // parameter controllers between scenes; art meshes come after
        if self.workspace == Workspace::Animation
            && self.mesh_edit.is_none()
            && !timeline_has_keys
            && !ui.ctx().egui_wants_keyboard_input()
        {
            let (copy, paste) = ui.ctx().input(|i| {
                let plain = i.modifiers.command && !i.modifiers.shift && !i.modifiers.alt;
                let copy = plain
                    && (i.key_pressed(egui::Key::C)
                        || i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
                // copied art meshes on the clipboard win; any other paste
                // (or Ctrl+V on an empty clipboard) is the controllers'
                let pasted = i.events.iter().find_map(|e| match e {
                    egui::Event::Paste(t) => {
                        Some(crate::mesh_clip::ClipFile::from_text(t).is_none())
                    }
                    _ => None,
                });
                let paste = pasted.unwrap_or(plain && i.key_pressed(egui::Key::V));
                (copy, paste)
            });
            if copy && !self.pc.selected.is_empty() {
                self.pc_run(param_ctrl::PcCmd::Copy);
                ui.ctx().input_mut(|i| {
                    i.events.retain(|e| !matches!(e, egui::Event::Copy));
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::C);
                });
            } else if paste && self.pc.has_clip() {
                self.pc_run(param_ctrl::PcCmd::Paste);
            }
        }
        // Cut, Copy and Paste for whole art meshes; Mesh Edit has its own,
        // for points. Ctrl+Shift+C stays Copy Form.
        if self.mesh_edit.is_none() && !timeline_has_keys && !ui.ctx().egui_wants_keyboard_input() {
            let keys = ui.ctx().input(|i| {
                let plain = i.modifiers.command && !i.modifiers.shift && !i.modifiers.alt;
                let ev = |f: fn(&egui::Event) -> bool| plain && i.events.iter().any(f);
                if ev(|e| matches!(e, egui::Event::Cut)) || (plain && i.key_pressed(egui::Key::X)) {
                    Some(ClipCmd::Cut)
                } else if ev(|e| matches!(e, egui::Event::Copy))
                    || (plain && i.key_pressed(egui::Key::C))
                {
                    Some(ClipCmd::Copy)
                } else {
                    None
                }
            });
            // egui turns Ctrl+V into the clipboard's text, so a paste is
            // ours when the text is (from this project or another)
            let pasted = ui.ctx().input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Paste(t) => crate::mesh_clip::ClipFile::from_text(t),
                    _ => None,
                })
            });
            let ctx = ui.ctx().clone();
            match self.mesh_clip_cmd.take().or(keys) {
                Some(ClipCmd::Cut) => self.copy_meshes(&ctx, true),
                Some(ClipCmd::Copy) => self.copy_meshes(&ctx, false),
                Some(ClipCmd::Paste) => {
                    if let Some(clip) = self.mesh_clip.clone() {
                        self.paste_meshes(&ctx, &clip);
                    }
                }
                Some(ClipCmd::PasteAlone) => {
                    if let Some(clip) = self.mesh_clip.as_ref().and_then(|c| c.deformers_alone()) {
                        self.paste_meshes(&ctx, &clip);
                    }
                }
                None => {
                    if let Some(clip) = pasted {
                        self.paste_meshes(&ctx, &clip);
                    }
                }
            }
        }

        let dropped: Vec<PathBuf> = ui
            .ctx()
            .input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for path in dropped {
            self.import(&ui.ctx().clone(), path);
        }

        Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(crate::i18n::tr("File"), |ui| {
                    if ui
                        .add(
                            egui::Button::new(crate::i18n::tr("New…"))
                                .shortcut_text(self.sc("new-model")),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.new_model = Some(ModelNew::default());
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("New Animation…")).shortcut_text(self.sc("new-animation")),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.open_new_anim(false);
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("New Composition…")).shortcut_text(self.sc("new-composition")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Scenes and other compositions laid out as layers over one clock.",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.open_new_anim(true);
                    }
                    if ui
                        .add(
                            egui::Button::new(crate::i18n::tr("Open…"))
                                .shortcut_text(self.sc("open")),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.import_dialog(&ui.ctx().clone());
                    }
                    ui.menu_button(crate::i18n::tr("Open Recent"), |ui| {
                        let recents = self.prefs.recents.clone();
                        if recents.is_empty() {
                            ui.weak(crate::i18n::tr("empty"));
                        }
                        for r in recents {
                            let name = r
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            if ui.button(name).clicked() {
                                ui.close();
                                self.import(&ui.ctx().clone(), r);
                            }
                        }
                    });
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Save"))
                                .shortcut_text(self.sc("save")),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.save_session(false);
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Save As…"))
                                .shortcut_text(self.sc("save-as")),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.save_session(true);
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Export Model…"))
                                .shortcut_text(self.sc("export-moc3")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "moc3 for VTube Studio and other Cubism-compatible apps, a Cubism \
                             project, or a still image",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.open_export(0);
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Export Animation…")).shortcut_text(self.sc("export-animation")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Render a scene, with an expression on top if you like, to GIF, \
                             a PNG sequence, MP4, WebM or MOV",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.open_render(&ui.ctx().clone(), crate::windows::render::Source::Animation);
                    }
                    if self.prefs.extras_on()
                        && ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Export Timelapse…")).shortcut_text(self.sc("export-timelapse")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Render the project's timelapse: every step of the rig, held on the \
                             finished model at the end",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.open_render(&ui.ctx().clone(), crate::windows::render::Source::Timelapse);
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Import Motion…")).shortcut_text(self.sc("import-motion")),
                        )
                        .on_hover_text(crate::i18n::tr("Add a .motion3.json as an animation"))
                        .clicked()
                    {
                        ui.close();
                        self.pick_motion();
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Import Audio…")).shortcut_text(self.sc("import-audio")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Add a WAV, MP3, FLAC or Ogg file as a layer of the current composition (a new one when there is none)",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.pick_audio();
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Import Artwork…")).shortcut_text(self.sc("import-artwork")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Add a Photoshop, Krita or Clip Studio file's layers to this model \
                             as new parts and meshes",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.pick_artwork(false);
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Import Image as Layer…")).shortcut_text(self.sc("import-image")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Add a PNG or JPEG to this model as one new mesh, centred on the canvas",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.pick_image(false);
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Import Guide Image…")).shortcut_text(self.sc("import-guide-image")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Lay a PNG or JPEG under the model to draw and place parts against; \
                             it is saved with the project but is not part of the model",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.pick_image(true);
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Re-import Artwork…")).shortcut_text(self.sc("reimport-artwork")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Swap in updated art from the file this model was made from: layers \
                             match meshes by folder and name, and the rigging stays as it is",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.pick_artwork(true);
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Project…")).shortcut_text(self.sc("project-info")),
                        )
                        .clicked()
                    {
                        self.show_model_info = true;
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Model Statistics…")).shortcut_text(self.sc("model-stats")),
                        )
                        .clicked()
                    {
                        self.show_stats = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui.add(egui::Button::new(crate::i18n::tr("Environment Settings…")).shortcut_text(self.sc("settings"))).clicked() {
                        self.show_settings = true;
                        ui.close();
                    }
                    if ui.add(egui::Button::new(crate::i18n::tr("Keyboard Shortcuts…")).shortcut_text(self.sc("shortcuts"))).clicked() {
                        self.show_settings = true;
                        self.settings_tab = crate::windows::settings::TAB_KEYBOARD;
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Close"))
                                .shortcut_text(self.sc("close")),
                        )
                        .clicked()
                    {
                        ui.close();
                        if self.session.as_ref().is_some_and(|s| s.modified) {
                            self.confirm_close = Some(2);
                        } else {
                            self.close_session();
                        }
                    }
                    if ui.add(egui::Button::new(crate::i18n::tr("Exit")).shortcut_text(self.sc("exit"))).clicked() {
                        ui.close();
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button(crate::i18n::tr("Edit"), |ui| {
                    let (can_undo, can_redo) = (self.can_undo_any(), self.can_redo_any());
                    if ui
                        .add_enabled(can_undo, egui::Button::new(crate::i18n::tr("Undo")).shortcut_text(self.sc("undo")))
                        .clicked()
                    {
                        ui.close();
                        self.undo_any();
                    }
                    if ui
                        .add_enabled(can_redo, egui::Button::new(crate::i18n::tr("Redo")).shortcut_text(self.sc("redo")))
                        .clicked()
                    {
                        ui.close();
                        self.redo_any();
                    }
                    ui.separator();
                    if self.workspace == Workspace::Animation && !self.pc.selected.is_empty() {
                        if ui
                            .add(
                                egui::Button::new(crate::i18n::tr("Delete parameter controller"))
                                    .shortcut_text("Delete"),
                            )
                            .clicked()
                        {
                            let ids = self.pc.selected.clone();
                            self.pc_run(param_ctrl::PcCmd::Delete(ids));
                            ui.close();
                        }
                        if ui.button(crate::i18n::tr("Copy controllers")).clicked() {
                            self.pc_run(param_ctrl::PcCmd::Copy);
                            ui.close();
                        }
                        ui.separator();
                    }
                    // in Mesh Edit these copy and paste the picked points,
                    // elsewhere the selected art meshes
                    let editing = self.mesh_edit.is_some();
                    let meshes = !self.selected_meshes().is_empty();
                    if ui
                        .add_enabled(
                            !editing && meshes,
                            egui::Button::new(crate::i18n::tr("Cut")).shortcut_text("Ctrl+X"),
                        )
                        .clicked()
                    {
                        self.mesh_clip_cmd = Some(ClipCmd::Cut);
                        ui.close();
                    }
                    let can_copy = if editing { !self.mesh_picked.is_empty() } else { meshes };
                    if ui
                        .add_enabled(
                            can_copy,
                            egui::Button::new(crate::i18n::tr("Copy")).shortcut_text("Ctrl+C"),
                        )
                        .clicked()
                    {
                        if editing {
                            self.point_clip_cmd = Some(true);
                        } else {
                            self.mesh_clip_cmd = Some(ClipCmd::Copy);
                        }
                        ui.close();
                    }
                    let can_paste =
                        if editing { self.point_clip.is_some() } else { self.mesh_clip.is_some() };
                    if ui
                        .add_enabled(
                            can_paste && self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Paste")).shortcut_text("Ctrl+V"),
                        )
                        .clicked()
                    {
                        if editing {
                            self.point_clip_cmd = Some(false);
                        } else {
                            self.mesh_clip_cmd = Some(ClipCmd::Paste);
                        }
                        ui.close();
                    }
                    // the copied deformers without what came along under them
                    let defs_copied = self.mesh_clip.as_ref().is_some_and(|c| !c.deformers.is_empty());
                    if ui
                        .add_enabled(
                            !editing && defs_copied && self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Paste Deformers Alone")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Only the copied deformers, keyforms and all, without anything under them",
                        ))
                        .clicked()
                    {
                        self.mesh_clip_cmd = Some(ClipCmd::PasteAlone);
                        ui.close();
                    }
                    let picked = def_group(self.selected, &self.def_pick);
                    if ui
                        .add_enabled(
                            !editing && !picked.is_empty(),
                            egui::Button::new(crate::i18n::tr("Duplicate Deformer Alone")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "A copy beside it with every keyform, without the meshes and deformers inside it",
                        ))
                        .clicked()
                        && let Some(&d) = picked.first()
                    {
                        ui.close();
                        self.run_def_cmd(DefCmd::DuplicateAlone(d));
                    }
                });
                ui.menu_button(crate::i18n::tr("View"), |ui| {
                    let has = self.session.is_some();
                    if ui.add_enabled(has, egui::Button::new(crate::i18n::tr("Zoom In")).shortcut_text(self.sc("zoom-in"))).clicked()
                    {
                        self.view_zoom = (self.view_zoom * 1.25).clamp(ZOOM_MIN, ZOOM_MAX);
                        ui.close();
                    }
                    if ui.add_enabled(has, egui::Button::new(crate::i18n::tr("Zoom Out")).shortcut_text(self.sc("zoom-out"))).clicked()
                    {
                        self.view_zoom = (self.view_zoom / 1.25).clamp(ZOOM_MIN, ZOOM_MAX);
                        ui.close();
                    }
                    if ui.add_enabled(has, egui::Button::new(crate::i18n::tr("Fit")).shortcut_text(self.sc("display-all"))).clicked() {
                        self.view_zoom = 1.0;
                        self.view_pan = Vec2::ZERO;
                        ui.close();
                    }
                    ui.separator();
                    let solo_on = self.session.as_ref().is_some_and(|s| s.solo.is_some());
                    if ui
                        .add_enabled(has, egui::Button::selectable(solo_on, crate::i18n::tr("Solo")))
                        .on_hover_text(crate::i18n::tr(
                            "Show the selected objects in front and keep the rest from being \
                             picked (S)",
                        ))
                        .clicked()
                    {
                        self.toggle_solo();
                        ui.close();
                    }
                    ui.checkbox(
                        &mut self.highlight_children,
                        crate::i18n::tr("Highlight Deformer's Child Elements"),
                    )
                    .on_hover_text(crate::i18n::tr(
                        "Outline every art mesh under the selected deformer (Ctrl+Shift+D)",
                    ));
                    ui.checkbox(
                        &mut self.highlight_overlap,
                        crate::i18n::tr("Highlight Overlapping Polygons"),
                    )
                    .on_hover_text(crate::i18n::tr(
                        "Mark triangles that cover others of the same mesh, in meshes with an \
                         advanced blend mode: they blend twice there and flicker as it moves",
                    ));
                    ui.add(
                        egui::Checkbox::new(
                            &mut self.atlas_view,
                            crate::i18n::tr("Texture Atlas View"),
                        ),
                    )
                    .on_hover_text(crate::i18n::tr(
                        "Show every pixel each mesh covers on the texture atlas, as the export will: a mesh grown over its neighbour shows that neighbour (T)",
                    ));
                    ui.checkbox(&mut self.mirror_edit, crate::i18n::tr("Mirror Edit"))
                        .on_hover_text(crate::i18n::tr(
                            "Moving a point also moves its mirror across the vertical axis: \
                             the vertical guide line nearest the centre, or the canvas centre",
                        ));
                    ui.menu_button(crate::i18n::tr("Guide Line"), |ui| {
                        ui.checkbox(&mut self.show_guides, crate::i18n::tr("Show Guide Lines"));
                        if ui
                            .add_enabled(has, egui::Button::new(crate::i18n::tr("Add Guide Lines in the Center")).shortcut_text(self.sc("guides-center")))
                            .clicked()
                        {
                            self.pending_guide = Some(GuideCmd::Center);
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                has,
                                egui::Button::new(crate::i18n::tr(
                                    "Add a Guide Line at the Selected Vertex",
                                )).shortcut_text(self.sc("guide-at-vertex")),
                            )
                            .clicked()
                        {
                            self.pending_guide = Some(GuideCmd::AtVertex);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has, egui::Button::new(crate::i18n::tr("Guide Line settings…")).shortcut_text(self.sc("guide-settings")))
                            .clicked()
                        {
                            self.show_guide_settings = true;
                            ui.close();
                        }
                        ui.separator();
                        ui.checkbox(&mut self.show_guide_images, crate::i18n::tr("Show Guide Images"));
                        if ui
                            .add_enabled(has, egui::Button::new(crate::i18n::tr("Guide Images…")).shortcut_text(self.sc("guide-images")))
                            .clicked()
                        {
                            self.show_guide_image_settings = true;
                            ui.close();
                        }
                        ui.separator();
                        let mut snap = !self.prefs.guide_snap_off;
                        if ui
                            .checkbox(&mut snap, crate::i18n::tr("Snap moving vertices to guide lines"))
                            .changed()
                        {
                            self.prefs.guide_snap_off = !snap;
                            self.prefs.save();
                        }
                        if self.prefs.extras_on()
                            && ui
                            .checkbox(&mut self.prefs.smooth_drag, crate::i18n::tr("Smooth movement"))
                            .on_hover_text(crate::i18n::tr(
                                "Points and objects follow the pointer softly while dragged; they land where you let go",
                            ))
                            .changed()
                        {
                            self.prefs.save();
                        }
                        let mut rulers = !self.prefs.rulers_off;
                        if ui
                            .checkbox(&mut rulers, crate::i18n::tr("Rulers"))
                            .on_hover_text(crate::i18n::tr(
                                "The rulers along the canvas edges; drag out of them for a guide line",
                            ))
                            .changed()
                        {
                            self.prefs.rulers_off = !rulers;
                            self.prefs.save();
                        }
                        let any = self.session.as_ref().is_some_and(|s| !s.guides.is_empty());
                        if ui.add_enabled(any, egui::Button::new(crate::i18n::tr("Clear guide lines")).shortcut_text(self.sc("guides-clear"))).clicked() {
                            if let Some(s) = &mut self.session {
                                s.guides.clear();
                                log::info!("guide lines cleared");
                                s.modified = true;
                            }
                            ui.close();
                        }
                    });
                });
                ui.menu_button(crate::i18n::tr("Modeling"), |ui| {
                    if ui.add(egui::Button::new(crate::i18n::tr("Modeling Workspace")).shortcut_text(self.sc("workspace-modeling"))).clicked() {
                        self.set_workspace(Workspace::Modeling);
                        ui.close();
                    }
                    ui.separator();
                    let has_sel = !self.selection_meshes().is_empty();
                    ui.menu_button(crate::i18n::tr("Deformer"), |ui| {
                        if ui
                            .add_enabled(
                                has_sel,
                                egui::Button::new(crate::i18n::tr("Create Warp Deformer")).shortcut_text(self.sc("create-warp")),
                            )
                            .clicked()
                        {
                            self.pending_create = Some((true, None));
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                has_sel,
                                egui::Button::new(crate::i18n::tr("Create Rotation Deformer")).shortcut_text(self.sc("create-rotation")),
                            )
                            .clicked()
                        {
                            self.pending_create = Some((false, None));
                            ui.close();
                        }
                        ui.separator();
                        if self.prefs.extras_on()
                            && ui
                            .add_enabled(
                                self.selected_warp().is_some(),
                                egui::Button::new(crate::i18n::tr("Sphere Warp…")).shortcut_text(self.sc("sphere-warp")),
                            )
                            .on_disabled_hover_text(crate::i18n::tr("Select a warp deformer"))
                            .clicked()
                        {
                            ui.close();
                            self.open_sphere_dialog();
                        }
                    });
                    let skin_ready = self.skin_path().is_some();
                    let mesh_picked = matches!(self.selected, Some(Sel::Mesh(_)));
                    ui.menu_button(crate::i18n::tr("Skinning"), |ui| {
                        if ui
                            .add_enabled(mesh_picked, egui::Button::new(crate::i18n::tr("Skinning…")).shortcut_text(self.sc("skinning")))
                            .on_disabled_hover_text(crate::i18n::tr(
                                "Select the mesh, with rotation deformers placed along it",
                            ))
                            .clicked()
                        {
                            ui.close();
                            self.open_skin_dialog(false);
                        }
                        if ui.add(egui::Button::new(crate::i18n::tr("Generate Parameters for Rotation Deformers…")).shortcut_text(self.sc("skin-params")))
                            .clicked()
                        {
                            ui.close();
                            self.open_skin_dialog(true);
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                skin_ready,
                                egui::Button::new(crate::i18n::tr("Use Deform Path for Skinning")).shortcut_text(self.sc("skin-path")),
                            )
                            .on_disabled_hover_text(crate::i18n::tr(
                                "Select a mesh and draw a deform path on it from root to tip (Deform Path tool, edit level 2 or 3)",
                            ))
                            .clicked()
                        {
                            ui.close();
                            self.apply_skin();
                        }
                    });
                    let can_keys = self.edit_target().is_some() && self.sel_param.is_some();
                    ui.menu_button(crate::i18n::tr("Parameter"), |ui| {
                        if ui
                            .add_enabled(
                                can_keys,
                                egui::Button::new(crate::i18n::tr("Add Keys at Min and Max")).shortcut_text(self.sc("keys-min-max")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.add_keys_on_picked(super::edit_actions::KeysAt::MinMax);
                        }
                        if ui
                            .add_enabled(
                                can_keys,
                                egui::Button::new(crate::i18n::tr(
                                    "Add Keys at Min, Default and Max",
                                )).shortcut_text(self.sc("keys-min-default-max")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.add_keys_on_picked(super::edit_actions::KeysAt::MinDefaultMax);
                        }
                        if ui
                            .add_enabled(
                                can_keys,
                                egui::Button::new(crate::i18n::tr("Delete Nearest Key")).shortcut_text(self.sc("key-delete-nearest")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.delete_key_on_selection();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr("Reset to Default"))
                                    .shortcut_text(self.sc("reset-params")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.reset_parameters();
                        }
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr("Random Pose…"))
                                    .shortcut_text(self.sc("random-pose")),
                            )
                            .on_hover_text(crate::i18n::tr(
                                "Move parameters at random to check the rig; values only, no keyform changes",
                            ))
                            .clicked()
                        {
                            ui.close();
                            self.open_random_pose();
                        }
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr("3D Rotation Expression…"))
                                    .shortcut_text(self.sc("rotate-3d")),
                            )
                            .on_hover_text(crate::i18n::tr(
                                "Turn the selected meshes or deformers in 3D about a pivot and write the result as keyforms on Angle X and Angle Y",
                            ))
                            .clicked()
                        {
                            ui.close();
                            self.open_rotate3d_dialog();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr(
                                    "Automatic Generation of Four Corner Forms…",
                                ))
                                .shortcut_text(self.sc("four-corners")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.run_param_cmd(ParamCmd::FourCorners);
                        }
                        if ui
                            .add_enabled(
                                self.session.is_some() && self.sel_param.is_some(),
                                egui::Button::new(crate::i18n::tr("Motion Mirroring…"))
                                    .shortcut_text(self.sc("motion-mirror")),
                            )
                            .on_disabled_hover_text(crate::i18n::tr("Select a parameter first"))
                            .clicked()
                            && let Some(pi) = self.sel_param
                        {
                            ui.close();
                            self.run_param_cmd(ParamCmd::Mirror(pi));
                        }
                        if ui
                            .add_enabled(
                                self.session.is_some() && self.sel_param.is_some(),
                                egui::Button::new(crate::i18n::tr("Extended Interpolation…")).shortcut_text(self.sc("extended-interpolation")),
                            )
                            .on_disabled_hover_text(crate::i18n::tr("Select a parameter first"))
                            .clicked()
                            && let Some(pi) = self.sel_param
                        {
                            ui.close();
                            self.run_param_cmd(ParamCmd::Curve(pi));
                        }
                    });
                    let mesh_sel = matches!(self.selected, Some(Sel::Mesh(_)));
                    ui.menu_button(crate::i18n::tr("ArtMesh"), |ui| {
                        if ui
                            .add_enabled(
                                mesh_sel,
                                egui::Button::new(crate::i18n::tr("Edit Mesh"))
                                    .shortcut_text(self.sc("mesh-edit")),
                            )
                            .clicked()
                        {
                            ui.close();
                            if let Some(Sel::Mesh(mi)) = self.selected {
                                self.enter_mesh_edit(mi, false);
                            }
                        }
                        if ui
                            .add_enabled(
                                mesh_sel,
                                egui::Button::new(crate::i18n::tr("Edit Mesh (Solo)")),
                            )
                            .on_hover_text(crate::i18n::tr(
                                "Edit the selected meshes with everything else hidden",
                            ))
                            .clicked()
                        {
                            ui.close();
                            if let Some(Sel::Mesh(mi)) = self.selected {
                                self.enter_mesh_edit(mi, true);
                            }
                        }
                        if ui
                            .add_enabled(
                                mesh_sel,
                                egui::Button::new(crate::i18n::tr("Auto Mesh Generation")).shortcut_text(self.sc("auto-mesh")),
                            )
                            .clicked()
                        {
                            ui.close();
                            if let Some(Sel::Mesh(mi)) = self.selected {
                                self.auto_mesh(mi);
                            }
                        }
                        let _ = ui.add_enabled(
                            false,
                            egui::Button::new(crate::i18n::tr("Convert to ArtPath")),
                        );
                        ui.separator();
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr(
                                    "Change the draw order of all ArtMeshes…",
                                )),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.draw_spread = Some((true, 10.0));
                        }
                    });
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Texture Atlas…")).shortcut_text(self.sc("texture-atlas")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Move and pack the meshes' texture pieces across pages; the \
                             model draws the same",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.open_atlas();
                    }
                    ui.menu_button(crate::i18n::tr("ArtPath"), |ui| {
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr("Create ArtPath")).shortcut_text(self.sc("artpath-create")),
                            )
                            .clicked()
                        {
                            self.tool = Tool::ArtPath;
                            self.art_draft = None;
                            ui.close();
                        }
                    });
                    ui.menu_button(crate::i18n::tr("Glue"), |ui| {
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr("Bind Glue"))
                                    .shortcut_text(self.sc("glue-bind")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.run_mesh_action(MeshAction::Bind);
                        }
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr("Unbind Glue"))
                                    .shortcut_text(self.sc("glue-unbind")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.run_mesh_action(MeshAction::Unbind);
                        }
                    });
                    ui.menu_button(crate::i18n::tr("Edit Form"), |ui| {
                        let flippable = self.edit_target().is_some();
                        if ui
                            .add_enabled(
                                flippable && self.form_clip_full.is_some(),
                                egui::Button::new(crate::i18n::tr("Blend Form…"))
                                    .shortcut_text(self.sc("blend-form")),
                            )
                            .on_hover_text(crate::i18n::tr(
                                "Mix the copied form into the keyform the parameters sit on, by an amount you pick",
                            ))
                            .on_disabled_hover_text(crate::i18n::tr(
                                "Copy a form first (Ctrl+Shift+C with the parameters on a key)",
                            ))
                            .clicked()
                        {
                            ui.close();
                            self.open_blend_form();
                        }
                        ui.separator();
                        for (label, horizontal, id) in
                            [("Flip Horizontally", true, "flip-h"), ("Flip Vertically", false, "flip-v")]
                        {
                            if ui
                                .add_enabled(
                                    flippable,
                                    egui::Button::new(crate::i18n::tr(label))
                                        .shortcut_text(self.sc(id)),
                                )
                                .clicked()
                            {
                                ui.close();
                                self.flip_selection(horizontal);
                            }
                        }
                        if ui
                            .add_enabled(
                                flippable,
                                egui::Button::new(crate::i18n::tr("Flip…"))
                                    .shortcut_text(self.sc("flip-dlg")),
                            )
                            .on_hover_text(crate::i18n::tr(
                                "Flip with the keys of chosen parameters turned around, so a flipped copy keeps moving the way its twin does",
                            ))
                            .clicked()
                        {
                            ui.close();
                            self.open_flip_dialog(true);
                        }
                        // the warp alone, what it holds staying put (Ctrl)
                        let warp_sel = self.session.as_ref().is_some_and(|s| {
                            def_group(self.selected, &self.def_pick).iter().any(|&d| {
                                s.puppet.warp_grid(d).is_some()
                            })
                        });
                        for (label, horizontal, id) in [
                            ("Flip Warp Only Horizontally", true, "flip-h-only"),
                            ("Flip Warp Only Vertically", false, "flip-v-only"),
                        ] {
                            if ui
                                .add_enabled(
                                    warp_sel,
                                    egui::Button::new(crate::i18n::tr(label))
                                        .shortcut_text(self.sc(id)),
                                )
                                .on_hover_text(crate::i18n::tr(
                                    "Mirror the warp's grid while the art and deformers inside stay where they are",
                                ))
                                .clicked()
                            {
                                ui.close();
                                self.flip_warps_only(horizontal);
                            }
                        }
                        if ui
                            .add_enabled(
                                self.session.is_some(),
                                egui::Button::new(crate::i18n::tr(
                                    "Automatic Generation of Four Corner Forms…",
                                ))
                                .shortcut_text(self.sc("four-corners")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.run_param_cmd(ParamCmd::FourCorners);
                        }
                        ui.separator();
                        let has = self.has_original_targets();
                        for (label, id, hint, on) in [
                            (
                                "Revert to Original",
                                "revert-original",
                                "Put the selected objects back to their original shape, in the keyform the parameters sit on",
                                has,
                            ),
                            (
                                "Update Original Shape",
                                "update-original",
                                "Take the selected objects' shapes as they are drawn now as their original shape",
                                has,
                            ),
                            (
                                "Delete Original Shape of All Deformers",
                                "clear-originals",
                                "Forget every deformer's original shape: they revert to the default pose",
                                self.session.is_some(),
                            ),
                        ] {
                            if ui
                                .add_enabled(
                                    on,
                                    egui::Button::new(crate::i18n::tr(label))
                                        .shortcut_text(self.sc(id)),
                                )
                                .on_hover_text(crate::i18n::tr(hint))
                                .clicked()
                            {
                                ui.close();
                                self.original_cmd(id);
                            }
                        }
                    });
                    let can_temp = self.can_temp_deform();
                    ui.menu_button(crate::i18n::tr("Temporary Deform Tool"), |ui| {
                        for m in temp_deform::Method::ALL {
                            if m == temp_deform::Method::Warp {
                                ui.separator();
                            }
                            let id = match m {
                                temp_deform::Method::Zoom => "temp-zoom",
                                temp_deform::Method::Rotation => "temp-rotation",
                                temp_deform::Method::Free => "temp-free",
                                temp_deform::Method::Perspective => "temp-perspective",
                                temp_deform::Method::Distort => "temp-distort",
                                temp_deform::Method::Warp => "temp-warp",
                                temp_deform::Method::Path => "temp-path",
                            };
                            if ui
                                .add_enabled(
                                    can_temp,
                                    egui::Button::new(crate::i18n::tr(m.label()))
                                        .shortcut_text(self.sc(id)),
                                )
                                .clicked()
                            {
                                ui.close();
                                self.start_temp_deform(m);
                            }
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                self.tdeform.is_some(),
                                egui::Button::new(crate::i18n::tr(
                                    "Deselect the Temporary Deform Tool",
                                ))
                                .shortcut_text(self.sc("temp-deselect")),
                            )
                            .clicked()
                        {
                            ui.close();
                            self.end_temp_deform();
                        }
                    });
                    ui.separator();
                    if ui
                        .add_enabled(
                            !self.selection_meshes().is_empty(),
                            egui::Button::new(crate::i18n::tr("Show/Hide Selected"))
                                .shortcut_text(self.sc("toggle-visible")),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.toggle_selected_visibility();
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Lock/Unlock Selected"))
                                .shortcut_text(self.sc("lock-selected")),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.toggle_selected_lock();
                    }
                    ui.separator();
                    ui.menu_button(crate::i18n::tr("Edit Level"), |ui| {
                        for lvl in 1..=3u8 {
                            if ui
                                .selectable_label(
                                    self.edit_level == lvl,
                                    crate::i18n::trf("Level {level}", &[("level", &lvl)]),
                                )
                                .clicked()
                            {
                                self.edit_level = lvl;
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("Physics Settings…")).shortcut_text(self.sc("physics")),
                        )
                        .clicked()
                    {
                        self.show_physics = true;
                        ui.close();
                    }
                    ui.separator();
                    ui.add_enabled_ui(self.session.is_some(), |ui| {
                        ui.menu_button(crate::i18n::tr("Model Template"), |ui| {
                            if ui.add(egui::Button::new(crate::i18n::tr("Apply Parameter Template…")).shortcut_text(self.sc("template-apply"))).clicked() {
                                self.template_dlg = Some(TemplateDlg::apply(false));
                                ui.close();
                            }
                            if ui.add(egui::Button::new(crate::i18n::tr("Save Parameters as Template…")).shortcut_text(self.sc("template-save")))
                                .clicked()
                            {
                                self.template_dlg = Some(TemplateDlg::Save {
                                    name: String::new(),
                                    description: String::new(),
                                });
                                ui.close();
                            }
                        });
                    });
                });
                ui.menu_button(crate::i18n::tr("Animation"), |ui| {
                    if ui.add(egui::Button::new(crate::i18n::tr("Animation Workspace")).shortcut_text(self.sc("workspace-animation"))).clicked() {
                        self.set_workspace(Workspace::Animation);
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("New Animation…")).shortcut_text(self.sc("new-animation")),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.open_new_anim(false);
                    }
                    if ui
                        .add_enabled(
                            self.session.is_some(),
                            egui::Button::new(crate::i18n::tr("New Composition…")).shortcut_text(self.sc("new-composition")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Scenes and other compositions laid out as layers over one clock.",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.open_new_anim(true);
                    }
                    let has_anim = self.session.as_ref().is_some_and(|s| s.current_anim.is_some());
                    let current = self.session.as_ref().and_then(|s| {
                        if let Some(c) = s.current_comp.and_then(|i| s.compositions.get(i)) {
                            Some((c.name.clone(), c.fps, c.duration, c.looped))
                        } else {
                            s.current_anim
                                .and_then(|i| s.animations.get(i))
                                .map(|a| (a.name.clone(), a.fps, a.duration, a.looped))
                        }
                    });
                    if ui
                        .add_enabled(
                            current.is_some(),
                            egui::Button::new(crate::i18n::tr("Edit Animation Details…")).shortcut_text(self.sc("animation-details")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Name, frame rate, length in seconds and loop; insert or remove frames at the playhead.",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.open_anim_details();
                    }
                    let can_bake = self.session.as_ref().is_some_and(|s| {
                        s.current_comp.is_none()
                            && s.current_anim.is_some()
                            && s.puppet.has_physics()
                    });
                    if ui
                        .add_enabled(
                            can_bake,
                            egui::Button::new(crate::i18n::tr("Bake Animation from Physics…")),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Run the physics over this scene and write its outputs as keys.",
                        ))
                        .clicked()
                    {
                        ui.close();
                        self.open_phys_bake();
                    }
                    if ui
                        .add_enabled(
                            has_anim,
                            egui::Button::new(if self.anim_playing {
                                crate::i18n::tr("Pause")
                            } else {
                                crate::i18n::tr("Play")
                            }),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.anim_playing = !self.anim_playing;
                    }
                    ui.checkbox(&mut self.anim_autokey, crate::i18n::tr("Auto key"));
                    ui.separator();
                    ui.menu_button(crate::i18n::tr("Parameter Controller"), |ui| self.pc_menu(ui));
                    ui.menu_button(crate::i18n::tr("Track"), |ui| self.pc_track_menu(ui));
                });
                ui.menu_button(crate::i18n::tr("Window"), |ui| {
                    // one checkbox per palette; the menu stays open so several
                    // can be toggled in one go
                    for p in PanelKind::ALL {
                        if p == PanelKind::Bones && !self.prefs.bones_on() {
                            continue;
                        }
                        if matches!(p, PanelKind::Templates | PanelKind::Mixer)
                            && !self.prefs.extras_on()
                        {
                            continue;
                        }
                        let was = self.layout.contains(p);
                        let mut open = was;
                        if ui.checkbox(&mut open, crate::i18n::tr(p.title())).changed() {
                            if was {
                                self.layout.close(p);
                            } else {
                                self.layout.open_near(p, PanelKind::Viewport);
                            }
                            self.save_layout();
                        }
                    }
                    ui.separator();
                    if self.prefs.extras_on()
                        && ui
                        .add_enabled(self.session.is_some(), egui::Button::new(crate::i18n::tr("Timelapse…")).shortcut_text(self.sc("timelapse")))
                        .clicked()
                    {
                        self.open_timelapse();
                        ui.close();
                    }
                    if self.prefs.extras_on()
                        && ui
                        .add_enabled(self.session.is_some(), egui::Button::new(crate::i18n::tr("Work Time…")).shortcut_text(self.sc("work-time")))
                        .clicked()
                    {
                        self.show_work_time = true;
                        ui.close();
                    }
                    if ui.add(egui::Button::new(crate::i18n::tr("Settings…")).shortcut_text(self.sc("settings"))).clicked() {
                        self.show_settings = true;
                        ui.close();
                    }
                    ui.separator();
                    ui.menu_button(crate::i18n::tr("Workspace"), |ui| {
                        if ui.add(egui::Button::new(crate::i18n::tr("Save as New Workspace…")).shortcut_text(self.sc("workspace-save"))).clicked() {
                            self.show_ws_save = true;
                            ui.close();
                        }
                        if ui.add(egui::Button::new(crate::i18n::tr("Manage Workspaces…")).shortcut_text(self.sc("workspace-manage"))).clicked() {
                            self.show_ws_manage = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.add(egui::Button::new(crate::i18n::tr("Export Current Layout…")).shortcut_text(self.sc("layout-export"))).clicked() {
                            ui.close();
                            self.pick_layout(true);
                        }
                        if ui.add(egui::Button::new(crate::i18n::tr("Import Layout…")).shortcut_text(self.sc("layout-import"))).clicked() {
                            ui.close();
                            self.pick_layout(false);
                        }
                    });
                    if ui.add(egui::Button::new(crate::i18n::tr("Reset Current Layout")).shortcut_text(self.sc("layout-reset"))).clicked() {
                        self.reset_workspace();
                        ui.close();
                    }
                });
                ui.menu_button(crate::i18n::tr("API"), |ui| self.api_menu(ui));
                ui.menu_button(crate::i18n::tr("Help"), |ui| {
                    if ui.button(crate::i18n::tr("What's New")).clicked() {
                        self.show_whats_new = true;
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Check for Updates")).clicked() {
                        self.check_updates();
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Join the Discord")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(crate::whats_new::DISCORD));
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Support Ayatsuri2D (optional)")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(crate::windows::about::SUPPORT));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(crate::i18n::tr("About Ayatsuri2D")).clicked() {
                        self.show_about = true;
                        ui.close();
                    }
                });
            });
        });

        // the Cubism toolbar strip: workspace switcher and edit level
        Panel::top("toolbar").show(ui, |ui| {
            ui.horizontal(|ui| {
                // the workspace dropdown: a flat menu button like the menu
                // bar's File and Edit, its entries menu items, the active
                // one in the accent colour
                let mut pick: Option<Workspace> = None;
                let mut entries: Vec<(Workspace, String)> = vec![
                    (Workspace::Modeling, crate::i18n::tr("Modeling").to_string()),
                    (Workspace::Animation, crate::i18n::tr("Animation").to_string()),
                ];
                for (i, (name, _)) in self.prefs.custom_workspaces.iter().enumerate() {
                    entries.push((Workspace::Custom(i), name.clone()));
                }
                let label = entries
                    .iter()
                    .find(|(w, _)| *w == self.workspace)
                    .map(|(_, n)| n.clone())
                    .unwrap_or_else(|| crate::i18n::tr("Custom").to_string());
                let title = format!("{label}  {}", egui_phosphor::regular::CARET_DOWN);
                ui.menu_button(title, |ui| {
                    for (w, name) in &entries {
                        let active = self.workspace == *w;
                        let text = if active {
                            egui::RichText::new(name).color(theme::pal().accent)
                        } else {
                            egui::RichText::new(name)
                        };
                        if ui.button(text).clicked() {
                            pick = Some(w.clone());
                        }
                    }
                    ui.separator();
                    if ui.button(crate::i18n::tr("Save as New Workspace…")).clicked() {
                        self.show_ws_save = true;
                    }
                    if ui.button(crate::i18n::tr("Manage Workspaces…")).clicked() {
                        self.show_ws_manage = true;
                    }
                    if pick.is_some() || self.show_ws_save || self.show_ws_manage {
                        ui.close();
                    }
                });
                if let Some(w) = pick {
                    self.set_workspace(w);
                }
                ui.separator();
                ui.weak(crate::i18n::tr("Edit Level:"));
                for lvl in 1..=3u8 {
                    if ui.selectable_label(self.edit_level == lvl, lvl.to_string()).clicked() {
                        self.edit_level = lvl;
                    }
                }
                ui.separator();
                let has_physics = self.session.as_ref().is_some_and(|s| s.puppet.has_physics());
                if ui
                    .add_enabled_ui(has_physics, |ui| {
                        ui.selectable_label(
                            self.physics_on && has_physics,
                            crate::i18n::tr("Physics"),
                        )
                        .on_hover_text(crate::i18n::tr("Tick the pendulum rig (physics3)"))
                    })
                    .inner
                    .clicked()
                {
                    self.physics_on = !self.physics_on;
                    log::debug!("physics {}", if self.physics_on { "on" } else { "off" });
                    if let Some(s) = &mut self.session {
                        if self.physics_on {
                            s.puppet.reset_physics();
                        } else {
                            physics_to_rest(s);
                        }
                    }
                }
                if ui
                    .selectable_label(self.follow_cursor, crate::i18n::tr("Follow"))
                    .on_hover_text(crate::i18n::tr(
                        "Drive the standard face parameters with the cursor",
                    ))
                    .clicked()
                {
                    self.follow_cursor = !self.follow_cursor;
                    log::debug!("follow cursor {}", if self.follow_cursor { "on" } else { "off" });
                }
                let breath_btn = ui
                    .selectable_label(self.breath_on, crate::i18n::tr("Breath"))
                    .on_hover_text(crate::i18n::tr(
                        "Idle breathing in the preview; right-click to choose the parameters",
                    ));
                if breath_btn.clicked() {
                    self.breath_on = !self.breath_on;
                    log::debug!("breath {}", if self.breath_on { "on" } else { "off" });
                    if !self.breath_on
                        && let Some(s) = &mut self.session
                    {
                        self.breath.stop(&mut s.puppet);
                        s.dirty = true;
                    }
                }
                breath_btn.context_menu(|ui| self.breath_settings(ui));
                ui.separator();
                if let Some(s) = &self.session {
                    ui.weak(&s.name);
                }
            });
        });

        // the floating tool bar; right-click any tool to dock it instead
        if self.session.is_some() && !self.prefs.toolbar_docked {
            let default_pos = self.prefs.toolbar_pos.unwrap_or([320.0, 92.0]);
            let mut area = egui::Area::new(egui::Id::new("tools-float"))
                .default_pos(default_pos)
                .movable(true);
            if std::mem::take(&mut self.toolbar_reset) {
                area = area.current_pos(default_pos);
            }
            let card_id = egui::Id::new("tools-float-card");
            let card = ui.ctx().data(|d| d.get_temp::<Rect>(card_id));
            let area = area.show(ui.ctx(), |ui| {
                // the whole card answers a right-click, under the buttons
                // (registered first, so they still win where they are)
                if let Some(card) = card {
                    ui.interact(card, card_id, Sense::click())
                        .context_menu(|ui| self.toolbar_menu(ui));
                }
                egui::Frame::new()
                    .fill(theme::pal().panel_bg)
                    .stroke(Stroke::new(1.0, theme::pal().border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
                        ui.horizontal(|ui| {
                            let (grip, _) =
                                ui.allocate_exact_size(vec2(10.0, 26.0), Sense::hover());
                            for dy in [-5.0, 0.0, 5.0] {
                                ui.painter().circle_filled(
                                    grip.center() + vec2(0.0, dy),
                                    1.2,
                                    theme::pal().text_faint,
                                );
                            }
                            self.tool_strip(ui);
                        });
                    });
            });
            ui.ctx().data_mut(|d| d.insert_temp(card_id, area.response.rect));
            let at = area.response.rect.min;
            let settled = !ui.ctx().input(|i| i.pointer.any_down());
            let moved = self
                .prefs
                .toolbar_pos
                .is_none_or(|[x, y]| (x - at.x).abs() > 1.0 || (y - at.y).abs() > 1.0);
            if settled && moved && at.x.is_finite() && at.y.is_finite() {
                self.prefs.toolbar_pos = Some([at.x, at.y]);
                self.prefs.save();
            }
        }

        // the animation clip drives parameters first, so follow and physics
        // layer on top of it the way the reference player stacks them; a
        // composition drives them through its layers' blends over the rest
        // pose instead
        if let Some(s) = &mut self.session {
            // play remembers the pose; stop (from anywhere: the transport, a
            // key, the menu, the end of a clip) puts it back, so the model
            // does not stay on the last frame with its eyes shut
            if self.anim_playing && !self.anim_was_playing {
                self.play_pose =
                    (0..s.puppet.model().parameters.len()).map(|i| s.puppet.value(i)).collect();
                log::debug!("playback: started, pose of {} parameters kept", self.play_pose.len());
            } else if !self.anim_playing && self.anim_was_playing {
                for (i, &v) in self.play_pose.iter().enumerate() {
                    s.puppet.set_value(i, v);
                }
                // the clip must not write the stopped frame back over it
                self.anim_applied = self.anim_time;
                s.dirty = true;
                log::debug!("playback: stopped, pose restored");
            }
            self.anim_was_playing = self.anim_playing;
            let mut posed = false;
            let comp = s.current_comp.and_then(|ci| s.compositions.get(ci).cloned());
            let scene = match comp {
                Some(_) => None,
                None => {
                    s.current_anim.and_then(|ai| s.animations.get(ai).cloned().map(|a| (ai, a)))
                }
            };
            let clock = comp
                .as_ref()
                .map(|c| (c.duration, c.looped, c.work_area))
                .or_else(|| scene.as_ref().map(|(_, a)| (a.duration, a.looped, a.work_area)));
            if let Some((duration, looped, work_area)) = clock {
                let dt = self.frame_dt;
                if self.anim_playing {
                    // play runs inside the work area when there is one
                    let (w0, w1) = work_area.unwrap_or((0.0, duration));
                    let (w0, w1) = (w0.clamp(0.0, duration), w1.clamp(w0, duration));
                    if self.anim_time < w0 {
                        self.anim_time = w0;
                    }
                    self.anim_time += dt;
                    if self.anim_time > w1 {
                        if looped && w1 > w0 {
                            self.anim_time = w0 + (self.anim_time - w0) % (w1 - w0);
                        } else {
                            self.anim_time = w1;
                            self.anim_playing = false;
                        }
                    }
                    // paced like physics, so the FPS cap holds during playback
                    pace_anim(&self.anim_wanted, ui.ctx());
                }
                let moved = self.anim_time != self.anim_applied;
                if moved || self.anim_playing {
                    if let Some(c) = &comp {
                        let scope = ayatsuri_core::comp::Scope {
                            scenes: &s.animations,
                            comps: &s.compositions,
                        };
                        for ((target, id), b) in
                            ayatsuri_core::comp::sample(&scope, c, self.anim_time)
                        {
                            match target {
                                ayatsuri_format::CurveTarget::Parameter => {
                                    if let Some((pi, p)) = s
                                        .puppet
                                        .model()
                                        .parameters
                                        .iter()
                                        .enumerate()
                                        .find(|(_, p)| p.id == id)
                                    {
                                        let v = b.over(p.default);
                                        s.puppet.set_value(pi, v);
                                    }
                                }
                                ayatsuri_format::CurveTarget::PartOpacity => {
                                    if let Some(i) =
                                        s.puppet.model().parts.iter().position(|p| p.id == id)
                                    {
                                        let shown = s.part_shown.get(i).copied().unwrap_or(true);
                                        let v = b.over(1.0);
                                        s.puppet.set_part_opacity(i, if shown { v } else { 0.0 });
                                    }
                                }
                                ayatsuri_format::CurveTarget::Model => {}
                            }
                        }
                    } else if let Some((_, anim)) = &scene {
                        for c in &anim.curves {
                            let Some(v) = ayatsuri_core::anim::sample(anim, c, self.anim_time)
                            else {
                                continue;
                            };
                            match c.target {
                                ayatsuri_format::CurveTarget::Parameter => {
                                    if let Some(pi) = s
                                        .puppet
                                        .model()
                                        .parameters
                                        .iter()
                                        .position(|p| p.id == c.id)
                                    {
                                        s.puppet.set_value(pi, v);
                                    }
                                }
                                // animated part opacity sits under the editor's own
                                // show/hide: a hidden part stays hidden
                                ayatsuri_format::CurveTarget::PartOpacity => {
                                    if let Some(i) =
                                        s.puppet.model().parts.iter().position(|p| p.id == c.id)
                                    {
                                        let shown = s.part_shown.get(i).copied().unwrap_or(true);
                                        s.puppet.set_part_opacity(i, if shown { v } else { 0.0 });
                                    }
                                }
                                // model opacity, eye blink and lip sync are player
                                // effects; the editor plays the parameters they drive
                                ayatsuri_format::CurveTarget::Model => {}
                            }
                        }
                    }
                    if s.puppet.has_pose() {
                        s.puppet.step_pose(dt);
                    }
                    self.anim_applied = self.anim_time;
                    s.dirty = true;
                    posed = true;
                } else if self.anim_autokey
                    && !self.follow_cursor
                    && let Some((ai, anim)) = &scene
                {
                    let ai = *ai;
                    // auto key: whatever the user moved since the playhead
                    // stopped becomes a key at this time; physics outputs are
                    // left alone while the rig is writing them
                    let physics_out: std::collections::HashSet<String> = if self.physics_on {
                        s.puppet
                            .model()
                            .physics
                            .as_ref()
                            .map(|r| {
                                r.groups
                                    .iter()
                                    .flat_map(|g| g.outputs.iter().map(|o| o.param.clone()))
                                    .collect()
                            })
                            .unwrap_or_default()
                    } else {
                        std::collections::HashSet::new()
                    };
                    let mut keyed = Vec::new();
                    for (pi, p) in s.puppet.model().parameters.iter().enumerate() {
                        // nor the ones following a target writes
                        if physics_out.contains(&p.id) || self.pc.follows(pi) {
                            continue;
                        }
                        let reference = ayatsuri_core::anim::param_curve(anim, &p.id)
                            .and_then(|c| ayatsuri_core::anim::sample(anim, c, self.anim_time))
                            .unwrap_or(p.default);
                        let v = s.puppet.value(pi);
                        let eps = 0.1f32.powi(p.decimals.clamp(0, 6)) * 0.5;
                        if (v - reference).abs() > eps {
                            keyed.push((p.id.clone(), v));
                        }
                    }
                    if !keyed.is_empty()
                        && !ui.ctx().input(|i| i.pointer.any_down())
                        && let Some(a) = s.animations.get_mut(ai)
                    {
                        self.timeline.remember(ai, a, None);
                        let fps_a = a.fps;
                        for (id, v) in &keyed {
                            if let Some(c) = ayatsuri_core::anim::curve_mut(
                                a,
                                ayatsuri_format::CurveTarget::Parameter,
                                id,
                            ) {
                                ayatsuri_core::anim::set_key(
                                    c,
                                    self.anim_time,
                                    *v,
                                    fps_a,
                                    ayatsuri_format::Interp::Auto,
                                );
                            }
                        }
                        s.modified = true;
                        log::debug!(
                            "auto key: {} parameter(s) at {:.3}s",
                            keyed.len(),
                            self.anim_time
                        );
                    }
                }
            }

            // a composition's sound layers play along: started at the
            // playhead when play begins or jumps, stopped with it
            let want = comp
                .as_ref()
                .filter(|_| self.anim_playing)
                .map(|c| crate::audio::comp_cues(c, &s.audio, self.anim_time));
            match want {
                Some((cues, live)) => {
                    let dt = self.frame_dt;
                    let jumped =
                        self.audio_at.is_none_or(|at| (self.anim_time - (at + dt)).abs() > 0.12);
                    if jumped {
                        if self.audio_out.as_ref().is_none_or(|o| !o.alive()) {
                            self.audio_out = crate::audio::Out::open(&self.prefs.audio());
                        }
                        if let Some(out) = &mut self.audio_out {
                            out.start(cues);
                        }
                    }
                    if let Some(out) = &self.audio_out {
                        out.sync(&live, &self.mixer.solo);
                    }
                    self.audio_at = Some(self.anim_time);
                }
                None => {
                    // playback stopped: close the output, so no thread keeps
                    // streaming silence; the next play opens it again
                    if self.audio_at.take().is_some()
                        && let Some(mut out) = self.audio_out.take()
                    {
                        out.stop();
                    }
                }
            }

            // the Expression palette's preview lies over the pose: the base
            // is what the scene (or the hand) set, kept while nothing moves
            // so an Add does not pile up frame after frame
            let shown = if self.expressions.preview { self.expressions.sel } else { None };
            if shown != self.expr_shown {
                for (pi, v) in self.expr_base.drain(..) {
                    s.puppet.set_value(pi, v);
                }
                self.expr_shown = shown;
                s.dirty = true;
            }
            if let Some(mut e) = shown.and_then(|i| s.expressions.get(i)).cloned() {
                // the popup's parameter previews too, before it is added
                if let Some(p) = self.expressions.pending(s)
                    && !e.params.iter().any(|ep| ep.id == p.id)
                {
                    e.params.push(p);
                }
                let model = s.puppet.model();
                let ids: Vec<usize> = e
                    .params
                    .iter()
                    .filter_map(|ep| model.parameters.iter().position(|p| p.id == ep.id))
                    .collect();
                let fresh =
                    posed || ids.iter().any(|pi| !self.expr_base.iter().any(|(b, _)| b == pi));
                if fresh {
                    self.expr_base = ids.iter().map(|&pi| (pi, s.puppet.value(pi))).collect();
                }
                for ep in &e.params {
                    let Some(pi) = s.puppet.model().parameters.iter().position(|p| p.id == ep.id)
                    else {
                        continue;
                    };
                    let base =
                        self.expr_base.iter().find(|(b, _)| *b == pi).map_or(0.0, |(_, v)| *v);
                    s.puppet.set_value(pi, crate::expressions::blend(base, ep));
                }
                s.dirty = true;
            }
        }

        // controllers following their targets lie over the sampled pose
        self.pc_follow_frame();

        // a physics playlist plays while Physics Settings is up: the scenes
        // drive the parameters over the rest pose, the rig runs on top
        if self.show_physics
            && self.phys_page.pl_playing
            && let Some(s) = &mut self.session
            && let Some(pl) = s.playlists.get(self.phys_page.pl_sel).cloned()
        {
            let fps = s.animations.first().map_or(30.0, |a| a.fps).max(1.0);
            let scope =
                ayatsuri_core::comp::Scope { scenes: &s.animations, comps: &s.compositions };
            let comp = ayatsuri_core::comp::playlist_comp(&scope, &pl, fps);
            let dt = self.frame_dt;
            self.phys_page.pl_time += dt;
            if self.phys_page.pl_time > comp.duration {
                if self.phys_page.pl_loop && comp.duration > 0.0 {
                    self.phys_page.pl_time %= comp.duration;
                } else {
                    self.phys_page.pl_time = 0.0;
                    self.phys_page.pl_playing = false;
                }
            }
            let blends = ayatsuri_core::comp::sample(&scope, &comp, self.phys_page.pl_time);
            for ((target, id), b) in blends {
                if target != ayatsuri_format::CurveTarget::Parameter {
                    continue;
                }
                if let Some((pi, d)) = s
                    .puppet
                    .model()
                    .parameters
                    .iter()
                    .enumerate()
                    .find(|(_, p)| p.id == id)
                    .map(|(pi, p)| (pi, p.default))
                {
                    s.puppet.set_value(pi, b.over(d));
                }
            }
            s.dirty = true;
            ui.ctx().request_repaint();
        }

        // cursor following and the pendulum rig both drive parameters, so
        // they run just ahead of the per-frame evaluate
        if let Some(s) = &mut self.session {
            let dt = self.frame_dt;
            let mut following = false;
            if self.follow_cursor {
                let rect = ui.ctx().content_rect();
                let target = ui
                    .ctx()
                    .input(|i| i.pointer.latest_pos())
                    .map(|p| {
                        vec2(
                            ((p.x - rect.center().x) / (rect.width() * 0.5)).clamp(-1.0, 1.0),
                            ((p.y - rect.center().y) / (rect.height() * 0.5)).clamp(-1.0, 1.0),
                        )
                    })
                    .unwrap_or(Vec2::ZERO);
                let ease = 1.0 - (-dt * 8.0).exp();
                let before = self.follow;
                following = (target - self.follow).length() > 1e-3;
                self.follow =
                    if following { self.follow + (target - self.follow) * ease } else { target };
                let f = self.follow;
                let changed = (f - before).length() > 1e-5;
                // the published standard parameter set every tracker expects
                for (id, v) in [
                    ("ParamAngleX", f.x * 30.0),
                    ("ParamAngleY", -f.y * 30.0),
                    ("ParamBodyAngleX", f.x * 10.0),
                    ("ParamBodyAngleY", -f.y * 10.0),
                    ("ParamEyeBallX", f.x),
                    ("ParamEyeBallY", -f.y),
                ] {
                    if changed
                        && let Some(i) = s.puppet.model().parameters.iter().position(|p| p.id == id)
                    {
                        s.puppet.set_value(i, v);
                        s.dirty = true;
                    }
                }
            }
            // breath goes ahead of physics, which reacts to it
            let breathing = self.breath_on && {
                let rows = self.prefs.breath.clone().unwrap_or_else(crate::breath::sdk_rows);
                self.breath.step(&mut s.puppet, &rows, dt)
            };
            if breathing {
                s.dirty = true;
            }
            let physics_moved =
                self.physics_on && s.puppet.has_physics() && s.puppet.step_physics(dt);
            let animating = following || physics_moved || breathing;
            if physics_moved {
                s.dirty = true;
            }
            if animating {
                // a once-a-second trace heartbeat for the Log panel
                self.heartbeat += dt;
                if self.heartbeat >= 1.0 {
                    self.heartbeat = 0.0;
                    if self.follow_cursor {
                        log::trace!(
                            "follow: target ({:+.2}, {:+.2})",
                            self.follow.x,
                            self.follow.y
                        );
                    }
                    if self.physics_on && s.puppet.has_physics() {
                        log::trace!(
                            "physics: ticking {} groups, outputs {}",
                            s.puppet.model().physics.as_ref().map(|r| r.groups.len()).unwrap_or(0),
                            if physics_moved { "moving" } else { "settled" }
                        );
                    }
                }
                self.request_anim(&ui.ctx().clone());
            }
        }

        // one evaluation per frame, only when something moved
        if let Some(s) = &mut self.session
            && s.dirty
        {
            let t = std::time::Instant::now();
            s.puppet.update();
            s.last_update_ms = t.elapsed().as_secs_f32() * 1000.0;
            if s.last_update_ms > 5.0 {
                log::debug!("slow evaluate: {:.2} ms", s.last_update_ms);
            }
            s.dirty = false;
        }

        if self.session.is_none() && self.pending_import.is_none() {
            CentralPanel::default().frame(Frame::NONE.fill(theme::pal().chrome)).show(ui, |ui| {
                self.home(ui);
            });
        } else if self.show_physics && self.session.is_some() {
            CentralPanel::default().frame(Frame::NONE.fill(theme::pal().chrome)).show(ui, |ui| {
                self.physics_page(ui);
            });
        } else {
            // the Bones palette comes and goes with Settings > Experimental >
            // Bones: turned on, it opens beside the Deformer palette
            let bones_on = self.prefs.bones_on();
            if bones_on && !self.bones_tab_was {
                self.layout.open_near(PanelKind::Bones, PanelKind::Deformers);
            } else if !bones_on && self.layout.contains(PanelKind::Bones) {
                self.layout.close(PanelKind::Bones);
            }
            self.bones_tab_was = bones_on;
            CentralPanel::default().frame(Frame::NONE.fill(theme::pal().chrome)).show(ui, |ui| {
                let rect = ui.available_rect_before_wrap().shrink(dock::theme::GAP);
                let mut groups = Vec::new();
                dock::layout(ui, &mut self.layout, rect, "w", &mut groups);
                let mut actions = Vec::new();
                for g in &groups {
                    actions.extend(dock::draw_group_chrome(ui, g));
                    if let Some(p) = g.panels.get(g.active).copied() {
                        self.panel_contents(ui, p, g.content);
                    }
                }
                for a in actions {
                    match a {
                        DockAction::Activate(p) => {
                            self.layout.activate(p);
                        }
                        DockAction::Close(p) => self.layout.close(p),
                    }
                }
                dock::drag_overlay(ui, &mut self.layout, &groups);
            });
        }

        // persist layout edits once the mouse is up
        let mouse_up = !ui.ctx().input(|i| i.pointer.any_down());
        if mouse_up && self.layout != self.last_layout {
            self.save_layout();
        }

        if let Some((warp, origin)) = self.pending_create.take() {
            self.open_deformer_dialog(warp, origin);
        }
        if let Some((drawn, part)) = self.pending_bone.take() {
            self.open_bone_dialog(drawn, part);
        }
        self.deformer_dialog_window(ui);

        self.about_window(ui);
        let mut never = false;
        self.ffmpeg_prompt.show(ui.ctx(), &mut never);
        if never {
            self.prefs.ffmpeg_prompt_off = true;
            self.prefs.save();
        }
        self.settings_window(ui);
        self.stats_window(ui);
        if let Some(s) = &mut self.session {
            s.timelapse_on =
                self.prefs.extras_on() && s.timelapse_pref.unwrap_or(!self.prefs.timelapse_off);
        }
        if let (Some(v), Some(s)) = (&mut self.timelapse_view, &self.session)
            && !v.show(ui.ctx(), s)
        {
            self.timelapse_view = None;
        }
        self.mesh_edit_window(ui);
        self.param_new_window(ui);
        self.folder_new_window(ui);
        self.part_new_window(ui);
        self.template_window(ui);
        self.model_new_window(ui);
        self.model_info_window(ui);
        self.random_pose_window(ui);
        self.blend_form_window(ui);
        self.work_time_window(ui);
        self.new_anim_window(ui);
        self.anim_details_window(ui);
        self.phys_bake_window(ui);
        self.export_window(ui);
        self.render_window(ui);
        self.atlas_window(ui);
        self.skin_dialog(ui);
        self.sphere_dialog(ui);
        self.rotate3d_dialog(ui);
        self.export_overwrite_window(ui);
        self.anim_template_windows(ui);
        self.close_confirm_window(ui);
        self.workspace_windows(ui);
        self.param_edit_window(ui);
        self.param_menu_windows(ui);
        if self.prefs.extras_on() {
            self.doro.paint(ui.ctx());
        }
    }

    /// Cubism's Edit Mesh dialog, shown while mesh edit mode is live: the
    /// manual modes, the auto mesher, and the way out.
    pub(super) fn notice_area(&mut self, ctx: &egui::Context) {
        let Some((text, until)) = &mut self.notice else { return };
        let now = ctx.input(|i| i.time);
        let until = *until.get_or_insert(now + 3.0);
        if now > until {
            self.notice = None;
            return;
        }
        egui::Area::new(egui::Id::new("canvas-notice"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, 110.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("{}  {}", egui_phosphor::regular::INFO, text))
                            .color(theme::pal().text),
                    );
                });
            });
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((until - now).max(0.05)));
    }

    /// Cubism's "Blend Shape is editable: <parameter>": shown while edits to
    /// the selected object land in a blend shape keyform, not a normal one.
    pub(super) fn blend_edit_label(&self, ctx: &egui::Context) {
        use ayatsuri_core::edit::Target;
        let target = match self.selected {
            Some(Sel::Mesh(i)) => Target::ArtMesh(i),
            Some(Sel::Deformer(i)) => Target::Deformer(i),
            Some(Sel::Part(i)) => Target::Part(i),
            _ => return,
        };
        let Some(s) = &self.session else { return };
        let model = s.puppet.model();
        let values: Vec<f32> = (0..model.parameters.len()).map(|i| s.puppet.value(i)).collect();
        let Some(pi) = ayatsuri_core::keyform::editing_blend_shape(model, target, &values) else {
            return;
        };
        let name = s
            .param_names
            .get(pi)
            .filter(|n| !n.is_empty())
            .or_else(|| model.parameters.get(pi).map(|p| &p.id))
            .cloned()
            .unwrap_or_default();
        egui::Area::new(egui::Id::new("blend-edit-label"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, 74.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{}  {}: {name}",
                            egui_phosphor::regular::SHAPES,
                            crate::i18n::tr("Blend Shape is editable")
                        ))
                        .color(theme::pal().accent),
                    );
                });
            });
    }

    pub(super) fn mesh_edit_window(&mut self, ui: &mut Ui) {
        let Some(mi) = self.mesh_edit else {
            // however the session ended, its extras end with it
            self.mesh_edit_also.clear();
            if let Some(before) = self.mesh_edit_solo.take()
                && let Some(s) = &mut self.session
            {
                s.solo = before;
            }
            self.mesh_solo = false;
            return;
        };
        let (verts, tris, id) =
            match self.session.as_ref().and_then(|s| s.puppet.model().art_meshes.get(mi)) {
                Some(am) => (am.vertex_count as usize, am.indices.len() / 3, am.id.clone()),
                None => return,
            };
        let mut done = false;
        let mut cancel = false;
        let mut dialog_action: Option<MeshAction> = None;
        crate::windows::Dialog::new(crate::i18n::tr("Edit Mesh"))
            .panel()
            .width(290.0)
            // beside the canvas, not over the mesh being edited
            .at(ui.ctx().content_rect().right_top() + vec2(-200.0, 220.0))
            .show(ui.ctx(), |ui| {
                ui.label(truncate(&id, 28));
                if !self.mesh_edit_also.is_empty() {
                    ui.weak(crate::i18n::trf(
                        "{count} meshes: click one to edit it",
                        &[("count", &(self.mesh_edit_also.len() + 1))],
                    ));
                }
                ui.weak(crate::i18n::trf(
                    "{verts} vertices · {tris} triangles",
                    &[("verts", &verts), ("tris", &tris)],
                ));
                // the same controls as Tool Details' mesh section, so both match
                egui::ScrollArea::vertical()
                    .id_salt("edit-mesh-popup")
                    .max_height(460.0)
                    .show(ui, |ui| self.td_mesh(ui, &mut dialog_action));
                ui.separator();
                let why_not = mesh_unfinished(verts, tris);
                if let Some(why) = why_not {
                    ui.colored_label(theme::pal().rotation_red, crate::i18n::tr(why));
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            why_not.is_none(),
                            egui::Button::new(
                                egui::RichText::new(crate::i18n::tr("Done")).color(Color32::WHITE),
                            ),
                        )
                        .on_disabled_hover_text(crate::i18n::tr(why_not.unwrap_or_default()))
                        .clicked()
                    {
                        done = true;
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        cancel = true;
                    }
                });
                ui.weak(crate::i18n::tr("Esc finishes too; Ctrl+Z steps back"));
            });
        if let Some(a) = dialog_action {
            self.run_mesh_action(a);
        }
        if cancel {
            if let (Some(s), Some(snap)) = (&mut self.session, self.mesh_snapshot.take()) {
                s.edit(|m| {
                    *m = snap;
                    true
                });
            }
            done = true;
        }
        if done {
            self.mesh_edit = None;
            self.mesh_edit_also.clear();
            if let Some(before) = self.mesh_edit_solo.take()
                && let Some(s) = &mut self.session
            {
                s.solo = before;
            }
            self.mesh_solo = false;
            self.mesh_drag = None;
            self.mesh_snapshot = None;
            self.mesh_mode = 0;
            self.edge_first = None;
            self.pending_edges.clear();
            if self.tool == Tool::MeshManual {
                self.tool = Tool::Arrow;
            }
        }
    }

    /// The Physics page's editor column: FPS and group rows, Input/Output
    /// tabs, then the pendulum table beside the preview. Everything edits a
    /// working copy that Apply commits as one undoable change.
    /// Leaving the Physics page re-enables every group, the way the
    /// reference resets its Valid flags when the window closes.
    pub(super) fn close_physics_page(&mut self) {
        self.show_physics = false;
        if let Some(s) = &mut self.session {
            let n = s.puppet.model().physics.as_ref().map(|r| r.groups.len()).unwrap_or(0);
            for gi in 0..n {
                s.puppet.set_physics_group_enabled(gi, true);
            }
        }
    }

    /// The page's live parameter rail: drive anything while physics runs,
    /// with the reference's Reset Parameter to Default button up top.
    pub(super) fn physics_param_rail(&mut self, ui: &mut Ui) {
        if ui.button(crate::i18n::tr("Reset Parameter to Default")).clicked() {
            self.reset_parameters();
        }
        ui.separator();
        // the Parameter palette's own list, folders and pads included, but
        // only for moving values: no link buttons, menus or add/delete
        let h = ui.available_height().max(40.0);
        let actions = self.param_list(ui, "phys-params", false, h);
        for a in actions {
            if let ParamAction::Pick(pi, _) = a {
                self.sel_param = Some(pi);
            }
        }
    }

    /// The pendulum preview pane: its own tiny simulation of the working
    /// copy's chain, the way Cubism previews the physical model without the
    /// input and output wiring. Drag sideways to swing it.
    pub(super) fn pendulum_preview(
        &mut self,
        ui: &mut Ui,
        reach: f32,
        nodes: &[ayatsuri_format::model::PhysicsNode],
        size: Vec2,
        live_chain: Option<Vec<(f32, f32)>>,
        tilt: f32,
    ) {
        // sized by its panel, which the user drags; never by itself
        let (prect, presp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let pp = ui.painter_at(prect);
        let ink = theme::pal().text_faint;
        let node_col = theme::pal().rotation_red;
        pp.rect_filled(prect, 2.0, theme::pal().canvas_bg);
        pp.rect_stroke(prect, 2.0, Stroke::new(1.0, theme::pal().border), StrokeKind::Inside);
        for f in [0.25f32, 0.5, 0.75] {
            let x = prect.min.x + prect.width() * f;
            let y = prect.min.y + prect.height() * f;
            let grid = Stroke::new(0.5, theme::pal().border.gamma_multiply(0.5));
            pp.line_segment([pos2(x, prect.min.y), pos2(x, prect.max.y)], grid);
            pp.line_segment([pos2(prect.min.x, y), pos2(prect.max.x, y)], grid);
        }
        if presp.hovered() {
            let scroll = ui.ctx().input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.phys_zoom = (self.phys_zoom * (scroll * 0.002).exp()).clamp(0.2, 8.0);
            }
        }

        // rebuild the private sim whenever the settings change shape
        let mut sig = 0u64;
        for n in nodes {
            for v in [n.x, n.y, n.mobility, n.delay, n.acceleration] {
                sig = sig.wrapping_mul(31).wrapping_add(v.to_bits() as u64);
            }
        }
        // the preview only moves when pushed: it rests on its rest pose until a
        // drag (or Swing) wakes it, and settles back a few seconds after
        let now = ui.input(|i| i.time);
        if presp.drag_started() || presp.dragged() {
            self.phys_prev_until = now + 4.0;
        }
        let live = now < self.phys_prev_until;
        if sig != self.phys_prev_sig || self.phys_prev.len() != nodes.len() || !live {
            self.phys_prev_sig = sig;
            self.phys_prev.clear();
            let (mut ax, mut ay) = (0.0f32, 0.0f32);
            for (i, n) in nodes.iter().enumerate() {
                if i > 0 {
                    ax += n.x;
                    ay += n.y;
                }
                self.phys_prev.push((ax, ay, ax, ay));
            }
            self.phys_prev_drive = 0.0;
        }

        // dragging sideways pushes the anchor; it eases home on release
        // the chain hangs from near the top and fills most of the pane
        let sc_units = (prect.height() * 0.78) / reach.max(1.0) * self.phys_zoom;
        if presp.dragged() {
            self.phys_prev_drive += presp.drag_delta().x / sc_units.max(1e-3);
        } else {
            self.phys_prev_drive *= 0.9;
        }

        if live {
            // the same integrator the runtime uses, one step per frame
            let dt = self.frame_dt.clamp(0.001, 0.05);
            if let Some(anchor) = self.phys_prev.get_mut(0) {
                anchor.2 = anchor.0;
                anchor.3 = anchor.1;
                anchor.0 = self.phys_prev_drive;
                anchor.1 = 0.0;
            }
            for i in 1..self.phys_prev.len() {
                let (px, py) = {
                    let p = self.phys_prev.get(i - 1).copied().unwrap_or_default();
                    (p.0, p.1)
                };
                let (Some(n), Some(slot)) = (nodes.get(i), self.phys_prev.get_mut(i)) else {
                    break;
                };
                let len = (n.x * n.x + n.y * n.y).sqrt().max(1e-3);
                let (hx, hy) = (n.x / len, n.y / len);
                let vel_x = (slot.0 - slot.2) * n.mobility;
                let vel_y = (slot.1 - slot.3) * n.mobility;
                let dtq = dt * n.delay.clamp(0.01, 10.0);
                let grav = 1500.0 * n.acceleration;
                slot.2 = slot.0;
                slot.3 = slot.1;
                let mut nx = slot.0 + vel_x + hx * grav * dtq * dtq;
                let mut ny = slot.1 + vel_y + hy * grav * dtq * dtq;
                let dx = nx - px;
                let dy = ny - py;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > 1e-6 {
                    nx = px + dx / dist * len;
                    ny = py + dy / dist * len;
                }
                slot.0 = nx;
                slot.1 = ny;
            }
            ui.ctx().request_repaint();
        }

        let cx = prect.center().x;
        let cy = prect.min.y + prect.height() * 0.1;
        // the preview can be turned in 45 degree steps; it changes only the view
        let (rs, rc) = self.phys_page.prev_rot.to_radians().sin_cos();
        let map = |x: f32, y: f32| {
            let (rx, ry) = (x * rc - y * rs, x * rs + y * rc);
            pos2(cx + rx * sc_units, cy + ry * sc_units)
        };
        // at rest the preview mirrors the running physics for this group, so
        // moving its input parameters swings it; a drag or Swing hands it to
        // the private sim until that settles
        // a setting being dragged reaches the model only on release, so till
        // then the running chain has the old lengths: the preview's own,
        // which has the new ones, is drawn instead
        let drawn: Vec<(f32, f32)> =
            match live_chain.filter(|c| c.len() == nodes.len() && chain_matches(c, nodes)) {
                Some(chain) if !live => {
                    ui.ctx().request_repaint();
                    chain
                }
                _ => self.phys_prev.iter().map(|p| (p.0, p.1)).collect(),
            };
        // the frame's cross through the pivot, turned by the angle inputs as
        // they move (and by the view's own turn), as in Cubism
        if let Some(&(ax, ay)) = drawn.first() {
            let pivot = map(ax, ay);
            let (ts, tc) = (tilt + self.phys_page.prev_rot).to_radians().sin_cos();
            let reach_px = prect.width().hypot(prect.height());
            let cross = Stroke::new(1.0, theme::pal().border);
            for (dx, dy) in [(tc, ts), (-ts, tc)] {
                let d = vec2(dx, dy) * reach_px;
                pp.line_segment([pivot - d, pivot + d], cross);
            }
        }
        let stroke = Stroke::new(1.6, theme::pal().rotation_red);
        let mut prev: Option<Pos2> = None;
        for (i, &(x, y)) in drawn.iter().enumerate() {
            let sp = map(x, y);
            if let Some(pr) = prev {
                pp.line_segment([pr, sp], stroke);
            }
            if i == 0 {
                pp.rect_filled(Rect::from_center_size(sp, vec2(6.0, 6.0)), 1.0, theme::pal().text);
            } else {
                pp.circle_filled(sp, 4.0, node_col);
                pp.circle_stroke(sp, 4.0, Stroke::new(1.0, theme::pal().canvas_bg));
                pp.text(
                    sp + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    i.to_string(),
                    FontId::proportional(9.0),
                    ink,
                );
            }
            prev = Some(sp);
        }
        pp.text(
            pos2(prect.min.x + 6.0, prect.min.y + 4.0),
            Align2::LEFT_TOP,
            crate::i18n::trf(
                "Scale: {scale}\nAngle: {angle}",
                &[
                    ("scale", &format!("{:.1}", self.phys_zoom * 10.0)),
                    ("angle", &{
                        // no "-0.0" at rest
                        let a = -(tilt + self.phys_page.prev_rot);
                        format!("{:.1}", if a.abs() < 0.05 { 0.0 } else { a })
                    }),
                ],
            ),
            FontId::proportional(9.5),
            ink,
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if ui.small_button("1:1").on_hover_text(crate::i18n::tr("Full scale")).clicked() {
                self.phys_zoom = 1.0;
            }
            if ui
                .small_button(egui_phosphor::regular::CORNERS_OUT)
                .on_hover_text(crate::i18n::tr("All: fit the whole pendulum"))
                .clicked()
            {
                self.phys_zoom = 1.0;
                self.phys_page.prev_rot = 0.0;
            }
            if ui
                .small_button(egui_phosphor::regular::ARROW_COUNTER_CLOCKWISE)
                .on_hover_text(crate::i18n::tr("Rotate left 45°"))
                .clicked()
            {
                self.phys_page.prev_rot -= 45.0;
            }
            if ui
                .small_button(egui_phosphor::regular::ARROW_CLOCKWISE)
                .on_hover_text(crate::i18n::tr("Rotate right 45°"))
                .clicked()
            {
                self.phys_page.prev_rot += 45.0;
            }
            if ui
                .small_button(crate::i18n::tr("Swing"))
                .on_hover_text(crate::i18n::tr("Give the pendulum a push"))
                .clicked()
            {
                self.phys_prev_drive = reach * 0.4;
                self.phys_prev_until = ui.input(|i| i.time) + 4.0;
            }
        });
    }
    /// Cubism's Change the draw order of all ArtMeshes: each mesh its own
    /// draw order in Parts palette order, so a model imported at 500 all
    /// round (as a PSD comes in) keeps its stacking with values to work from.
    pub(super) fn draw_spread_window(&mut self, ui: &mut Ui) {
        let Some((mut auto, mut interval)) = self.draw_spread else { return };
        let mut open = true;
        let mut apply = false;
        crate::windows::Dialog::new(crate::i18n::tr("Change the draw order of all ArtMeshes"))
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.radio_value(&mut auto, true, crate::i18n::tr("Auto setup"));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut auto, false, crate::i18n::tr("Manual setup"));
                    ui.add_enabled(
                        !auto,
                        egui::DragValue::new(&mut interval).range(1.0..=500.0).speed(1.0),
                    );
                    ui.label(crate::i18n::tr("Interval"));
                });
                ui.weak(crate::i18n::tr(
                    "In Parts palette order, the top row highest. Meshes in a draw order \
                     group keep theirs.",
                ));
                ui.horizontal(|ui| {
                    apply = ui.button(crate::i18n::tr("OK")).clicked();
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        self.draw_spread = None;
                    }
                });
            });
        if self.draw_spread.is_none() {
            return;
        }
        self.draw_spread = (open && !apply).then_some((auto, interval));
        if apply
            && let Some(s) = &mut self.session
            && s.edit(|m| {
                ayatsuri_core::palette::spread_draw_orders(m, (!auto).then_some(interval))
            })
        {
            log::info!(
                "draw orders of all art meshes changed ({})",
                if auto { "auto".to_string() } else { format!("every {interval}") }
            );
        }
    }

    pub(super) fn workspace_windows(&mut self, ui: &mut Ui) {
        self.draw_spread_window(ui);
        let mut open = self.show_ws_save;
        let mut saved = false;
        crate::windows::Dialog::new(crate::i18n::tr("Save Workspace")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                ui.label(crate::i18n::tr("Name"));
                ui.text_edit_singleline(&mut self.ws_name);
                if ui.button(crate::i18n::tr("Save")).clicked() && !self.ws_name.trim().is_empty() {
                    let name = self.ws_name.trim().to_string();
                    self.prefs.custom_workspaces.push((name, self.layout.clone()));
                    let idx = self.prefs.custom_workspaces.len() - 1;
                    self.workspace = Workspace::Custom(idx);
                    self.prefs.save();
                    log::info!("workspace saved as {name}", name = self.ws_name.trim());
                    self.ws_name.clear();
                    saved = true;
                }
            },
        );
        self.show_ws_save = open && !saved;

        let mut open = self.show_ws_manage;
        crate::windows::Dialog::new(crate::i18n::tr("Workspaces")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                let mut delete: Option<usize> = None;
                if self.prefs.custom_workspaces.is_empty() {
                    ui.weak(crate::i18n::tr("No custom workspaces yet."));
                }
                for (i, (name, _)) in self.prefs.custom_workspaces.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(name);
                        if ui.small_button(crate::i18n::tr("Delete")).clicked() {
                            delete = Some(i);
                        }
                    });
                }
                if let Some(i) = delete {
                    let (name, _) = self.prefs.custom_workspaces.remove(i);
                    log::info!("workspace {name} deleted");
                    if self.workspace == Workspace::Custom(i) {
                        self.workspace = Workspace::Modeling;
                        self.layout = self
                            .prefs
                            .workspace_modeling
                            .clone()
                            .unwrap_or_else(dock::default_workspace);
                    }
                    self.prefs.save();
                }
            },
        );
        self.show_ws_manage = open;
    }
}
