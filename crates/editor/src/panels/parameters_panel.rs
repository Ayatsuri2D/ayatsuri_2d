// The Parameter palette.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    /// The parameter list: folders, rows and 2D pads. `full` is the
    /// Parameter palette (link buttons, every right-click menu); without it
    /// the list only moves values, as on the physics page.
    pub(super) fn param_list(
        &mut self,
        ui: &mut Ui,
        id: &str,
        full: bool,
        list_h: f32,
    ) -> Vec<ParamAction> {
        let marks = self.key_marks();
        // rows borrow the session hard, so it steps out of self for a moment
        let Some(mut s) = self.session.take() else { return Vec::new() };
        // a parameter in no folder would never be drawn: file it at the top
        // level (the unnamed group), making one if needed
        let n_params = s.puppet.model().parameters.len();
        let mut grouped = vec![false; n_params];
        for g in &s.groups {
            for &p in &g.params {
                if let Some(f) = grouped.get_mut(p) {
                    *f = true;
                }
            }
        }
        let loose: Vec<usize> =
            (0..n_params).filter(|&p| !grouped.get(p).copied().unwrap_or(true)).collect();
        if !loose.is_empty() {
            match s.groups.iter_mut().find(|g| g.name.is_empty()) {
                Some(g) => g.params.extend(loose),
                None => s.groups.insert(
                    0,
                    crate::session::ParamGroup {
                        name: String::new(),
                        params: loose,
                        open: true,
                        color: None,
                    },
                ),
            }
        }
        let can_edit = matches!(
            self.selected,
            Some(Sel::Mesh(_)) | Some(Sel::Deformer(_)) | Some(Sel::Part(_))
        );
        let mut actions: Vec<ParamAction> = Vec::new();
        // shortcut hints for the right-click menu, from the keybind settings
        let shortcuts: Vec<(&str, String)> =
            ["reset-params", "four-corners"].iter().map(|a| (*a, self.sc(a))).collect();
        let sc = |a: &str| {
            shortcuts.iter().find(|(k, _)| *k == a).map(|(_, v)| v.clone()).unwrap_or_default()
        };
        let subject = self.pmenu.subject;

        let pad_partner: std::collections::HashMap<usize, usize> =
            s.combined.iter().map(|&(a, b)| (a, b)).collect();
        let pad_skip: std::collections::HashSet<usize> =
            s.combined.iter().map(|&(_, b)| b).collect();
        let name_w = name_col_w(self.prefs.param_name_w);

        let shown = ScrollArea::vertical()
            .id_salt(id)
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for gi in 0..s.groups.len() {
                    let (name, open, params) = {
                        let Some(g) = s.groups.get(gi) else { break };
                        (g.name.clone(), g.open, g.params.clone())
                    };
                    if !name.is_empty() {
                        let (rect, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 18.0),
                            if full { Sense::click_and_drag() } else { Sense::click() },
                        );
                        // a folder's colour fills its whole header, as in
                        // Cubism; parameters keep the thin stripe
                        let color = s.groups.get(gi).and_then(|g| g.color);
                        let (fill, ink) = match color {
                            Some([r, g, b]) => {
                                (Color32::from_rgb(r, g, b), crate::color_pick::text_on([r, g, b]))
                            }
                            None => (theme::pal().header, theme::pal().text),
                        };
                        ui.painter().rect_filled(rect, 2.0, fill);
                        let arrow = if open { "⏷" } else { "⏵" };
                        ui.painter().text(
                            rect.left_center() + vec2(6.0, 0.0),
                            Align2::LEFT_CENTER,
                            format!("{arrow} {name}"),
                            FontId::proportional(11.0),
                            ink,
                        );
                        if full && resp.double_clicked() {
                            actions.push(ParamAction::Cmd(ParamCmd::RenameGroup(gi)));
                        } else if resp.clicked()
                            && let Some(g) = s.groups.get_mut(gi)
                        {
                            g.open = !g.open;
                        }
                        if full {
                            resp.context_menu(|ui| {
                                if let Some(c) = param_menu::group_menu(ui, &mut s, gi, subject) {
                                    actions.push(ParamAction::Cmd(c));
                                }
                            });
                            // drag a folder by its header; a parameter dropped
                            // here goes into it, a folder lands before it
                            let mut drop = None;
                            let here = param_menu::Moving::Group(gi);
                            param_menu::drag_target(
                                ui,
                                &resp,
                                rect,
                                here,
                                param_menu::Row::Folder { group: gi, open },
                                &mut drop,
                            );
                            if let Some(c) = drop {
                                actions.push(ParamAction::Cmd(c));
                            }
                        }
                        if !open {
                            continue;
                        }
                    }
                    for &pi in &params {
                        if pad_skip.contains(&pi) {
                            continue;
                        }
                        if let Some(&partner) = pad_partner.get(&pi) {
                            combined_pad(
                                ui,
                                &mut s,
                                pi,
                                partner,
                                &mut self.sel_param,
                                can_edit,
                                subject,
                                full,
                                name_w,
                                &mut actions,
                            );
                            continue;
                        }
                        parameter_row(
                            ui,
                            &mut s,
                            pi,
                            &mut self.sel_param,
                            can_edit,
                            subject,
                            full,
                            name_w,
                            &marks,
                            &mut actions,
                        );
                    }
                }
                // what is being dragged follows the pointer
                if let Some(m) = egui::DragAndDrop::payload::<param_menu::Moving>(ui.ctx())
                    && let Some(at) = ui.ctx().pointer_latest_pos()
                {
                    let label = match *m {
                        param_menu::Moving::Param(p) => s
                            .param_names
                            .get(p)
                            .filter(|n| !n.is_empty())
                            .cloned()
                            .or_else(|| s.puppet.model().parameters.get(p).map(|x| x.id.clone()))
                            .unwrap_or_default(),
                        param_menu::Moving::Group(g) => {
                            s.groups.get(g).map(|g| g.name.clone()).unwrap_or_default()
                        }
                    };
                    egui::Area::new(egui::Id::new("param-drag-ghost"))
                        .order(egui::Order::Tooltip)
                        .interactable(false)
                        .fixed_pos(at + vec2(14.0, 6.0))
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(label));
                        });
                }
                // the empty space under the rows takes the palette's own
                // right-click menu (create parameter or folder and so on)
                if full {
                    let rest = ui.available_height().clamp(40.0, list_h.max(40.0));
                    let (bg_rect, bg) =
                        ui.allocate_exact_size(vec2(ui.available_width(), rest), Sense::click());
                    bg.context_menu(|ui| {
                        if let Some(c) = param_menu::panel_menu(ui, &mut s, &sc) {
                            actions.push(ParamAction::Cmd(c));
                        }
                    });
                    // the space under the last row is the end of the list,
                    // outside every folder
                    if bg.dnd_hover_payload::<param_menu::Moving>().is_some() {
                        ui.painter().hline(
                            bg_rect.x_range(),
                            bg_rect.top(),
                            Stroke::new(2.0, theme::pal().accent),
                        );
                    }
                    if let Some(m) = bg.dnd_release_payload::<param_menu::Moving>() {
                        actions.push(ParamAction::Cmd(ParamCmd::Drop(*m, param_menu::Place::End)));
                    }
                }
            });
        // the boundary between the names and the sliders resizes the name
        // column: a thin strip in the gap that shows the resize cursor,
        // dragged for a new width, double-clicked for the default
        let vp = shown.inner_rect;
        let strip = Rect::from_min_size(
            pos2(vp.min.x + 14.0 + name_w + 1.0, vp.min.y),
            vec2(5.0, vp.height()),
        );
        let handle =
            ui.interact(strip, egui::Id::new((id, "name-column-handle")), Sense::click_and_drag());
        if handle.hovered() || handle.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            ui.painter().vline(
                strip.center().x,
                strip.y_range(),
                Stroke::new(1.0, theme::pal().accent.gamma_multiply(0.6)),
            );
        }
        if handle.double_clicked() {
            self.prefs.param_name_w = None;
            self.prefs.save();
        } else if handle.dragged() {
            self.prefs.param_name_w = Some(name_col_w(Some(name_w + handle.drag_delta().x)));
        }
        if handle.drag_stopped() {
            self.prefs.save();
        }
        self.session = Some(s);
        actions
    }

    pub(super) fn parameters_panel(&mut self, ui: &mut Ui) {
        if self.session.is_none() {
            ui.weak(crate::i18n::tr("No model loaded."));
            return;
        }

        // the palette's own little toolbar, like Cubism's icon row
        ui.horizontal(|ui| {
            let all_open = self.session.as_ref().is_some_and(|s| s.groups.iter().all(|g| g.open));
            let chev = if all_open {
                egui_phosphor::regular::CARET_UP
            } else {
                egui_phosphor::regular::CARET_DOWN
            };
            if ui
                .button(chev)
                .on_hover_text(crate::i18n::tr("Collapse or expand all groups"))
                .clicked()
                && let Some(s) = &mut self.session
            {
                for g in &mut s.groups {
                    g.open = !all_open;
                }
            }
            ui.separator();
            let have_target = self.edit_target().is_some() && self.sel_param.is_some();
            let two = ui
                .add_enabled(have_target, egui::Button::new("••+"))
                .on_hover_text(crate::i18n::tr("Add keys at min and max (selected object)"));
            let three = ui
                .add_enabled(have_target, egui::Button::new("•••+"))
                .on_hover_text(crate::i18n::tr("Add keys at min, default and max"));
            let one = ui
                .add_enabled(have_target, egui::Button::new("•+"))
                .on_hover_text(crate::i18n::tr("Add a key at the current value"));
            let minus = ui
                .add_enabled(have_target, egui::Button::new("•−"))
                .on_hover_text(crate::i18n::tr("Delete the key nearest the current value"));
            let unbind = ui
                .add_enabled(have_target, egui::Button::new(egui_phosphor::regular::LINK_BREAK))
                .on_hover_text(crate::i18n::tr("Remove the whole binding"));
            if let Some(param) = self.sel_param
                && let Some(meta) = self
                    .session
                    .as_ref()
                    .and_then(|s| s.puppet.model().parameters.get(param).cloned())
            {
                let current =
                    self.session.as_ref().map(|s| s.puppet.value(param)).unwrap_or(meta.default);
                if two.clicked() {
                    self.add_keys_to_selection(vec![meta.min, meta.max]);
                }
                if three.clicked() {
                    self.add_keys_to_selection(vec![meta.min, meta.default, meta.max]);
                }
                if one.clicked() {
                    self.add_keys_to_selection(vec![current]);
                }
                if minus.clicked() {
                    self.delete_key_on_selection();
                }
                if unbind.clicked() {
                    self.unbind_selection();
                }
            }
            match self.edit_target() {
                Some((_, name)) => ui.weak(truncate(&name, 14)),
                None => ui.weak(crate::i18n::tr("no object selected")),
            };
        });
        ui.separator();

        // the list takes everything but the footer, so the footer sits at
        // the bottom of the palette however few parameters there are
        let footer_h = 40.0;
        let list_h = (ui.available_height() - footer_h).max(24.0);
        let actions = self.param_list(ui, "params", true, list_h);

        // the footer: new parameters and folders live here, like Cubism
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .button(egui_phosphor::regular::PLUS)
                .on_hover_text(crate::i18n::tr("Add a parameter"))
                .clicked()
            {
                self.new_param = Some(ParamNew {
                    name: String::new(),
                    id: self.next_param_id(),
                    min: 0.0,
                    default: 0.0,
                    max: 1.0,
                    group: self
                        .session
                        .as_ref()
                        .map(|s| s.groups.len().saturating_sub(1))
                        .unwrap_or(0),
                    blend_shape: false,
                });
            }
            if ui
                .button(egui_phosphor::regular::FOLDER_PLUS)
                .on_hover_text(crate::i18n::tr("Add a folder"))
                .clicked()
            {
                self.new_folder = Some(String::new());
            }
            let deletable = self.sel_param.is_some();
            if ui
                .add_enabled(deletable, egui::Button::new(egui_phosphor::regular::TRASH))
                .on_hover_text(crate::i18n::tr("Delete the selected parameter (must be unused)"))
                .clicked()
                && let Some(pi) = self.sel_param
            {
                self.delete_parameter(pi);
            }
        });
        ui.add_space(8.0);

        for action in actions {
            match action {
                ParamAction::Pick(pi, mods) => self.pick_param(pi, mods),
                ParamAction::Cmd(c) => self.run_param_cmd(c),
            }
        }
    }

    pub(super) fn param_edit_window(&mut self, ui: &mut Ui) {
        let Some(edit) = &mut self.param_edit else { return };
        let mut open = true;
        let mut apply = false;
        crate::windows::Dialog::new(crate::i18n::tr("Edit Parameter")).open(&mut open).show(
            ui.ctx(),
            |ui| {
                ui.set_width(280.0);
                crate::windows::form(ui, "pedit", |ui| {
                    ui.label(crate::i18n::tr("Name"));
                    ui.text_edit_singleline(&mut edit.name);
                    ui.end_row();
                    ui.label(crate::i18n::tr("ID"));
                    ui.text_edit_singleline(&mut edit.id);
                    ui.end_row();
                    ui.label(crate::i18n::tr("Minimum"));
                    ui.add(egui::DragValue::new(&mut edit.min).speed(0.1));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Default"));
                    ui.add(egui::DragValue::new(&mut edit.default).speed(0.1));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Maximum"));
                    ui.add(egui::DragValue::new(&mut edit.max).speed(0.1));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Repeat"));
                    ui.checkbox(&mut edit.repeat, "");
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("OK")).clicked() {
                        apply = true;
                    }
                });
            },
        );
        if apply {
            let Some(edit) = self.param_edit.take() else { return };
            if let Some(s) = &mut self.session {
                let idx = edit.index;
                let (id, min, max, default, repeat) =
                    (edit.id.clone(), edit.min, edit.max, edit.default, edit.repeat);
                let changed = s.edit(move |m| {
                    let Some(p) = m.parameters.get_mut(idx) else { return false };
                    let was = (p.id.clone(), p.min, p.max, p.default, p.repeat);
                    p.id = id;
                    p.min = min.min(max);
                    p.max = max.max(min);
                    p.default = default.clamp(p.min, p.max);
                    p.repeat = repeat;
                    was != (p.id.clone(), p.min, p.max, p.default, p.repeat)
                });
                if let Some(n) = s.param_names.get_mut(idx) {
                    *n = edit.name;
                }
                if changed {
                    log::info!("parameter {idx} settings changed");
                }
            }
        } else if !open {
            self.param_edit = None;
        }
    }
}
