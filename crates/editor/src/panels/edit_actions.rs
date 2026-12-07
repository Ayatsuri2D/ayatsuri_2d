// Edits on the selection: keys, skins, solo, Mesh Edit, automatic meshes and parameter deletion.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

use super::*;

/// Where the toolbar and menu put keys on each picked parameter.
#[derive(Clone, Copy)]
pub(super) enum KeysAt {
    MinMax,
    MinDefaultMax,
    Current,
}

impl EditorUi {
    // ---- Parameter palette -------------------------------------------------

    pub(crate) fn edit_target(&self) -> Option<(ayatsuri_core::edit::Target, String)> {
        let s = self.session.as_ref()?;
        match self.selected? {
            Sel::Mesh(i) => Some((ayatsuri_core::edit::Target::ArtMesh(i), s.mesh_name(i))),
            Sel::Deformer(i) => Some((
                ayatsuri_core::edit::Target::Deformer(i),
                s.puppet.model().deformers.get(i).map(|d| d.id.clone()).unwrap_or_default(),
            )),
            Sel::Part(i) => Some((
                ayatsuri_core::edit::Target::Part(i),
                s.puppet.model().parts.get(i).map(|q| q.id.clone()).unwrap_or_default(),
            )),
            Sel::Parameter(_) => None,
        }
    }

    /// Add keys on the selected parameter to every selected object (the
    /// whole mesh pick, as Cubism does), as one undo step.
    pub(super) fn add_keys_to_selection(&mut self, values: Vec<f32>) {
        let Some(param) = self.sel_param else {
            log::warn!("select a parameter before adding keys");
            return;
        };
        self.add_keys_on(vec![(param, values)]);
    }

    /// The toolbar and menu keys: on every picked parameter (Ctrl or Shift
    /// click), each at its own min, default, max or current value.
    pub(super) fn add_keys_on_picked(&mut self, at: KeysAt) {
        let Some(param) = self.sel_param else {
            log::warn!("select a parameter before adding keys");
            return;
        };
        let Some(s) = &self.session else { return };
        let plan = self
            .picked_with(param)
            .into_iter()
            .filter_map(|pi| {
                let p = s.puppet.model().parameters.get(pi)?;
                let values = match at {
                    KeysAt::MinMax => vec![p.min, p.max],
                    KeysAt::MinDefaultMax => vec![p.min, p.default, p.max],
                    KeysAt::Current => vec![s.puppet.value(pi)],
                };
                Some((pi, values))
            })
            .collect();
        self.add_keys_on(plan);
    }

    fn add_keys_on(&mut self, plan: Vec<(usize, Vec<f32>)>) {
        let targets = self.param_targets();
        if targets.is_empty() {
            log::warn!("select an object before adding keys");
            return;
        }
        // the distinct keys only: Min, Default and Max is two keys on a
        // parameter whose default sits on an end, and the log says which
        let plan: Vec<(usize, Vec<f32>)> =
            plan.into_iter().map(|(pi, v)| (pi, distinct_keys(&v))).collect();
        if let Some(s) = &mut self.session {
            // the shapes before the keys, for objects that take an original
            // shape when a key is added
            let shapes = original::shapes_to_take(
                s,
                &targets,
                ayatsuri_format::model::OriginalHow::KeyAdded,
            );
            let time = original::now();
            let mut counts = vec![0usize; plan.len()];
            s.edit(|m| {
                for &t in &targets {
                    // taken while it has no keys yet, its first key's shape
                    if let Some((_, p)) = shapes.iter().find(|(st, _)| *st == t) {
                        let how = ayatsuri_format::model::OriginalHow::KeyAdded;
                        ayatsuri_core::original::record(m, t, p.clone(), how, time);
                    }
                    for ((param, values), n) in plan.iter().zip(&mut counts) {
                        *n += ayatsuri_core::edit::add_keys(m, t, *param, values) as usize;
                    }
                }
                counts.iter().any(|&n| n > 0)
            });
            for ((param, values), n) in plan.iter().zip(counts) {
                if n == 0 {
                    continue;
                }
                let (pid, on_end) = s
                    .puppet
                    .model()
                    .parameters
                    .get(*param)
                    .map(|p| (p.id.clone(), default_on_end(p.min, p.default, p.max)))
                    .unwrap_or_default();
                let list = values.iter().map(|v| format!("{v}")).collect::<Vec<_>>().join(" and ");
                match on_end.filter(|_| values.len() == 2) {
                    Some(end) => log::info!(
                        "added keys at {list} on {pid} for {n} object(s); the default sits on the {end}"
                    ),
                    None => log::info!("added keys at {list} on {pid} for {n} object(s)"),
                }
            }
        }
    }

    /// Delete the key at each picked parameter's value from every selected
    /// object, as one undo step.
    pub(super) fn delete_key_on_selection(&mut self) {
        let targets = self.param_targets();
        let Some(param) = self.sel_param else { return };
        let params = self.picked_with(param);
        if let Some(s) = &mut self.session {
            let at: Vec<(usize, f32)> = params.iter().map(|&p| (p, s.puppet.value(p))).collect();
            let mut n = 0;
            s.edit(|m| {
                for &t in &targets {
                    for &(p, v) in &at {
                        n += ayatsuri_core::edit::delete_key(m, t, p, v) as usize;
                    }
                }
                n > 0
            });
            if n > 0 {
                let near = at.iter().map(|(_, v)| format!("{v:.3}")).collect::<Vec<_>>().join(", ");
                log::info!("deleted {n} key(s) near {near}");
            } else if targets.is_empty() {
                log::warn!("Delete Keyform: select the objects whose key to delete first");
            } else {
                log::warn!("Delete Keyform: the selected objects have no keys on this parameter");
            }
        }
    }

    pub(super) fn unbind_selection(&mut self) {
        let Some((target, name)) = self.edit_target() else { return };
        let Some(param) = self.sel_param else { return };
        let params = self.picked_with(param);
        if let Some(s) = &mut self.session {
            let model = s.puppet.model();
            let defaults: Vec<(usize, f32)> = params
                .iter()
                .map(|&p| (p, model.parameters.get(p).map(|q| q.default).unwrap_or(0.0)))
                .collect();
            let mut n = 0;
            s.edit(|m| {
                for &(p, default) in &defaults {
                    n += ayatsuri_core::edit::delete_binding(m, target, p, default) as usize;
                }
                n > 0
            });
            if n > 0 {
                log::info!("removed {n} binding(s) for {name}");
            }
        }
    }

    /// Meshes the next deformer wraps: the lasso set, or the single pick.
    /// The selected mesh and its deform path at the current edit level
    /// (or the other one), root to tip, when it has two points or more.
    pub(super) fn skin_path(&self) -> Option<(usize, Vec<SkinPin>)> {
        let Some(Sel::Mesh(mi)) = self.selected else { return None };
        let level = self.edit_level.max(2);
        let pins = [level, 5 - level]
            .iter()
            .filter_map(|&l| self.deform_paths.get(&(mi, l)))
            .find(|p| p.len() >= 2)?;
        Some((mi, pins.iter().map(|p| (p.tri, p.w)).collect()))
    }

    /// Modeling > Skinning > Use Deform Path for Skinning: the selected
    /// mesh becomes a glued chain of pieces on rotation deformers, one per
    /// path point but the tip, with a parameter each (-45 to 45) in a
    /// folder named after the mesh, as Cubism does it.
    pub(super) fn apply_skin(&mut self) {
        let Some((mi, pins)) = self.skin_path() else { return };
        let Some(s) = &mut self.session else { return };
        let name = s.mesh_name(mi);
        let base: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let base = format!("Param{}Skin", if base.is_empty() { "Mesh".into() } else { base });
        let mut made = None;
        let mut failed = None;
        s.edit(|m| match ayatsuri_core::skin::skin_from_pins(m, mi, &pins, 45.0, &base) {
            Ok(r) => {
                made = Some(r);
                true
            }
            Err(e) => {
                failed = Some(e);
                false
            }
        });
        if let Some(e) = failed {
            log::warn!("skinning {name}: {}", skin_dialog::skin_error(e));
            return;
        }
        let Some(made) = made else { return };
        for (k, _) in made.params.iter().enumerate() {
            s.param_names.push(format!("{name} {}", k + 1));
        }
        s.groups.push(crate::session::ParamGroup {
            name: name.clone(),
            params: made.params.clone(),
            open: true,
            color: None,
        });
        // the path became the deformers
        self.deform_paths.retain(|(m, _), _| *m != mi);
        self.selected = made.deformers.first().map(|&d| Sel::Deformer(d));
        log::info!(
            "skinned {name}: {} pieces on {} rotation deformers, {} parameters",
            made.pieces.len(),
            made.deformers.len(),
            made.params.len()
        );
    }

    /// Cubism's Solo on or off. On, it takes the selection: meshes, every
    /// mesh inside a selected part, and every mesh under a selected
    /// deformer, however deep.
    pub(super) fn toggle_solo(&mut self) {
        let Some(s) = &self.session else { return };
        if s.solo.is_some() {
            if let Some(s) = &mut self.session {
                s.solo = None;
            }
            log::info!("solo off");
            return;
        }
        let model = s.puppet.model();
        let mut meshes: std::collections::HashSet<usize> =
            self.selection_meshes().into_iter().collect();
        let mut parts = self.part_pick.clone();
        if let Some(Sel::Part(p)) = self.selected {
            parts.push(p);
        }
        let under_deformer = match self.selected {
            Some(Sel::Deformer(d)) => meshes_under_deformer(model, d),
            _ => Vec::new(),
        };
        for (mi, m) in model.art_meshes.iter().enumerate() {
            let in_part = m.parent_part.is_some_and(|q| {
                parts.iter().any(|&p| ayatsuri_core::palette::within(model, q as usize, p))
            });
            let under = under_deformer.contains(&mi);
            if in_part || under {
                meshes.insert(mi);
            }
        }
        if meshes.is_empty() {
            set_notice(&mut self.notice, crate::i18n::tr("Select what to solo first."));
            return;
        }
        let ids: std::collections::HashSet<String> = meshes
            .iter()
            .filter_map(|&mi| model.art_meshes.get(mi).map(|m| m.id.clone()))
            .collect();
        log::info!("solo on: {} mesh(es)", ids.len());
        if let Some(s) = &mut self.session {
            s.solo = Some(ids);
        }
    }

    pub(super) fn selection_meshes(&self) -> Vec<usize> {
        if !self.multi_sel.is_empty() {
            self.multi_sel.clone()
        } else if let Some(Sel::Mesh(mi)) = self.selected {
            vec![mi]
        } else {
            Vec::new()
        }
    }

    /// Ask for the next animation frame, honouring the FPS cap from the
    /// performance settings on low end machines.
    ///
    /// Frames keep a steady beat: each is due one period after the last
    /// one's slot, not after the last frame finished, so the build time and
    /// the wait for the screen do not stack up and the rate holds at the
    /// cap. A frame that runs late starts a new beat instead of rushing.
    pub(super) fn request_anim(&self, ctx: &egui::Context) {
        pace_anim(&self.anim_wanted, ctx);
    }

    /// The frame limiter: while something animates under an FPS cap, a
    /// frame that comes early sleeps to its slot, one period after the last
    /// one's, so playback and physics run at a steady rate instead of
    /// whenever a timer happens to fire. Frames a person causes (a click, a
    /// drag) and an editor at rest never wait.
    pub(super) fn limit_frame(&mut self) {
        // the beat lasts while each frame asks for the next
        if !self.anim_wanted.replace(false) || self.prefs.fps_cap == 0 {
            self.anim_slot = None;
            return;
        }
        let period = std::time::Duration::from_secs_f32(1.0 / self.prefs.fps_cap as f32);
        let now = std::time::Instant::now();
        let slot = match self.anim_slot {
            Some(prev) if prev + period > now => {
                std::thread::sleep(prev + period - now);
                prev + period
            }
            // the first frame of a beat, or a late one: a new beat from now
            // rather than rushing to catch up
            _ => now,
        };
        self.anim_slot = Some(slot);
    }

    /// The shortcut for an action: the user's remap when one is saved, the
    /// Cubism-style default otherwise.
    pub(crate) fn bound(&self, action: &str) -> egui::KeyboardShortcut {
        if let Some((_, text)) = self.prefs.keybinds.iter().find(|(a, _)| a == action)
            && let Some(sc) = parse_shortcut(text)
        {
            return sc;
        }
        KEY_ACTIONS
            .iter()
            .find(|(_, a, ..)| *a == action)
            .map(|(_, _, _, m, k)| egui::KeyboardShortcut::new(*m, *k))
            .unwrap_or(egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::F35))
    }

    /// Rebuild the mesh as a regular grid over its texture alpha, the way
    /// Cubism's auto mesh presets do. Spacing and margin are texture pixels.
    /// The meshes a mesh action works on: the one being edited, else the
    /// selection.
    /// Start Mesh Edit on `mi`, with the rest of the mesh pick along when
    /// `mi` is in it; `solo` hides everything else until it ends.
    pub(super) fn enter_mesh_edit(&mut self, mi: usize, solo: bool) {
        self.mesh_edit = Some(mi);
        self.mesh_edit_also = mesh_pick_others(&self.multi_sel, mi);
        self.mesh_drag = None;
        let Some(s) = &mut self.session else { return };
        self.mesh_snapshot = Some(s.puppet.model().clone());
        if solo {
            let ids: std::collections::HashSet<String> = std::iter::once(mi)
                .chain(self.mesh_edit_also.iter().copied())
                .filter_map(|m| s.puppet.model().art_meshes.get(m).map(|a| a.id.clone()))
                .collect();
            self.mesh_edit_solo = Some(s.solo.replace(ids));
        }
        if !self.mesh_edit_also.is_empty() {
            log::info!("Mesh Edit on {} meshes", self.mesh_edit_also.len() + 1);
        }
    }

    /// Every mesh in the Mesh Edit session, the one edited first.
    pub(super) fn mesh_edit_set(&self) -> Vec<usize> {
        self.mesh_edit.into_iter().chain(self.mesh_edit_also.iter().copied()).collect()
    }

    pub(super) fn action_targets(&self) -> Vec<usize> {
        match self.mesh_edit {
            Some(mi) => vec![mi],
            None => self.selection_meshes(),
        }
    }

    pub(super) fn run_mesh_action(&mut self, action: MeshAction) {
        let targets = self.action_targets();
        match action {
            // Auto Mesh covers every mesh in a Mesh Edit session
            MeshAction::AutoMesh if self.mesh_edit.is_some() => {
                self.auto_mesh_many(&self.mesh_edit_set())
            }
            MeshAction::AutoMesh => self.auto_mesh_many(&targets),
            MeshAction::Reset => {
                let Some(s) = &mut self.session else { return };
                let originals: Vec<(usize, Vec<f32>, Vec<u16>)> = targets
                    .iter()
                    .filter_map(|&mi| {
                        s.original_meshes.get(mi).map(|(u, i)| (mi, u.clone(), i.clone()))
                    })
                    .collect();
                if s.edit(|m| {
                    let mut any = false;
                    for (mi, uvs, idx) in &originals {
                        any |= ayatsuri_core::edit::remesh(m, *mi, uvs, idx);
                    }
                    any
                }) {
                    self.pending_edges.clear();
                    log::info!("mesh reset to its original form on {} mesh(es)", originals.len());
                }
            }
            MeshAction::Clear => {
                let Some(s) = &mut self.session else { return };
                let cleared = s.edit(|m| {
                    let mut any = false;
                    for &mi in &targets {
                        let n = m.art_meshes.get(mi).map_or(0, |a| a.vertex_count as usize);
                        let all: Vec<usize> = (0..n).collect();
                        any |= ayatsuri_core::edit::delete_vertices(m, mi, &all);
                    }
                    any
                });
                if cleared {
                    for &mi in &targets {
                        self.pending_edges.remove(&mi);
                    }
                    self.edge_first = None;
                    self.mesh_picked.clear();
                    log::info!(
                        "mesh cleared on {} mesh(es): place points on the art",
                        targets.len()
                    );
                }
            }
            MeshAction::AutoConnect => {
                let rebuild = self.connect_rebuild;
                let protect = self.connect_protect;
                let Some(s) = &mut self.session else { return };
                // the texture pages the targets use, for the edge protection
                let pages: Vec<(usize, Option<ayatsuri_render::TexData>)> = targets
                    .iter()
                    .map(|&mi| {
                        let tex = s.puppet.model().art_meshes.get(mi).map(|m| m.texture as usize);
                        (mi, tex.and_then(|t| s.preview_tex.get(t).cloned()))
                    })
                    .collect();
                let mut added = 0;
                let lines: Vec<Vec<(u16, u16)>> = pages
                    .iter()
                    .map(|(mi, _)| self.pending_edges.get(mi).cloned().unwrap_or_default())
                    .collect();
                s.edit(|m| {
                    for ((mi, page), lines) in pages.iter().zip(&lines) {
                        let solid = |u: f32, v: f32| -> bool {
                            let Some(t) = page else { return true };
                            let x =
                                ((u * t.width as f32) as i64).clamp(0, t.width as i64 - 1) as usize;
                            let y = ((v * t.height as f32) as i64).clamp(0, t.height as i64 - 1)
                                as usize;
                            t.rgba.get((y * t.width as usize + x) * 4 + 3).copied().unwrap_or(255)
                                > 8
                        };
                        let opaque: Option<&dyn Fn(f32, f32) -> bool> =
                            protect.then_some(&solid as &dyn Fn(f32, f32) -> bool);
                        added += ayatsuri_core::edit::auto_connect(m, *mi, rebuild, lines, opaque);
                    }
                    added > 0
                });
                // lines that became face edges are done; the rest stay drawn
                for &mi in &targets {
                    if let Some(list) = self.pending_edges.get_mut(&mi) {
                        list.retain(|&(x, y)| {
                            !ayatsuri_core::edit::has_edge(s.puppet.model(), mi, x, y)
                        });
                    }
                }
                log::info!("auto connect: {added} face(s) on {} mesh(es)", targets.len());
            }
            MeshAction::Divide => {
                let Some(s) = &mut self.session else { return };
                if s.edit(|m| {
                    let mut any = false;
                    for &mi in &targets {
                        any |= ayatsuri_core::edit::subdivide4(m, mi);
                    }
                    any
                }) {
                    log::info!("mesh 4 division on {} mesh(es)", targets.len());
                }
            }
            MeshAction::Bind => {
                let sel = self.selection_meshes();
                let (Some(&a), Some(&b)) = (sel.first(), sel.get(1)) else {
                    log::warn!("bind glue: select the two meshes to glue (lasso or Ctrl+click)");
                    return;
                };
                let tol_px = self.glue_tolerance;
                let Some(s) = &mut self.session else { return };
                let ppu = s.puppet.model().canvas.pixels_per_unit.max(1e-3);
                let (Some(wa), Some(wb)) = (
                    s.puppet.mesh_geometry(a).map(|g| g.positions.to_vec()),
                    s.puppet.mesh_geometry(b).map(|g| g.positions.to_vec()),
                ) else {
                    return;
                };
                let mut result = None;
                s.edit(|m| {
                    result = ayatsuri_core::edit::bind_glue(m, a, b, &wa, &wb, tol_px / ppu);
                    result.is_some()
                });
                // bound points become one point: each pair meets in the
                // middle at rest, the art sliding under them, so gluing
                // changes nothing on screen (Cubism binds only points that
                // already overlap; the bind distance here lets near misses
                // in, and this closes them)
                if let Some((gi, n)) = result {
                    let model = s.puppet.model();
                    let pairs: Vec<(usize, usize)> = model
                        .glues
                        .get(gi)
                        .map(|g| {
                            let flipped = g.art_mesh_a as usize == b;
                            g.indices
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .rev()
                                .take(n)
                                .map(|&[x, y]| {
                                    if flipped {
                                        (y as usize, x as usize)
                                    } else {
                                        (x as usize, y as usize)
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let values: Vec<f32> =
                        (0..model.parameters.len()).map(|i| s.puppet.value(i)).collect();
                    // a vertex's own place in its parent's space, for the delta
                    let local = |mi: usize, vi: usize| -> Option<(Option<u32>, f32, f32)> {
                        let am = model.art_meshes.get(mi)?;
                        let k = ayatsuri_core::keyform::keyform_at(
                            model,
                            ayatsuri_core::edit::Target::ArtMesh(mi),
                            &values,
                        )
                        .unwrap_or(0);
                        let at = k * am.vertex_count as usize * 2 + vi * 2;
                        Some((
                            am.parent_deformer,
                            *am.positions.get(at)?,
                            *am.positions.get(at + 1)?,
                        ))
                    };
                    // mesh, vertex, parent-space delta, texture coordinate
                    type Move = (usize, usize, f32, f32, (f32, f32));
                    let mut moves: Vec<Move> = Vec::new();
                    for (ia, ib) in pairs {
                        let at =
                            |w: &[f32], i: usize| Some(pos2(*w.get(i * 2)?, *w.get(i * 2 + 1)?));
                        let (Some(fa), Some(fb)) = (at(&wa, ia), at(&wb, ib)) else { continue };
                        let mid = pos2((fa.x + fb.x) * 0.5, (fa.y + fb.y) * 0.5);
                        for (mi, vi, from) in [(a, ia, fa), (b, ib, fb)] {
                            let (wdx, wdy) = (mid.x - from.x, mid.y - from.y);
                            if wdx.abs() + wdy.abs() < 1e-7 {
                                continue;
                            }
                            let Some((parent, px, py)) = local(mi, vi) else { continue };
                            let (dx, dy) = parent_delta(&s.puppet, parent, px, py, wdx, wdy);
                            if let Some(uv) = uv_near(&s.puppet, mi, mid) {
                                moves.push((mi, vi, dx, dy, uv));
                            }
                        }
                    }
                    if !moves.is_empty() {
                        s.amend(|m| {
                            let mut any = false;
                            for &(mi, vi, dx, dy, uv) in &moves {
                                any |= ayatsuri_core::edit::slide_vertex(m, mi, vi, dx, dy, uv);
                            }
                            any
                        });
                    }
                }
                match result {
                    Some((gi, n)) => {
                        log::info!("glue {gi}: bound {n} overlapping point pair(s)");
                        self.selected_glue = Some(gi);
                        self.tool = Tool::Glue;
                    }
                    None => log::warn!(
                        "bind glue: no points of the two meshes overlap within {tol_px} px; add points at the same spots in both, or raise the bind distance"
                    ),
                }
            }
            MeshAction::Unbind => {
                let sel = self.selection_meshes();
                let Some(s) = &mut self.session else { return };
                let doomed: Vec<usize> = match self.selected_glue {
                    Some(gi) => vec![gi],
                    None => s
                        .puppet
                        .model()
                        .glues
                        .iter()
                        .enumerate()
                        .filter(|(_, g)| {
                            sel.contains(&(g.art_mesh_a as usize))
                                && sel.contains(&(g.art_mesh_b as usize))
                        })
                        .map(|(i, _)| i)
                        .collect(),
                };
                if doomed.is_empty() {
                    log::warn!("unbind glue: no glue between the selected meshes");
                    return;
                }
                if s.edit(|m| {
                    // highest first, so earlier indices stay put
                    let mut any = false;
                    for &gi in doomed.iter().rev() {
                        any |= ayatsuri_core::edit::unbind_glue(m, gi);
                    }
                    any
                }) {
                    log::info!("unbound {} glue(s)", doomed.len());
                    self.selected_glue = None;
                }
            }
        }
    }

    /// One mesh's new triangulation from its texture's alpha, or why not.
    pub(super) fn auto_mesh_data(&self, mi: usize) -> Result<(Vec<f32>, Vec<u16>), String> {
        let o = &self.tool_opts.auto;
        let s = self.session.as_ref().ok_or("no model open")?;
        let am = s.puppet.model().art_meshes.get(mi).ok_or("mesh is gone")?;
        let png = s.texture_pngs.get(am.texture as usize).ok_or("mesh has no texture")?;
        let img = image::load_from_memory(png)
            .map_err(|e| format!("texture decode failed: {e}"))?
            .to_rgba8();
        let bbox = |uvs: &[f32]| {
            let b = uvs
                .as_chunks::<2>()
                .0
                .iter()
                .fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |(a, b, c, d), &[u, v]| {
                    (a.min(u), b.min(v), c.max(u), d.max(v))
                });
            (b.0 <= b.2 && b.1 <= b.3).then_some(b)
        };
        // the layer's own box, where its art was imported (or last packed),
        // never where its points happen to be now: the old mesh is ignored
        let art_box = |i: usize| {
            s.original_meshes
                .get(i)
                .and_then(|(uvs, _)| bbox(uvs))
                .or_else(|| s.puppet.model().art_meshes.get(i).and_then(|m| bbox(&m.uvs)))
        };
        let (u0, v0, u1, v1) = art_box(mi).ok_or("mesh has no extent")?;
        // Cubism gives margins for a 1024px texture and scales them with it
        let k = img.width().max(img.height()) as f32 / 1024.0;
        let params = ayatsuri_core::automesh::Params {
            outline_spacing: o.interval_outside.clamp(4.0, 512.0),
            inner_spacing: o.interval_inside.clamp(4.0, 512.0),
            margin: (o.margin_outside * k).clamp(0.0, 256.0),
            inner_margin: (o.margin_inside * k).clamp(0.0, 256.0),
            min_margin: (o.min_margin * k).clamp(0.0, 256.0),
            min_points: o.min_points.clamp(3, 64) as usize,
            threshold: o.alpha,
            style: if o.face {
                ayatsuri_core::automesh::Style::Face
            } else {
                ayatsuri_core::automesh::Style::Lattice
            },
        };
        // room for the outline's margin: each side grows over the page's
        // empty space, stopping two pixels short of the other layers' art
        let (pw, ph) = (img.width() as f32, img.height() as f32);
        let others: Vec<(f32, f32, f32, f32)> = s
            .puppet
            .model()
            .art_meshes
            .iter()
            .enumerate()
            .filter(|(i, m)| *i != mi && m.texture == am.texture)
            .filter_map(|(i, _)| art_box(i))
            .filter(|b| *b != (u0, v0, u1, v1))
            .collect();
        let (gu, gv) = (2.0 / pw, 2.0 / ph);
        let (ru, rv) = ((params.margin + 2.0) / pw, (params.margin + 2.0) / ph);
        let mut room = (u0, v0, u1, v1);
        let across_v = |o: &(f32, f32, f32, f32), r: &(f32, f32, f32, f32)| o.1 < r.3 && o.3 > r.1;
        let across_u = |o: &(f32, f32, f32, f32), r: &(f32, f32, f32, f32)| o.0 < r.2 && o.2 > r.0;
        let mut left = (u0 - ru).max(0.0);
        let mut right = (u1 + ru).min(1.0);
        for o in others.iter().filter(|o| across_v(o, &room)) {
            if o.2 <= u0 {
                left = left.max(o.2 + gu);
            }
            if o.0 >= u1 {
                right = right.min(o.0 - gu);
            }
        }
        room.0 = left.min(u0);
        room.2 = right.max(u1);
        let mut top = (v0 - rv).max(0.0);
        let mut bottom = (v1 + rv).min(1.0);
        for o in others.iter().filter(|o| across_u(o, &room)) {
            if o.3 <= v0 {
                top = top.max(o.3 + gv);
            }
            if o.1 >= v1 {
                bottom = bottom.min(o.1 - gv);
            }
        }
        room.1 = top.min(v0);
        room.3 = bottom.max(v1);
        let started = std::time::Instant::now();
        let alpha_at = |x: u32, y: u32| img.get_pixel_checked(x, y).map_or(0, |p| p.0[3]);
        let out = ayatsuri_core::automesh::for_patch(
            &alpha_at,
            (img.width(), img.height()),
            (u0, v0, u1, v1),
            room,
            &params,
        )
        .ok_or("no opaque pixels in this layer's art")?;
        log::debug!(
            "auto mesh {mi}: {} points, {} triangles in {:.0} ms",
            out.0.len() / 2,
            out.1.len() / 3,
            started.elapsed().as_secs_f32() * 1000.0
        );
        Ok(out)
    }

    /// Re-mesh every given mesh from its artwork, as a single undo step.
    pub(super) fn auto_mesh_many(&mut self, meshes: &[usize]) {
        let mut jobs = Vec::new();
        for &mi in meshes {
            match self.auto_mesh_data(mi) {
                Ok(job) => jobs.push((mi, job)),
                Err(e) => log::warn!("auto mesh skipped mesh {mi}: {e}"),
            }
        }
        if jobs.is_empty() {
            return;
        }
        // a mesh cleared in Mesh Edit is placed on the mesh as it was then
        let reference = self.mesh_art.as_ref().map(|a| (a.mesh, a.reference.clone()));
        let Some(s) = &mut self.session else { return };
        let (verts, tris) =
            jobs.iter().fold((0, 0), |(v, t), (_, (uv, ix))| (v + uv.len() / 2, t + ix.len() / 3));
        if s.edit(|m| {
            let mut any = false;
            for (mi, (uvs, idx)) in &jobs {
                let r = reference.as_ref().filter(|r| r.0 == *mi).map(|r| &r.1);
                any |= ayatsuri_core::edit::remesh_from(m, *mi, r, uvs, idx);
            }
            any
        }) {
            log::info!("auto mesh: {} mesh(es), {verts} vertices, {tris} triangles", jobs.len());
        }
    }

    pub(super) fn auto_mesh(&mut self, mi: usize) {
        self.auto_mesh_many(&[mi]);
    }

    /// Delete a parameter; one still in use asks first whether to unbind it
    /// everywhere (see `delete_parameter_unbinding`).
    pub(super) fn delete_parameter(&mut self, pi: usize) {
        let Some(s) = &mut self.session else { return };
        let (objects, physics) = ayatsuri_core::edit::param_users(s.puppet.model(), pi);
        if objects + physics > 0 {
            self.pmenu.delete_ask = Some((pi, objects, physics));
            return;
        }
        if !s.edit(|m| ayatsuri_core::edit::delete_parameter(m, pi)) {
            log::warn!("parameter could not be deleted");
            return;
        }
        self.after_parameter_deleted(pi);
    }

    /// Unbind a parameter from everything that uses it, then delete it, as
    /// one undo step.
    pub(super) fn delete_parameter_unbinding(&mut self, pi: usize) {
        let Some(s) = &mut self.session else { return };
        let done = s.edit(|m| {
            ayatsuri_core::edit::unbind_parameter_everywhere(m, pi);
            ayatsuri_core::edit::delete_parameter(m, pi)
        });
        if !done {
            log::warn!("parameter could not be deleted");
            return;
        }
        self.after_parameter_deleted(pi);
    }

    /// The palette's own bookkeeping once a parameter is gone.
    pub(super) fn after_parameter_deleted(&mut self, pi: usize) {
        let Some(s) = &mut self.session else { return };
        if pi < s.param_names.len() {
            s.param_names.remove(pi);
        }
        if pi < s.param_colors.len() {
            s.param_colors.remove(pi);
        }
        s.key_colors.retain(|e| e.0 != pi);
        for e in &mut s.key_colors {
            if e.0 > pi {
                e.0 -= 1;
            }
        }
        for g in &mut s.groups {
            g.params.retain(|&p| p != pi);
            for p in &mut g.params {
                if *p > pi {
                    *p -= 1;
                }
            }
        }
        s.combined.retain(|&(a, b)| a != pi && b != pi);
        for pair in &mut s.combined {
            if pair.0 > pi {
                pair.0 -= 1;
            }
            if pair.1 > pi {
                pair.1 -= 1;
            }
        }
        self.sel_param = None;
        log::info!("parameter deleted");
    }
}
