// Picking, copy and paste of meshes, the toolbar and tool strip.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

impl EditorUi {
    /// Nothing selected: no part, deformer, mesh or glue, and no pick, so
    /// no key can be made on an object by mistake. A double-click on a
    /// Parts or Deformer row does this (the first click selects the row,
    /// the second lets everything go).
    pub(super) fn deselect_all(&mut self) {
        self.selected = None;
        self.selected_glue = None;
        self.part_pick.clear();
        self.part_anchor = None;
        self.def_pick.clear();
        self.def_anchor = None;
        self.multi_sel.clear();
        self.mesh_anchor = None;
        log::info!("selection cleared from the palette");
    }

    /// After a mesh row was clicked (and `pick_rows` updated the pick): the
    /// main selection follows. A Ctrl+click that took the mesh out leaves
    /// the last one still picked selected, or nothing.
    pub(super) fn after_mesh_pick(&mut self, mi: usize, ctrl: bool, shift: bool) {
        if !ctrl && !shift {
            self.multi_sel = vec![mi];
            self.selected = Some(Sel::Mesh(mi));
        } else if self.multi_sel.contains(&mi) {
            self.selected = Some(Sel::Mesh(mi));
        } else {
            self.selected = self.multi_sel.last().copied().map(Sel::Mesh);
        }
    }

    /// The Parts palette's picking, for part rows (`parts`) or mesh rows:
    /// a plain click picks one row, Ctrl+click toggles one, Shift+click
    /// picks every row from the last plain or Ctrl click, in palette order.
    pub(super) fn pick_rows(
        &mut self,
        row: usize,
        shift: bool,
        ctrl: bool,
        order: &[usize],
        parts: bool,
    ) {
        let (pick, anchor) = if parts {
            (&mut self.part_pick, &mut self.part_anchor)
        } else {
            // the mesh pick starts from what the canvas had selected
            if let Some(Sel::Mesh(m)) = self.selected {
                if self.multi_sel.is_empty() {
                    self.multi_sel.push(m);
                }
                if self.mesh_anchor.is_none() {
                    self.mesh_anchor = Some(m);
                }
            }
            (&mut self.multi_sel, &mut self.mesh_anchor)
        };
        pick_in(pick, anchor, row, shift, ctrl, order);
    }

    /// Shift+click in the Deformer palette when the last clicked row was the
    /// other kind. Onto a deformer: every deformer between the two is picked
    /// (the outermost of them). Onto an art mesh from a deformer: every row
    /// between, deformers and art meshes alike, so a deformer and what it
    /// holds pick together. False when the anchor is the same kind, or
    /// gone, and the usual range applies.
    pub(super) fn pick_across(
        &mut self,
        deformer: bool,
        row: usize,
        all_rows: &[(bool, usize)],
    ) -> bool {
        let Some(anchor) = self.def_row_anchor.filter(|a| a.0 != deformer) else {
            return false;
        };
        let at = |r: (bool, usize)| all_rows.iter().position(|&x| x == r);
        let (Some(a), Some(b)) = (at(anchor), at((deformer, row))) else {
            return false;
        };
        let (lo, hi) = (a.min(b), a.max(b));
        let run = all_rows.get(lo..=hi).unwrap_or_default();
        let defs: Vec<usize> = run.iter().filter(|r| r.0).map(|r| r.1).collect();
        if deformer {
            self.def_pick = match &self.session {
                Some(s) => top_level_pick(s.puppet.model(), &defs),
                None => defs,
            };
            self.def_anchor = Some(row);
            self.selected = if self.def_pick.contains(&row) {
                Some(Sel::Deformer(row))
            } else {
                self.def_pick.last().copied().map(Sel::Deformer)
            };
            self.multi_sel.clear();
        } else {
            // the deformers stay the selection, so they count as picked
            // alongside the meshes
            self.def_pick = defs;
            self.multi_sel = run.iter().filter(|r| !r.0).map(|r| r.1).collect();
            self.mesh_anchor = Some(row);
            self.selected = match self.def_pick.last() {
                Some(&d) => Some(Sel::Deformer(d)),
                None => Some(Sel::Mesh(row)),
            };
        }
        self.part_pick.clear();
        log::debug!(
            "Deformer palette: Shift+click picked {} deformer(s) and {} mesh(es)",
            self.def_pick.len(),
            self.multi_sel.len()
        );
        true
    }

    /// A deformer row clicked with Ctrl or Shift (or plainly): the pick
    /// starts from the selected deformer, and the selection follows.
    pub(super) fn pick_def_rows(&mut self, row: usize, shift: bool, ctrl: bool, order: &[usize]) {
        let current = match self.selected {
            Some(Sel::Deformer(d)) => Some(d),
            _ => None,
        };
        if let Some(d) = current {
            if !self.def_pick.contains(&d) {
                self.def_pick = vec![d];
                self.def_anchor = Some(d);
            }
        } else {
            self.def_pick.clear();
            self.def_anchor = None;
        }
        pick_in(&mut self.def_pick, &mut self.def_anchor, row, shift, ctrl, order);
        if let Some(s) = &self.session {
            let model = s.puppet.model();
            let bone = |&d: &usize| model.deformers.get(d).is_some_and(|x| x.kind.is_bone());
            if self.def_pick.iter().all(bone) {
                // bones are picked down a chain, as the canvas picks them:
                // the top-level rule would leave every child bone out
                self.bones.pick = self.def_pick.clone();
            } else {
                self.def_pick = top_level_pick(model, &self.def_pick);
            }
        }
        self.selected = if self.def_pick.contains(&row) {
            Some(Sel::Deformer(row))
        } else {
            self.def_pick.last().copied().map(Sel::Deformer)
        };
        // the meshes or parts picked before go, even for one deformer: a
        // mesh left in the pick kept its handles on the canvas and took
        // the drags, so the deformer seemed not picked until a click on
        // empty canvas cleared it
        self.multi_sel.clear();
        self.part_pick.clear();
    }

    /// Run what was picked on the canvas menu.
    pub(super) fn run_canvas_cmd(&mut self, ctx: &egui::Context, cmd: CanvasCmd) {
        // an object outside the selection is selected alone first
        let take = |ed: &mut Self, mi: usize| {
            if !ed.selection_meshes().contains(&mi) {
                ed.selected = Some(Sel::Mesh(mi));
                ed.multi_sel = vec![mi];
                ed.def_pick.clear();
            }
        };
        match cmd {
            CanvasCmd::MergePoints => self.merge_picked_points(),
            CanvasCmd::DeletePoints => {
                if let Some(mi) = self.mesh_edit {
                    let points: Vec<usize> = self.mesh_picked.iter().copied().collect();
                    let Some(s) = &mut self.session else { return };
                    if s.edit(|m| ayatsuri_core::edit::delete_vertices(m, mi, &points)) {
                        self.mesh_picked.clear();
                        self.pending_edges.remove(&mi);
                        self.edge_first = None;
                        log::info!("{} point(s) deleted", points.len());
                    }
                }
            }
            CanvasCmd::Mesh(a) => self.run_mesh_action(a),
            CanvasCmd::FinishMeshEdit => self.run_key_action(ctx, "mesh-edit"),
            CanvasCmd::EditMesh(mi) => {
                self.selected = Some(Sel::Mesh(mi));
                self.multi_sel = vec![mi];
                self.run_key_action(ctx, "mesh-edit");
            }
            CanvasCmd::RenameMesh(mi) => self.open_mesh_rename(mi),
            CanvasCmd::ClipBy(mi) => {
                take(self, mi);
                self.start_clip_pick(mi);
            }
            CanvasCmd::CopyIds(mi) => {
                take(self, mi);
                self.run_key_action(ctx, "copy-ids");
            }
            CanvasCmd::CreateAround(mi, warp) => {
                take(self, mi);
                self.pending_create = Some((warp, None));
            }
            CanvasCmd::SelectParent(mi) => {
                self.selected = Some(Sel::Mesh(mi));
                self.select_parent();
            }
            CanvasCmd::Flip(mi, h) => self.flip_mesh_row(mi, h),
            CanvasCmd::ToggleShown(mi) => {
                take(self, mi);
                self.toggle_selected_visibility();
            }
            CanvasCmd::ToggleLock(mi) => {
                take(self, mi);
                self.toggle_selected_lock();
            }
            CanvasCmd::DeleteMeshes(mi) => {
                let meshes = self.mesh_pick_with(mi);
                self.delete_meshes(meshes);
            }
            CanvasCmd::Def(c) => self.run_def_cmd(c),
        }
    }

    /// Merge vertices on the points picked in Mesh Edit.
    pub(super) fn merge_picked_points(&mut self) {
        let Some(mi) = self.mesh_edit else {
            log::warn!("merge vertices: open the mesh in Mesh Edit and pick the points first");
            return;
        };
        let points: Vec<usize> = self.mesh_picked.iter().copied().collect();
        if points.len() < 2 {
            log::warn!("merge vertices: pick two or more points (Shift+click or a box)");
            return;
        }
        let Some(s) = &mut self.session else { return };
        if s.edit(|m| ayatsuri_core::edit::merge_vertices(m, mi, &points)) {
            self.mesh_picked.clear();
            self.pending_edges.remove(&mi);
            self.edge_first = None;
            log::info!("{} point(s) merged into one", points.len());
        }
    }

    /// Let go of selected objects the model no longer has (an undo or
    /// redo took them away), so nothing acts on an index that is gone.
    pub(super) fn drop_stale_selection(&mut self) {
        let Some(s) = &self.session else { return };
        let m = s.puppet.model();
        let (meshes, defs, parts, params) =
            (m.art_meshes.len(), m.deformers.len(), m.parts.len(), m.parameters.len());
        let gone = match self.selected {
            Some(Sel::Mesh(i)) => i >= meshes,
            Some(Sel::Deformer(i)) => i >= defs,
            Some(Sel::Part(i)) => i >= parts,
            Some(Sel::Parameter(i)) => i >= params,
            None => false,
        };
        if gone {
            log::debug!("selection: {:?} is gone from the model", self.selected);
            self.selected = None;
        }
        self.multi_sel.retain(|&i| i < meshes);
        self.def_pick.retain(|&i| i < defs);
        self.part_pick.retain(|&i| i < parts);
    }

    /// Start picking `mesh`'s clipping masks on the canvas.
    pub(super) fn start_clip_pick(&mut self, mesh: usize) {
        // a mesh in a pick clips the whole pick, which stays selected
        let pick = self.mesh_pick_with(mesh);
        if pick.len() < 2 {
            self.multi_sel.clear();
        }
        self.selected = Some(Sel::Mesh(mesh));
        self.tool = Tool::Arrow;
        self.mesh_edit = None;
        self.clip_pick = Some(mesh);
        self.clip_also = pick.into_iter().filter(|&m| m != mesh).collect();
    }

    /// The meshes a mesh menu acts on: the whole pick when `mesh` is in it,
    /// else just `mesh`.
    pub(super) fn mesh_pick_with(&self, mesh: usize) -> Vec<usize> {
        let mut pick = self.multi_sel.clone();
        if let Some(Sel::Mesh(m)) = self.selected {
            pick.push(m);
        }
        if pick.contains(&mesh) {
            pick.sort_unstable();
            pick.dedup();
            pick
        } else {
            vec![mesh]
        }
    }

    /// The art meshes selected now: the clicked one and the lasso's.
    pub(super) fn selected_meshes(&self) -> Vec<usize> {
        let mut out = self.multi_sel.clone();
        if let Some(Sel::Mesh(m)) = self.selected {
            out.push(m);
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Copy the selected art meshes as they are now, every keyform with
    /// them, here and onto the system clipboard (so Ctrl+V works, and they
    /// paste into another project); Cut deletes them after, as one undo step.
    pub(super) fn copy_meshes(&mut self, ctx: &egui::Context, cut: bool) {
        let meshes = self.selected_meshes();
        // selected deformers come with every deformer and art mesh under them
        let defs = def_group(self.selected, &self.def_pick);
        let Some(s) = &self.session else { return };
        if meshes.is_empty() && defs.is_empty() {
            return;
        }
        let clip = crate::mesh_clip::copy_objects(s, &defs, &meshes);
        ctx.copy_text(clip.to_text());
        // the meshes' points go on the point clipboard too, so Mesh Edit on
        // another mesh can paste them at the same canvas spots (Cubism's
        // mesh duplication): one mesh's points and faces, or several meshes'
        // joined, each face renumbered into the joined list
        let mut points: Vec<Pos2> = Vec::new();
        let mut faces: Vec<[usize; 3]> = Vec::new();
        for &mi in &meshes {
            let Some(g) = s.puppet.mesh_geometry(mi) else { continue };
            let base = points.len();
            points.extend(g.positions.as_chunks::<2>().0.iter().map(|p| pos2(p[0], p[1])));
            faces.extend(
                g.indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| [base + t[0] as usize, base + t[1] as usize, base + t[2] as usize]),
            );
        }
        if !points.is_empty() {
            let from = meshes.iter().map(|&mi| s.mesh_name(mi)).collect::<Vec<_>>().join(", ");
            self.point_clip = Some(PointClip { points, faces, from });
        }
        log::info!(
            "{} {} deformer(s) and {} art mesh(es)",
            if cut && defs.is_empty() { "cut" } else { "copied" },
            clip.deformers.len(),
            clip.meshes.len()
        );
        self.mesh_clip = Some(clip);
        if cut {
            if defs.is_empty() {
                self.delete_meshes(meshes);
            } else {
                set_notice(
                    &mut self.notice,
                    crate::i18n::tr(
                        "Copied. Cut works on art meshes: delete the deformers with Delete.",
                    ),
                );
            }
        }
    }

    /// Paste art meshes, as one undo step, and select them: beside their
    /// originals in the project they came from, with their artwork as a new
    /// page in another.
    pub(super) fn paste_meshes(&mut self, ctx: &egui::Context, clip: &crate::mesh_clip::ClipFile) {
        let Some(s) = &mut self.session else { return };
        match crate::mesh_clip::paste(s, ctx, clip) {
            Ok(pasted) => {
                let added = pasted.meshes;
                for (i, name) in &added {
                    if let Some(n) = s.mesh_names.get_mut(*i) {
                        n.clone_from(name);
                    }
                }
                if s.deformer_names.len() < s.puppet.model().deformers.len() {
                    s.deformer_names.resize(s.puppet.model().deformers.len(), String::new());
                }
                for (i, name) in &pasted.deformers {
                    if let Some(n) = s.deformer_names.get_mut(*i) {
                        n.clone_from(name);
                    }
                }
                log::info!(
                    "pasted {} deformer(s) and {} art mesh(es)",
                    pasted.deformers.len(),
                    added.len()
                );
                // the pasted deformers are picked, ready to move together
                if let Some(&(d, _)) = pasted.deformers.first() {
                    self.selected = Some(Sel::Deformer(d));
                    self.def_pick = pasted.deformers.iter().map(|&(i, _)| i).collect();
                    self.multi_sel.clear();
                } else {
                    self.selected = added.first().map(|&(i, _)| Sel::Mesh(i));
                    self.multi_sel = added.iter().skip(1).map(|&(i, _)| i).collect();
                }
            }
            Err(e) => log::warn!("paste: {e}"),
        }
    }

    /// Delete art meshes as one undo step, and renumber everything the
    /// editor keeps per mesh so nothing points at the wrong one after.
    pub(super) fn delete_meshes(&mut self, meshes: Vec<usize>) {
        if self.mesh_edit.is_some() {
            log::warn!("leave Mesh Edit before deleting art meshes");
            return;
        }
        let Some(s) = &mut self.session else { return };
        let names: Vec<String> = meshes.iter().map(|&m| s.mesh_name(m)).collect();
        if !s.edit(|m| ayatsuri_core::edit::delete_art_meshes(m, &meshes)) {
            return;
        }
        log::info!("deleted art mesh(es): {}", names.join(", "));
        let mut gone = meshes;
        gone.sort_unstable();
        // a kept index moves down by how many deleted ones came before it
        let remap = |i: usize| -> Option<usize> {
            if gone.binary_search(&i).is_ok() {
                None
            } else {
                Some(i - gone.partition_point(|&g| g < i))
            }
        };
        self.selected = None;
        self.multi_sel.clear();
        self.selected_glue = None;
        self.remap_mesh_state(&remap);
    }

    /// Delete parts, with what is inside them or (`keep_children`) leaving
    /// it to their parents; meshes picked with them go too.
    pub(super) fn delete_parts(&mut self, parts: Vec<usize>, keep_children: bool) {
        if self.mesh_edit.is_some() {
            log::warn!("leave Mesh Edit before deleting parts");
            return;
        }
        let Some(s) = &mut self.session else { return };
        let names: Vec<String> = parts
            .iter()
            .map(|&p| {
                s.part_names.get(p).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| {
                    s.puppet.model().parts.get(p).map(|x| x.id.clone()).unwrap_or_default()
                })
            })
            .collect();
        let meshes = self.multi_sel.clone();
        let ids: Vec<String> = s.puppet.model().art_meshes.iter().map(|m| m.id.clone()).collect();
        if !s.edit(|m| {
            // meshes first: they do not move part numbers
            let any = ayatsuri_core::edit::delete_art_meshes(m, &meshes);
            ayatsuri_core::palette::delete_parts(m, &parts, keep_children) || any
        }) {
            return;
        }
        log::info!(
            "deleted part(s) {}{}",
            names.join(", "),
            if keep_children { ", children kept" } else { "" }
        );
        let now: std::collections::HashMap<&str, usize> = s
            .puppet
            .model()
            .art_meshes
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id.as_str(), i))
            .collect();
        let moved: Vec<Option<usize>> =
            ids.iter().map(|id| now.get(id.as_str()).copied()).collect();
        self.selected = None;
        self.part_pick.clear();
        self.part_anchor = None;
        self.part_collapsed.clear();
        self.def_pick.clear();
        self.def_anchor = None;
        self.def_locked.clear();
        self.def_collapsed.clear();
        self.selected_glue = None;
        self.remap_mesh_state(&|i| moved.get(i).copied().flatten());
    }

    /// Renumber what the editor keeps per mesh after the meshes moved:
    /// `remap` gives each old index its new one, or None when it is gone.
    pub(super) fn remap_mesh_state(&mut self, remap: &dyn Fn(usize) -> Option<usize>) {
        self.selected = match self.selected {
            Some(Sel::Mesh(m)) => remap(m).map(Sel::Mesh),
            other => other,
        };
        self.multi_sel = self.multi_sel.iter().filter_map(|&m| remap(m)).collect();
        self.mesh_anchor = self.mesh_anchor.and_then(remap);
        self.clip_pick = self.clip_pick.and_then(remap);
        self.clip_also = self.clip_also.iter().filter_map(|&m| remap(m)).collect();
        self.mesh_drag = None;
        self.edge_first = None;
        self.pending_edges =
            self.pending_edges.drain().filter_map(|(m, e)| Some((remap(m)?, e))).collect();
        self.deform_paths =
            self.deform_paths.drain().filter_map(|((m, l), p)| Some(((remap(m)?, l), p))).collect();
        self.brush_w = self
            .brush_w
            .drain()
            .filter_map(|((kind, i), w)| match kind {
                1 => Some(((kind, remap(i)?), w)),
                _ => Some(((kind, i), w)),
            })
            .collect();
    }

    /// A Parts palette drop: the rows move (a dragged mesh brings the pick
    /// it is part of) and everything kept per mesh follows the renumbering.
    pub(super) fn palette_move(&mut self, what: Dragged, to: PDrop) {
        let rows: Vec<PRow> = match what {
            Dragged::Parts(p) => p.into_iter().map(PRow::Part).collect(),
            Dragged::Mesh(mi) => self.mesh_pick_with(mi).into_iter().map(PRow::Mesh).collect(),
        };
        let Some(s) = &mut self.session else { return };
        let ids: Vec<String> = s.puppet.model().art_meshes.iter().map(|m| m.id.clone()).collect();
        if !s.edit(|m| ayatsuri_core::palette::move_rows(m, &rows, to)) {
            return;
        }
        let now: std::collections::HashMap<String, usize> = s
            .puppet
            .model()
            .art_meshes
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id.clone(), i))
            .collect();
        log::info!("parts palette: moved {} row(s) to {to:?}", rows.len());
        self.remap_mesh_state(&|i| ids.get(i).and_then(|id| now.get(id).copied()));
    }
    /// The toolbar's right-click menu, wherever on the bar it opens.
    pub(super) fn toolbar_menu(&mut self, ui: &mut Ui) {
        let docked = self.prefs.toolbar_docked;
        if ui
            .button(if docked {
                crate::i18n::tr("Float Toolbar")
            } else {
                crate::i18n::tr("Dock Toolbar")
            })
            .clicked()
        {
            self.prefs.toolbar_docked = !docked;
            self.prefs.save();
            ui.close();
        }
        if !docked && ui.button(crate::i18n::tr("Reset Toolbar Position")).clicked() {
            self.prefs.toolbar_pos = None;
            self.toolbar_reset = true;
            self.prefs.save();
            ui.close();
        }
    }

    pub(super) fn tool_strip(&mut self, ui: &mut Ui) {
        // Mesh Edit brings its own tools in its popup: the strip greys out
        // and points there, so nobody reaches for a tool that does nothing
        let locked = self.mesh_edit.is_some();
        // fixed-width name slot first, so switching tools never resizes the bar
        if !self.prefs.toolbar_docked {
            let (nr, _) = ui.allocate_exact_size(vec2(96.0, 26.0), Sense::hover());
            ui.painter().text(
                nr.left_center() + vec2(2.0, 0.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr(self.tool.label()),
                FontId::proportional(11.0),
                theme::pal().text,
            );
        }
        let bone_group = self.prefs.bones_on().then_some(Tool::BONES);
        let anim_group = (self.workspace == Workspace::Animation).then_some(Tool::ANIMATION);
        for (gi, group) in
            Tool::GROUPS.iter().copied().chain(bone_group).chain(anim_group).enumerate()
        {
            if gi > 0 {
                let (sep, _) = ui.allocate_exact_size(vec2(7.0, 26.0), Sense::hover());
                ui.painter().line_segment(
                    [sep.center() + vec2(0.0, -9.0), sep.center() + vec2(0.0, 9.0)],
                    Stroke::new(1.0, theme::pal().border),
                );
            }
            for &t in group.iter() {
                let active = self.tool == t;
                let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                if active {
                    ui.painter().rect_filled(rect, 5.0, theme::pal().select);
                    ui.painter().rect_stroke(
                        rect,
                        5.0,
                        Stroke::new(1.0, theme::pal().accent),
                        StrokeKind::Inside,
                    );
                } else if resp.hovered() && !locked {
                    ui.painter().rect_filled(rect, 5.0, theme::pal().header);
                }
                let icon_color = match (locked, active) {
                    (true, _) => theme::pal().text_faint.gamma_multiply(0.6),
                    (false, true) => theme::pal().accent,
                    (false, false) => theme::pal().text,
                };
                if t == Tool::Glue {
                    paint_glue_bottle(ui, rect, icon_color);
                } else {
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        t.icon(),
                        FontId::proportional(16.0),
                        icon_color,
                    );
                }
                resp.context_menu(|ui| self.toolbar_menu(ui));
                let resp = if locked {
                    resp.on_hover_text(crate::i18n::tr(
                        "Mesh Edit has its own tools, in its popup; Done or Esc leaves Mesh Edit",
                    ))
                } else {
                    let key = tool_key(t).map(|a| self.sc(a)).unwrap_or_default();
                    if key.is_empty() {
                        resp.on_hover_text(crate::i18n::tr(t.label()))
                    } else {
                        resp.on_hover_text(format!("{} ({key})", crate::i18n::tr(t.label())))
                    }
                };
                if resp.clicked() && !locked {
                    self.choose_tool(t);
                }
            }
        }
    }

    /// A tool picked on the toolbar. Warp and Rotation Deformer open their
    /// creation dialog at once, as Cubism's buttons do; the dialog follows
    /// the selection while it is open, so picking what goes inside can come
    /// before or after.
    pub(super) fn choose_tool(&mut self, t: Tool) {
        self.tool = t;
        if matches!(t, Tool::WarpCreate | Tool::RotationCreate) && self.session.is_some() {
            self.pending_create = Some((t == Tool::WarpCreate, None));
        }
    }
}
