// New Model, New Parameter, New Part, template, folder and close-confirm dialogs.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    pub(super) fn model_new_window(&mut self, ui: &mut Ui) {
        let extras = self.prefs.extras_on();
        let Some(new) = &mut self.new_model else { return };
        let mut open = true;
        let mut create = false;
        crate::windows::Dialog::new(crate::i18n::tr("New Project")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                ui.set_width(300.0);
                crate::windows::form(ui, "mnew", |ui| {
                    ui.label(crate::i18n::tr("Name"));
                    ui.text_edit_singleline(&mut new.name);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Author"));
                    ui.text_edit_singleline(&mut new.author);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Canvas width"));
                    ui.add(
                        egui::DragValue::new(&mut new.width).range(64.0..=16384.0).suffix(" px"),
                    );
                    ui.end_row();
                    ui.label(crate::i18n::tr("Canvas height"));
                    ui.add(
                        egui::DragValue::new(&mut new.height).range(64.0..=16384.0).suffix(" px"),
                    );
                    ui.end_row();
                    ui.label(crate::i18n::tr("Pixels per unit"));
                    ui.add(egui::DragValue::new(&mut new.ppu).range(1.0..=8192.0));
                    ui.end_row();
                });
                ui.checkbox(
                    &mut new.std_params,
                    crate::i18n::tr("Start with the standard parameter set"),
                );
                ui.weak(crate::i18n::tr(
                    "Angle, eyes, mouth, body and breath, the ids trackers expect.",
                ));
                if extras {
                    ui.checkbox(&mut new.timelapse, crate::i18n::tr("Record timelapse"));
                }
                ui.add_space(6.0);
                if ui.button(crate::i18n::tr("Create")).clicked() {
                    create = true;
                }
            },
        );
        if create {
            let Some(new) = self.new_model.take() else { return };
            let mut model = Model::new();
            model.canvas = ayatsuri_format::model::Canvas {
                width: new.width.max(1.0),
                height: new.height.max(1.0),
                origin_x: new.width.max(1.0) * 0.5,
                origin_y: new.height.max(1.0) * 0.5,
                pixels_per_unit: new.ppu.max(1.0),
            };
            if new.std_params {
                // the published standard parameter list, ranges included
                let std: [(&str, f32, f32, f32); 14] = [
                    ("ParamAngleX", -30.0, 30.0, 0.0),
                    ("ParamAngleY", -30.0, 30.0, 0.0),
                    ("ParamAngleZ", -30.0, 30.0, 0.0),
                    ("ParamEyeLOpen", 0.0, 1.0, 1.0),
                    ("ParamEyeROpen", 0.0, 1.0, 1.0),
                    ("ParamEyeBallX", -1.0, 1.0, 0.0),
                    ("ParamEyeBallY", -1.0, 1.0, 0.0),
                    ("ParamBrowLY", -1.0, 1.0, 0.0),
                    ("ParamBrowRY", -1.0, 1.0, 0.0),
                    ("ParamMouthForm", -1.0, 1.0, 0.0),
                    ("ParamMouthOpenY", 0.0, 1.0, 0.0),
                    ("ParamBreath", 0.0, 1.0, 0.0),
                    ("ParamBodyAngleX", -10.0, 10.0, 0.0),
                    ("ParamBodyAngleY", -10.0, 10.0, 0.0),
                ];
                for (id, min, max, default) in std {
                    model.parameters.push(ayatsuri_format::model::Parameter {
                        id: id.into(),
                        min,
                        max,
                        default,
                        repeat: false,
                        decimals: 3,
                        blend_shape: false,
                    });
                }
            }
            let name = if new.name.is_empty() { "untitled".into() } else { new.name };
            let record = new.timelapse;
            match Session::create(&ui.ctx().clone(), name, new.author, model) {
                Ok(mut s) => {
                    s.timelapse_pref = Some(record);
                    self.session = Some(s);
                    self.selected = None;
                    self.multi_sel.clear();
                    self.sel_param = None;
                    self.restore_folds(None);
                    log::info!("new model created");
                }
                Err(e) => log::error!("new model: {e}"),
            }
        } else if !open {
            self.new_model = None;
        }
    }
    pub(super) fn param_new_window(&mut self, ui: &mut Ui) {
        let Some(new) = &mut self.new_param else { return };
        let mut open = true;
        let mut create = false;
        let group_names: Vec<String> = self
            .session
            .as_ref()
            .map(|s| {
                s.groups
                    .iter()
                    .map(|g| {
                        if g.name.is_empty() {
                            crate::i18n::tr("Parameters").into()
                        } else {
                            g.name.clone()
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        crate::windows::Dialog::new(crate::i18n::tr("New Parameter")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                ui.set_width(280.0);
                crate::windows::form(ui, "pnew", |ui| {
                    ui.label(crate::i18n::tr("Name"));
                    ui.text_edit_singleline(&mut new.name);
                    ui.end_row();
                    ui.label(crate::i18n::tr("ID"));
                    if ui.text_edit_singleline(&mut new.id).changed() {
                        deformer_dialog::id_text(&mut new.id);
                    }
                    ui.end_row();
                    ui.label(crate::i18n::tr("Minimum"));
                    ui.add(egui::DragValue::new(&mut new.min).speed(0.1));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Default"));
                    ui.add(egui::DragValue::new(&mut new.default).speed(0.1));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Maximum"));
                    ui.add(egui::DragValue::new(&mut new.max).speed(0.1));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Folder"));
                    egui::ComboBox::from_id_salt("pnew-group")
                        .selected_text(group_names.get(new.group).cloned().unwrap_or_default())
                        .show_ui(ui, |ui| {
                            for (i, n) in group_names.iter().enumerate() {
                                ui.selectable_value(&mut new.group, i, n);
                            }
                        });
                    ui.end_row();
                    ui.label("");
                    let blend = ui
                        .checkbox(&mut new.blend_shape, crate::i18n::tr("Blend Shape"))
                        .on_hover_text(crate::i18n::tr(
                            "Its keyforms add on top of the others instead of multiplying them",
                        ));
                    // the manual's recommended range: base key at the default
                    if blend.changed() && new.blend_shape {
                        (new.min, new.default, new.max) = (0.0, 0.0, 1.0);
                    }
                    ui.end_row();
                });
                ui.add_space(6.0);
                if ui.button(crate::i18n::tr("Create")).clicked() {
                    create = true;
                }
            },
        );
        if create {
            let (name, id, min, default, max, group, blend_shape) = {
                let n = self.new_param.take();
                let Some(n) = n else { return };
                (n.name, n.id, n.min, n.default, n.max, n.group, n.blend_shape)
            };
            let mut id = if id.trim().is_empty() { name.trim().to_string() } else { id };
            deformer_dialog::id_text(&mut id);
            if let Some(s) = &mut self.session {
                if s.edit(|m| {
                    let made =
                        ayatsuri_core::edit::create_parameter(m, id.clone(), min, default, max);
                    if let Some(p) = made.and_then(|i| m.parameters.get_mut(i)) {
                        p.blend_shape = blend_shape;
                    }
                    made.is_some()
                }) {
                    let pi = s.puppet.model().parameters.len() - 1;
                    s.param_names.push(if name.is_empty() { id.clone() } else { name });
                    s.param_colors.push(None);
                    // a model with no folders yet (any fresh import) gets a
                    // top-level group, or the parameter would exist unseen
                    if s.groups.is_empty() {
                        s.groups.push(crate::session::ParamGroup {
                            name: String::new(),
                            params: Vec::new(),
                            open: true,
                            color: None,
                        });
                    }
                    let slot = group.min(s.groups.len().saturating_sub(1));
                    if let Some(g) = s.groups.get_mut(slot) {
                        g.params.push(pi);
                    }
                    self.sel_param = Some(pi);
                    log::info!("parameter {id} created");
                    self.last_param_id = Some(id);
                } else {
                    log::warn!("a parameter with id {id} already exists");
                }
            }
        } else if !open {
            self.new_param = None;
        }
    }

    /// Breath's parameters, from the Breath button's right-click menu: each
    /// row adds (offset + peak * sin(2 pi t / cycle)) * weight.
    pub(super) fn breath_settings(&mut self, ui: &mut Ui) {
        let mut rows = self.prefs.breath.clone().unwrap_or_else(crate::breath::sdk_rows);
        let ids: Vec<String> = self
            .session
            .as_ref()
            .map(|s| s.puppet.model().parameters.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        let before = rows.clone();
        let mut remove = None;
        egui::Grid::new("breath-rows").num_columns(6).spacing([6.0, 4.0]).show(ui, |ui| {
            for h in ["Parameter", "Offset", "Peak", "Cycle (s)", "Weight"] {
                ui.weak(crate::i18n::tr(h));
            }
            ui.end_row();
            for (i, r) in rows.iter_mut().enumerate() {
                let missing = !ids.contains(&r.param);
                egui::ComboBox::from_id_salt(("breath-param", i))
                    .width(130.0)
                    .selected_text(if missing {
                        egui::RichText::new(&r.param).color(theme::pal().text_faint)
                    } else {
                        egui::RichText::new(&r.param)
                    })
                    .show_ui(ui, |ui| {
                        for id in &ids {
                            ui.selectable_value(&mut r.param, id.clone(), id);
                        }
                    });
                ui.add(egui::DragValue::new(&mut r.offset).speed(0.05));
                ui.add(egui::DragValue::new(&mut r.peak).speed(0.05));
                ui.add(egui::DragValue::new(&mut r.cycle).speed(0.05).range(0.1..=120.0));
                ui.add(egui::DragValue::new(&mut r.weight).speed(0.01).range(0.0..=1.0));
                if ui.small_button(egui_phosphor::regular::X).clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = remove {
            rows.remove(i);
        }
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Add")).clicked() {
                let param = ids.first().cloned().unwrap_or_default();
                rows.push(crate::breath::BreathRow { param, ..Default::default() });
            }
            if ui.button(crate::i18n::tr("Reset")).clicked() {
                rows = crate::breath::sdk_rows();
            }
        });
        ui.weak(crate::i18n::tr("Greyed parameters are not in this model and are skipped."));
        if rows != before {
            self.prefs.breath = (rows != crate::breath::sdk_rows()).then_some(rows);
            self.prefs.save();
        }
    }

    /// The ID a new parameter starts with: the last one made, counted on.
    pub(super) fn next_param_id(&self) -> String {
        match (&self.last_param_id, &self.session) {
            (Some(last), Some(s)) => deformer_dialog::next_id(last, |id| {
                s.puppet.model().parameters.iter().any(|p| p.id == id)
            }),
            _ => String::new(),
        }
    }

    /// A click on a parameter name: plain picks just it, Ctrl (Cmd on
    /// macOS) toggles it in the pick, Shift picks the run from the last
    /// clicked parameter in palette order.
    pub(super) fn pick_param(&mut self, pi: usize, mods: egui::Modifiers) {
        let anchor = self.sel_param;
        if let Some(s) = &mut self.session {
            if mods.command {
                if let Some(at) = s.param_picked.iter().position(|&p| p == pi) {
                    s.param_picked.remove(at);
                } else {
                    // a first Ctrl+click keeps the row that was selected
                    if s.param_picked.is_empty()
                        && let Some(a) = anchor
                    {
                        s.param_picked.push(a);
                    }
                    if !s.param_picked.contains(&pi) {
                        s.param_picked.push(pi);
                    }
                }
            } else if mods.shift
                && let Some(a) = anchor
            {
                let order: Vec<usize> =
                    s.groups.iter().flat_map(|g| g.params.iter().copied()).collect();
                let (ia, ib) =
                    (order.iter().position(|&p| p == a), order.iter().position(|&p| p == pi));
                if let (Some(ia), Some(ib)) = (ia, ib) {
                    let (lo, hi) = (ia.min(ib), ia.max(ib));
                    s.param_picked = order.get(lo..=hi).map(<[usize]>::to_vec).unwrap_or_default();
                }
            } else {
                s.param_picked = vec![pi];
            }
        }
        // Shift keeps its anchor so the range can be stretched again
        if !mods.shift {
            self.sel_param = Some(pi);
        }
        // a selected object stays selected, so its keys can be made on
        // parameter after parameter; with none, the parameter is shown
        if !matches!(self.selected, Some(Sel::Mesh(_) | Sel::Deformer(_) | Sel::Part(_))) {
            self.selected = Some(Sel::Parameter(pi));
        }
        self.param_focus = true;
    }

    /// The parameters a menu command on `pi` covers: the whole pick, in
    /// palette order, when `pi` is in it, else just `pi`.
    pub(super) fn picked_with(&self, pi: usize) -> Vec<usize> {
        let Some(s) = &self.session else { return vec![pi] };
        if !s.param_picked.contains(&pi) {
            return vec![pi];
        }
        let mut out: Vec<usize> = s
            .groups
            .iter()
            .flat_map(|g| g.params.iter().copied())
            .filter(|p| s.param_picked.contains(p))
            .collect();
        // anything picked but somehow unfiled still comes along
        for &p in &s.param_picked {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    pub(super) fn folder_new_window(&mut self, ui: &mut Ui) {
        let Some(name) = &mut self.new_folder else { return };
        let mut open = true;
        let mut create = false;
        crate::windows::Dialog::new(crate::i18n::tr("New Folder")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                ui.set_width(220.0);
                ui.text_edit_singleline(name);
                if ui.button(crate::i18n::tr("Create")).clicked() {
                    create = true;
                }
            },
        );
        if create {
            let from = std::mem::take(&mut self.folder_from);
            if let (Some(s), Some(name)) = (&mut self.session, self.new_folder.take()) {
                let name = if name.is_empty() { "Folder".into() } else { name };
                s.groups.push(crate::session::ParamGroup {
                    name,
                    params: Vec::new(),
                    open: true,
                    color: None,
                });
                // "Group into New Folder": the picked parameters move in
                let gi = s.groups.len().saturating_sub(1);
                param_menu::move_params_into(s, &from, gi);
            }
        } else if !open {
            self.new_folder = None;
            self.folder_from.clear();
        }
    }

    /// Model Template: apply a parameter template, or save this model's
    /// parameters as one.
    pub(super) fn template_window(&mut self, ui: &mut Ui) {
        let Some(dlg) = &mut self.template_dlg else { return };
        let mut open = true;
        let mut go = false;
        let mut skip = false;
        crate::windows::Dialog::new(crate::i18n::tr("Model Template")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                ui.set_width(360.0);
                match dlg {
                    TemplateDlg::Apply { list, pick, after_import } => {
                        if *after_import {
                            ui.label(crate::i18n::tr(
                                "The artwork came in without parameters. Start from a template?",
                            ));
                            ui.add_space(4.0);
                        }
                        for (i, t) in list.iter().enumerate() {
                            let label = format!(
                                "{}  ({})",
                                crate::i18n::tr_text(&t.name),
                                crate::i18n::trf(
                                    "{count} parameters",
                                    &[("count", &t.parameters.len())]
                                )
                            );
                            ui.radio_value(pick, i, label);
                        }
                        if let Some(t) = list.get(*pick) {
                            ui.add_space(4.0);
                            ui.weak(crate::i18n::tr_text(&t.description));
                        }
                        ui.add_space(4.0);
                        ui.weak(crate::i18n::tr(
                            "Parameters the model already has (by ID) are left as they are.",
                        ));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            go = ui.button(crate::i18n::tr("Apply")).clicked();
                            if *after_import {
                                skip = ui.button(crate::i18n::tr("No Template")).clicked();
                            }
                        });
                    }
                    TemplateDlg::Save { name, description } => {
                        crate::windows::form(ui, "tsave", |ui| {
                            ui.label(crate::i18n::tr("Name"));
                            ui.text_edit_singleline(name);
                            ui.end_row();
                            ui.label(crate::i18n::tr("Description"));
                            ui.text_edit_singleline(description);
                            ui.end_row();
                        });
                        ui.weak(crate::i18n::tr(
                            "Saves the parameters, their ranges and folders. Apply it to any model \
                             from Modeling > Model Template.",
                        ));
                        go = ui.button(crate::i18n::tr("Save")).clicked();
                    }
                }
            },
        );
        if !open || skip {
            self.template_dlg = None;
            return;
        }
        if !go {
            return;
        }
        let Some(dlg) = self.template_dlg.take() else { return };
        let Some(s) = &mut self.session else { return };
        match dlg {
            TemplateDlg::Apply { list, pick, .. } => {
                if let Some(t) = list.get(pick) {
                    let n = crate::templates::apply(s, t);
                    log::info!("template {}: {n} parameter(s) added", t.name);
                }
            }
            TemplateDlg::Save { name, description } => {
                let name = if name.trim().is_empty() { s.name.clone() } else { name.trim().into() };
                let t = crate::templates::from_session(s, &name, &description);
                match crate::templates::save(&t) {
                    Ok(p) => log::info!("template saved to {}", p.display()),
                    Err(e) => log::error!("template not saved: {e}"),
                }
            }
        }
    }

    /// Open New Part, with Put selected objects into children set to `take`.
    pub(super) fn open_new_part(&mut self, take: bool) {
        let Some(s) = &self.session else { return };
        self.new_part = Some(NewPartDlg {
            name: crate::i18n::tr("New Part").to_string(),
            id: ayatsuri_core::palette::free_part_id(s.puppet.model()),
            order: 500.0,
            take,
        });
    }

    /// Cubism's New Part: name, ID, draw order, and whether the selected
    /// objects go in. Without them the part goes inside the selected part
    /// (or beside the selected mesh); with them, where they were.
    pub(super) fn part_new_window(&mut self, ui: &mut Ui) {
        let Some(dlg) = &mut self.new_part else { return };
        let mut open = true;
        let mut create = false;
        crate::windows::Dialog::new(crate::i18n::tr("New Part")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                ui.set_width(260.0);
                egui::Grid::new("new-part").num_columns(2).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Name"));
                    ui.text_edit_singleline(&mut dlg.name);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Part ID"));
                    ui.text_edit_singleline(&mut dlg.id);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Draw order"));
                    ui.add(egui::DragValue::new(&mut dlg.order).range(0.0..=1000.0).speed(1.0));
                    ui.end_row();
                });
                ui.checkbox(&mut dlg.take, crate::i18n::tr("Put selected objects into children"));
                ui.weak(crate::i18n::tr("IDs take letters, digits and _ only."));
                if ui.button(crate::i18n::tr("Create")).clicked() {
                    create = true;
                }
            },
        );
        if !open {
            self.new_part = None;
            return;
        }
        if !create {
            return;
        }
        let Some(dlg) = self.new_part.take() else { return };
        let Some(s) = &mut self.session else { return };
        let id = dlg.id.trim().to_string();
        if id.is_empty()
            || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || s.puppet.model().parts.iter().any(|p| p.id == id)
        {
            set_notice(
                &mut self.notice,
                crate::i18n::tr("That Part ID is empty, taken or has characters IDs can't use."),
            );
            self.new_part = Some(dlg);
            return;
        }
        // what goes in, in palette order, and where the part goes
        let mut children: Vec<PRow> = Vec::new();
        if dlg.take {
            let parts: Vec<usize> = match (self.part_pick.is_empty(), self.selected) {
                (true, Some(Sel::Part(p))) => vec![p],
                _ => self.part_pick.clone(),
            };
            let meshes: Vec<usize> = match (self.multi_sel.is_empty(), self.selected) {
                (true, Some(Sel::Mesh(m))) => vec![m],
                _ => self.multi_sel.clone(),
            };
            for (r, _) in ayatsuri_core::palette::rows(s.puppet.model()) {
                let picked = match r {
                    PRow::Part(p) => parts.contains(&p),
                    PRow::Mesh(m) => meshes.contains(&m),
                };
                if picked {
                    children.push(r);
                }
            }
        }
        let parent = match children.first() {
            Some(&r) => ayatsuri_core::palette::parent(s.puppet.model(), r),
            None => match self.selected {
                Some(Sel::Part(p)) => Some(p),
                Some(Sel::Mesh(m)) => {
                    ayatsuri_core::palette::parent(s.puppet.model(), PRow::Mesh(m))
                }
                _ => None,
            },
        };
        let mut index = None;
        s.edit(|m| {
            index = Some(ayatsuri_core::palette::new_part(m, &id, parent, dlg.order, &children));
            true
        });
        let Some(index) = index else { return };
        let n = s.puppet.model().parts.len();
        if s.part_names.len() < n {
            s.part_names.resize(n, String::new());
        }
        if let Some(slot) = s.part_names.get_mut(index) {
            slot.clone_from(&dlg.name);
        }
        if s.part_shown.len() < n {
            s.part_shown.resize(n, true);
        }
        if let Some(p) = parent {
            self.part_collapsed.remove(&p);
        }
        self.selected = Some(Sel::Part(index));
        self.part_pick.clear();
        self.multi_sel.clear();
        log::info!("new part {id} ({}) holding {} object(s)", dlg.name, children.len());
    }

    pub(super) fn close_session(&mut self) {
        // closing means the work was saved or knowingly dropped
        if let Some(s) = &self.session {
            s.discard_autosave();
        }
        self.session = None;
        self.mesh_locked.clear();
        self.def_locked.clear();
        self.selected = None;
        self.multi_sel.clear();
        self.sel_param = None;
        self.mesh_edit = None;
        self.mesh_drag = None;
        self.mesh_snapshot = None;
        self.deform_paths.clear();
        self.path_grab = None;
        self.pts.clear();
        self.rot_drag = None;
    }

    pub(super) fn close_confirm_window(&mut self, ui: &mut Ui) {
        let Some(action) = self.confirm_close else { return };
        let name = self.session.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        let mut choice: Option<u8> = None; // 0 cancel, 1 save, 2 discard
        crate::windows::Dialog::new(crate::i18n::tr("Unsaved Changes")).show(ui.ctx(), |ui| {
            ui.set_width(300.0);
            ui.label(crate::i18n::trf(
                "Save changes to {name} before closing?",
                &[("name", &name)],
            ));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(egui::RichText::new(crate::i18n::tr("Save")).strong()).clicked() {
                    choice = Some(1);
                }
                if ui.button(crate::i18n::tr("Don't Save")).clicked() {
                    choice = Some(2);
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    choice = Some(0);
                }
            });
        });
        match choice {
            Some(0) => self.confirm_close = None,
            Some(1) => {
                let known = self.session.as_ref().and_then(|s| s.aom_path.clone());
                match known {
                    // a known path saves now; close only if it worked
                    Some(path) => {
                        if self.save_session_to(path) {
                            self.finish_close(ui.ctx(), action);
                        }
                    }
                    // otherwise the picker asks first and the close follows
                    // the save; the dialog steps aside meanwhile
                    None => {
                        self.confirm_close = None;
                        self.save_session_then(true, Some(action));
                    }
                }
            }
            Some(2) => self.finish_close(ui.ctx(), action),
            _ => {}
        }
    }

    pub(crate) fn reset_parameters(&mut self) {
        if let Some(s) = &mut self.session {
            for i in 0..s.puppet.model().parameters.len() {
                let Some(d) = s.puppet.model().parameters.get(i).map(|p| p.default) else {
                    break;
                };
                s.puppet.set_value(i, d);
            }
            // evaluate again: without it the meshes and boxes kept the old
            // pose while the warp lattice, read from the values, showed the
            // new one
            s.dirty = true;
            log::info!("parameters reset to defaults");
        }
    }
}
