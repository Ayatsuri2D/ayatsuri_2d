// The canvas: drawing the model and every tool's interaction on it.
//
// Methods of `EditorUi` moved out of panels.rs as they were; the state
// they work on stays in `EditorUi` there.

mod mirror_twin;

use super::*;

/// What every layer of the view shares for one frame: where the canvas page
/// sits on screen, the pointer's interaction with the view, and the painter.
#[derive(Clone, Copy)]
pub(super) struct Scene<'a> {
    /// The view area, without the zoom strip.
    pub(super) view: Rect,
    pub(super) c: ayatsuri_format::model::Canvas,
    /// Where canvas pixel (0, 0) lands on screen, and screen pixels per canvas pixel.
    pub(super) origin: Pos2,
    pub(super) scale: f32,
    /// Mirror Edit's axis on screen, when it is on, and how close counts as on it.
    mirror_x: Option<f32>,
    mirror_tol: f32,
    /// Space (or the middle button) held: the pointer pans instead of editing.
    pub(super) space: bool,
    pub(super) resp: &'a egui::Response,
    pub(super) vp: &'a egui::Painter,
}

impl Scene<'_> {
    /// A model-space point on screen.
    pub(super) fn to_screen(self, x: f32, y: f32) -> Pos2 {
        let px = self.c.origin_x + x * self.c.pixels_per_unit;
        let py = self.c.origin_y + y * self.c.pixels_per_unit;
        pos2(self.origin.x + px * self.scale, self.origin.y + py * self.scale)
    }
}

/// One edit Mesh Edit asks for in a frame, applied after the handles drew.
enum MeshOp {
    Move(usize, usize, f32, f32),
    /// Mesh Edit's move: the vertex slides over the art (new uv).
    Slide(usize, usize, f32, f32, (f32, f32)),
    /// Several points moved in one undo step (a point and its
    /// mirror): each slides over the art when its uv is known.
    SlideMany(usize, Vec<PointMove>),
    Add(usize, usize, [f32; 3], Option<(f32, f32)>),
    /// A point placed by weights on three others, optionally
    /// closing a face onto an edge, with lines to `links`; `follow`
    /// makes it the start of the next line.
    AddFree(usize, [usize; 3], [f32; 3], Option<(u16, u16)>, Vec<u16>, bool),
    /// The same, placed on the mesh as it was on entering Mesh Edit.
    AddRef(usize, [usize; 3], [f32; 3], Option<(u16, u16)>, Vec<u16>, bool),
    Connect(usize, u16, u16),
    Cut(usize, u16, u16),
    /// The cut tool's sweep: every edge and line it crossed.
    CutMany(usize, Vec<(u16, u16)>),
    EraseMany(usize, Vec<usize>),
    Del(usize, usize),
    Paste(usize, Vec<ayatsuri_core::edit::PastedPoint>, Vec<[usize; 3]>),
}

impl EditorUi {
    // ---- View ----------------------------------------------------------------

    /// The view area: gray surround, the white canvas page, the puppet, and
    /// the zoom strip along the bottom, Cubism-style.
    pub(super) fn viewport(&mut self, ui: &mut Ui, content: Rect) {
        let painter = ui.painter_at(content);
        let view_bg = self.prefs.view_bg_color().unwrap_or(theme::pal().canvas_bg);
        painter.rect_filled(content, 0.0, view_bg);

        let strip_h = 26.0;
        let view = Rect::from_min_max(content.min, pos2(content.max.x, content.max.y - strip_h));
        // shortcut hints for the canvas menu, read before the session is held
        let menu_sc: Vec<(&'static str, String)> = [
            "mesh-edit",
            "auto-connect",
            "rename",
            "select-parent",
            "copy-ids",
            "toggle-visible",
            "lock-selected",
            "merge-vertices",
        ]
        .iter()
        .map(|a| (*a, self.sc(a)))
        .collect();

        let Some(s) = &mut self.session else {
            painter.text(
                view.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("操り2D · drop a .moc3 or .model3.json here"),
                FontId::proportional(13.0),
                theme::pal().text_faint,
            );
            return;
        };

        // space + drag pans, with the grab cursor; middle drag always pans
        let space = ui.ctx().input(|i| i.key_down(egui::Key::Space));
        let resp = ui.interact(view, egui::Id::new("view-nav"), Sense::click_and_drag());
        let cursor_before = ui.ctx().output(|o| o.cursor_icon);
        if space && resp.hovered() {
            ui.ctx().set_cursor_icon(if resp.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        if space && resp.dragged() {
            self.space_dragged = true;
        }
        let middle = ui.ctx().input(|i| i.pointer.middle_down());
        if resp.dragged() && (space || middle) {
            self.view_pan += resp.drag_delta();
        }
        // a middle drag only pans: from here on the tools treat it like a
        // Space drag and leave the model alone
        let space = space || middle || resp.dragged_by(egui::PointerButton::Middle);
        if resp.secondary_clicked() {
            self.ctx_click = resp.interact_pointer_pos();
            self.ctx_mesh_list = ui.ctx().input(|i| i.modifiers.command);
            self.ctx_layers = match self.ctx_click {
                Some(p) if self.mesh_edit.is_none() => {
                    let c = s.puppet.model().canvas;
                    let (origin, scale) = view_origin_scale(view, c, self.view_zoom, self.view_pan);
                    let ux = ((p.x - origin.x) / scale - c.origin_x) / c.pixels_per_unit;
                    let uy = ((p.y - origin.y) / scale - c.origin_y) / c.pixels_per_unit;
                    hits_visible(s, &mut self.pick_alpha, ux, uy, &|m| {
                        self.mesh_locked.contains(&m)
                    })
                }
                _ => Vec::new(),
            };
            self.ctx_tree = match self.ctx_layers.first() {
                Some(&mi) if !self.prefs.def_tree_off => deformer_chain(s.puppet.model(), mi),
                _ => Vec::new(),
            };
        }
        // Cubism's tree: the right-clicked mesh's deformers, root first, then
        // the mesh; a click selects one, Shift+click adds it to the pick
        let tree: Vec<(usize, String, bool)> = self
            .ctx_tree
            .iter()
            .map(|&d| {
                let warp = s.puppet.warp_grid(d).is_some();
                (d, s.deformer_name(d).to_string(), warp)
            })
            .collect();
        let tree_mesh = self.ctx_layers.first().copied().filter(|_| !tree.is_empty());
        let mut pick_def: Option<usize> = None;
        let picked_now = def_group(self.selected, &self.def_pick);
        // what the menu's object items work on: in Mesh Edit its points,
        // else the selected deformer, else the mesh under the click
        let mut canvas_cmd: Option<CanvasCmd> = None;
        let menu_ctx = MenuCtx {
            mesh_edit: self.mesh_edit,
            picked_points: self.mesh_picked.len(),
            deformer: match self.selected {
                Some(Sel::Deformer(d)) => Some((d, s.puppet.warp_grid(d).is_some())),
                _ => None,
            },
            mesh: self.ctx_layers.first().copied().or(match self.selected {
                Some(Sel::Mesh(m)) => Some(m),
                _ => None,
            }),
            shown: self
                .ctx_layers
                .first()
                .is_none_or(|&m| s.mesh_shown.get(m).copied().unwrap_or(true)),
            locked: self.ctx_layers.first().is_some_and(|m| self.mesh_locked.contains(m)),
            sc: menu_sc,
        };
        // every layer drawn under the right-click, front first, so a mesh
        // under another one can be picked without the Part tree
        let layers: Vec<(usize, String)> =
            self.ctx_layers.iter().map(|&mi| (mi, s.mesh_name(mi).to_string())).collect();
        let mut pick_layer = None;
        let mut hover_layer = None;
        let mut hover_def: Option<usize> = None;
        let current = self.selected;
        // a row: its picture, a click picks it, a hover outlines it on the
        // canvas so the right one is easy to tell apart
        let mut list = |ui: &mut Ui, s: &mut Session| {
            for (mi, name) in &layers {
                let r = layer_row(ui, s, *mi, name, current == Some(Sel::Mesh(*mi)));
                if r.hovered() {
                    hover_layer = Some(*mi);
                }
                if r.clicked() {
                    pick_layer = Some(*mi);
                    ui.close();
                }
            }
        };
        resp.context_menu(|ui| {
            if self.ctx_mesh_list {
                if layers.is_empty() {
                    ui.weak(crate::i18n::tr("No art mesh here"));
                }
                list(ui, s);
                return;
            }
            for (depth, (d, name, warp)) in tree.iter().enumerate() {
                let r = ui
                    .horizontal(|ui| {
                        ui.add_space(depth as f32 * 12.0);
                        let (glyph, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        if *warp {
                            paint_warp_glyph(ui, glyph.center());
                        } else {
                            paint_rotation_glyph(ui, glyph.center());
                        }
                        ui.add(egui::Button::selectable(picked_now.contains(d), name))
                    })
                    .inner;
                if r.hovered() {
                    hover_def = Some(*d);
                }
                if r.clicked() {
                    pick_def = Some(*d);
                    ui.close();
                }
            }
            if let Some(mi) = tree_mesh {
                ui.horizontal(|ui| {
                    ui.add_space(tree.len() as f32 * 12.0 + 18.0);
                    ui.weak(s.mesh_name(mi));
                });
                ui.separator();
            }
            canvas_menu_items(ui, &menu_ctx, &mut canvas_cmd);
            if !layers.is_empty() {
                ui.menu_button(crate::i18n::tr("Select Layer"), |ui| list(ui, s));
                ui.separator();
            }
            ui.menu_button(crate::i18n::tr("Guide Line"), |ui| {
                let at = self.ctx_click;
                for (label, which) in [
                    (crate::i18n::tr("Add Horizontal Line"), Some(false)),
                    (crate::i18n::tr("Add Vertical Line"), Some(true)),
                    (crate::i18n::tr("Add Vertical and Horizontal Lines"), None),
                ] {
                    if ui.add_enabled(at.is_some(), egui::Button::new(label)).clicked()
                        && let Some(p) = at
                    {
                        self.pending_guide = Some(GuideCmd::At(which, p));
                        ui.close();
                    }
                }
                if ui.button(crate::i18n::tr("Add Guide Lines in the Center")).clicked() {
                    self.pending_guide = Some(GuideCmd::Center);
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Add a Guide Line at the Selected Vertex")).clicked() {
                    self.pending_guide = Some(GuideCmd::AtVertex);
                    ui.close();
                }
                ui.checkbox(&mut self.show_guides, crate::i18n::tr("Show Guide Lines"));
                ui.checkbox(&mut self.mirror_edit, crate::i18n::tr("Mirror Edit"));
                if ui.button(crate::i18n::tr("Guide Line Settings…")).clicked() {
                    self.show_guide_settings = true;
                    ui.close();
                }
            });
            ui.separator();
            if ui.button(crate::i18n::tr("Fit")).clicked() {
                self.view_zoom = 1.0;
                self.view_pan = Vec2::ZERO;
                ui.close();
            }
            if ui.button(crate::i18n::tr("Reset view")).clicked() {
                self.view_zoom = 1.0;
                self.view_pan = Vec2::ZERO;
                ui.close();
            }
        });
        if let Some(mi) = hover_layer {
            self.palette_hover = Some(Sel::Mesh(mi));
        }
        if let Some(d) = hover_def {
            self.palette_hover = Some(Sel::Deformer(d));
        }
        if let Some(d) = pick_def {
            let shift = ui.ctx().input(|i| i.modifiers.shift);
            canvas_def_pick(
                CanvasPick {
                    model: s.puppet.model(),
                    selected: &mut self.selected,
                    pick: &mut self.def_pick,
                    anchor: &mut self.def_anchor,
                    meshes: &mut self.multi_sel,
                    parts: &mut self.part_pick,
                },
                d,
                shift,
            );
            log::info!("selection: deformer {} from the canvas menu", s.deformer_name(d));
        }
        if canvas_cmd.is_some() {
            self.canvas_cmd = canvas_cmd;
            ui.ctx().request_repaint();
        }
        if let Some(mi) = pick_layer {
            log::info!("selection: {} from the canvas menu", s.mesh_name(mi));
            self.selected = Some(Sel::Mesh(mi));
            self.multi_sel = vec![mi];
        }
        let scroll = ui.ctx().input(|i| if resp.hovered() { i.smooth_scroll_delta.y } else { 0.0 });
        if scroll != 0.0 {
            let pivot = ui.ctx().input(|i| i.pointer.latest_pos()).unwrap_or(view.center());
            (self.view_zoom, self.view_pan) = zoom_about(
                self.view_zoom,
                self.view_pan,
                view.center(),
                pivot,
                (scroll * 0.0015).exp(),
            );
        }

        let c = s.puppet.model().canvas;
        let (cw, ch) = (c.width.max(1.0), c.height.max(1.0));
        let fit = fit_scale(view, c);
        if std::mem::take(&mut self.focus_request) {
            let mut pts: Vec<[f32; 2]> = Vec::new();
            let mut add = |pos: &[f32]| {
                for p in pos.chunks(2) {
                    if let [x, y] = p {
                        pts.push([
                            x * c.pixels_per_unit + c.origin_x,
                            y * c.pixels_per_unit + c.origin_y,
                        ]);
                    }
                }
            };
            match self.selected {
                Some(Sel::Deformer(d)) => {
                    if let Some((g, _, _)) = s.puppet.warp_grid(d) {
                        add(g);
                    }
                }
                _ => {
                    let picked = if !self.multi_sel.is_empty() {
                        self.multi_sel.clone()
                    } else if let Some(Sel::Mesh(m)) = self.selected {
                        vec![m]
                    } else {
                        Vec::new()
                    };
                    for mi in picked {
                        if let Some(g) = s.puppet.mesh_geometry(mi) {
                            add(g.positions);
                        }
                    }
                }
            }
            if !pts.is_empty() {
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for [x, y] in &pts {
                    x0 = x0.min(*x);
                    y0 = y0.min(*y);
                    x1 = x1.max(*x);
                    y1 = y1.max(*y);
                }
                let (w, h) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
                let want = (view.width() * 0.7 / w).min(view.height() * 0.7 / h);
                self.view_zoom = (want / fit).clamp(ZOOM_MIN, ZOOM_MAX);
                let sc = fit * self.view_zoom;
                self.view_pan = vec2(cw / 2.0 - (x0 + x1) / 2.0, ch / 2.0 - (y0 + y1) / 2.0) * sc;
            }
        }
        let (origin, scale) = view_origin_scale(view, c, self.view_zoom, self.view_pan);
        // the mirror axis on screen, when Mirror Edit is on
        // Center of selected vertices, as Cubism's axis position offers
        if std::mem::take(&mut self.mirror_to_pick)
            && let Some(mi) = self.mesh_edit
            && let Some(g) = s.puppet.mesh_geometry(mi)
        {
            let xs: Vec<f32> = self
                .mesh_picked
                .iter()
                .filter_map(|&v| {
                    g.positions.get(v * 2).map(|&x| x * c.pixels_per_unit + c.origin_x)
                })
                .collect();
            if xs.is_empty() {
                set_notice(&mut self.notice, crate::i18n::tr("Pick points first."));
            } else {
                let (lo, hi) =
                    xs.iter().fold((f32::MAX, f32::MIN), |(l, h), &x| (l.min(x), h.max(x)));
                self.mirror_at = Some((lo + hi) / 2.0);
            }
        }
        let mirror_x = self.mirror_edit.then(|| {
            let at = self.mirror_at.unwrap_or_else(|| {
                s.guides
                    .iter()
                    .filter(|g| g.vertical)
                    .map(|g| g.at)
                    .min_by(|a, b| (a - cw * 0.5).abs().total_cmp(&(b - cw * 0.5).abs()))
                    .unwrap_or(cw * 0.5)
            });
            origin.x + at * scale
        });
        let mirror_tol = (3.0 * scale).max(2.0);

        // the canvas page
        let page = Rect::from_min_size(pos2(origin.x, origin.y), vec2(cw * scale, ch * scale));
        let vp = ui.painter_at(view);
        // a hidden mesh can't stay picked
        if self.multi_sel.iter().any(|&m| !mesh_pickable(s, m)) {
            self.multi_sel.retain(|&m| mesh_pickable(s, m));
        }
        if let Some(Sel::Mesh(m)) = self.selected
            && !mesh_pickable(s, m)
        {
            self.selected = self.multi_sel.last().copied().map(Sel::Mesh);
        }
        self.pts.smooth = self.prefs.smooth_drag_seconds();
        self.pts.snap = if self.show_guides && !self.prefs.guide_snap_off {
            s.guides
                .iter()
                .map(|g| {
                    (
                        g.vertical,
                        if g.vertical { origin.x + g.at * scale } else { origin.y + g.at * scale },
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        vp.rect_filled(page, 0.0, self.prefs.canvas_page_color().unwrap_or(theme::pal().canvas));
        if self.show_guide_images {
            paint_guide_images(ui, &vp, s, pos2(origin.x, origin.y), scale, false);
        }

        let to_screen = |x: f32, y: f32| -> Pos2 {
            let px = c.origin_x + x * c.pixels_per_unit;
            let py = c.origin_y + y * c.pixels_per_unit;
            pos2(origin.x + px * scale, origin.y + py * scale)
        };
        let cx =
            Scene { view, c, origin, scale, mirror_x, mirror_tol, space, resp: &resp, vp: &vp };

        if let Some(mi) = self.mesh_edit
            && ayatsuri_core::edit::art_path_of(s.puppet.model(), mi).is_some()
        {
            self.mesh_edit = None;
            self.mesh_snapshot = None;
            self.tool = Tool::ArtPath;
            self.selected = Some(Sel::Mesh(mi));
            self.art_draft = None;
            log::info!(
                "{} is an ArtPath: its points are edited with the ArtPath tool",
                s.mesh_name(mi)
            );
        }
        if self.mesh_edit.is_none() {
            s.drop_full_textures();
        }
        self.draw_model(ui, &cx);
        let Some(s) = &mut self.session else { return };

        if self.show_guide_images {
            paint_guide_images(ui, &vp, s, pos2(origin.x, origin.y), scale, true);
        }
        // the 3D Rotation Expression pivot: a crosshair the rigger drags
        if let Some(dlg) = &mut self.rotate3d_dlg {
            let (px, py) = dlg.pivot;
            let at = pos2(origin.x + px * scale, origin.y + py * scale);
            let grab = Rect::from_center_size(at, vec2(20.0, 20.0));
            let resp = ui.interact(grab, egui::Id::new("rotate3d-pivot"), Sense::drag());
            if resp.dragged() {
                let d = resp.drag_delta();
                dlg.pivot.0 += d.x / scale;
                dlg.pivot.1 += d.y / scale;
            }
            let ink = theme::pal().accent;
            let w = if resp.hovered() || resp.dragged() { 2.0 } else { 1.5 };
            vp.circle_stroke(at, 7.0, Stroke::new(w, ink));
            vp.line_segment([at - vec2(13.0, 0.0), at + vec2(13.0, 0.0)], Stroke::new(1.0, ink));
            vp.line_segment([at - vec2(0.0, 13.0), at + vec2(0.0, 13.0)], Stroke::new(1.0, ink));
            resp.on_hover_text(crate::i18n::tr("3D rotation pivot: drag to move"));
        }
        if solo_badge(ui, view, s, &mut self.prefs) {
            self.prefs.save();
        }

        // a Parts palette row under the pointer: outline its meshes here, a
        // group's whole contents or one mesh (taken, so it lasts one frame)
        if let Some(h) = self.palette_hover.take() {
            let model = s.puppet.model();
            let under = |mi: usize, part: usize| {
                let mut at = model.art_meshes.get(mi).and_then(|m| m.parent_part);
                let mut hops = 0;
                while let Some(p) = at {
                    if p as usize == part {
                        return true;
                    }
                    at = model.parts.get(p as usize).and_then(|x| x.parent_part);
                    hops += 1;
                    if hops > model.parts.len() {
                        break;
                    }
                }
                false
            };
            let meshes: Vec<usize> = match h {
                Sel::Mesh(mi) => vec![mi],
                Sel::Part(p) => (0..model.art_meshes.len()).filter(|&mi| under(mi, p)).collect(),
                _ => Vec::new(),
            };
            let stroke = Stroke::new(1.0, theme::pal().accent.gamma_multiply(0.7));
            for mi in meshes {
                let Some(g) = s.puppet.mesh_geometry(mi) else { continue };
                let (pos, _) = g.positions.as_chunks::<2>();
                let (tris, _) = g.indices.as_chunks::<3>();
                for &[a, b, cx] in tris {
                    let (Some(p0), Some(p1), Some(p2)) =
                        (pos.get(a as usize), pos.get(b as usize), pos.get(cx as usize))
                    else {
                        continue;
                    };
                    let (s0, s1, s2) =
                        (to_screen(p0[0], p0[1]), to_screen(p1[0], p1[1]), to_screen(p2[0], p2[1]));
                    vp.line_segment([s0, s1], stroke);
                    vp.line_segment([s1, s2], stroke);
                    vp.line_segment([s2, s0], stroke);
                }
            }
        }

        // Highlight Deformer's Child Elements: every mesh under the selected
        // deformer, its faces washed and its edges drawn
        if self.highlight_children
            && let Some(Sel::Deformer(d)) = self.selected
        {
            let fill = theme::pal().accent.gamma_multiply(0.18);
            let stroke = Stroke::new(1.2, theme::pal().accent);
            for mi in meshes_under_deformer(s.puppet.model(), d) {
                let Some(g) = s.puppet.mesh_geometry(mi) else { continue };
                let (pos, _) = g.positions.as_chunks::<2>();
                let mut mesh = egui::Mesh::default();
                for p in pos {
                    mesh.colored_vertex(to_screen(p[0], p[1]), fill);
                }
                mesh.indices.extend(g.indices.iter().map(|&i| i as u32));
                add_mesh_shape(&vp, mesh);
                for &[a, b, cx] in g.indices.as_chunks::<3>().0 {
                    for (x, y) in [(a, b), (b, cx), (cx, a)] {
                        if let (Some(p0), Some(p1)) = (pos.get(x as usize), pos.get(y as usize)) {
                            vp.line_segment(
                                [to_screen(p0[0], p0[1]), to_screen(p1[0], p1[1])],
                                stroke,
                            );
                        }
                    }
                }
            }
        }

        // Highlight Overlapping Polygons: in meshes with an advanced blend,
        // the triangles that cover others of the same mesh, as drawn now
        if self.highlight_overlap {
            let [r, g, b, a] = self.prefs.overlap_color.unwrap_or(OVERLAP_COLOR);
            let fill = Color32::from_rgba_unmultiplied(r, g, b, a);
            let stroke = Stroke::new(1.2, Color32::from_rgb(r, g, b));
            for (mi, am) in s.puppet.model().art_meshes.iter().enumerate() {
                if !ayatsuri_core::overlap::can_flicker(am) {
                    continue;
                }
                let Some(g) = s.puppet.mesh_geometry(mi) else { continue };
                let hits = ayatsuri_core::overlap::overlapping(g.positions, g.indices);
                if hits.is_empty() {
                    continue;
                }
                let (pos, _) = g.positions.as_chunks::<2>();
                let (tris, _) = g.indices.as_chunks::<3>();
                let at = |i: u16| pos.get(i as usize).map(|p| to_screen(p[0], p[1]));
                let mut mesh = egui::Mesh::default();
                for t in hits.iter().filter_map(|&ti| tris.get(ti)) {
                    let (Some(p0), Some(p1), Some(p2)) = (at(t[0]), at(t[1]), at(t[2])) else {
                        continue;
                    };
                    let base = mesh.vertices.len() as u32;
                    for p in [p0, p1, p2] {
                        mesh.colored_vertex(p, fill);
                    }
                    mesh.indices.extend([base, base + 1, base + 2]);
                    vp.add(egui::Shape::closed_line(vec![p0, p1, p2], stroke));
                }
                add_mesh_shape(&vp, mesh);
            }
        }

        // the Select tool: hover previews a mesh, click selects it, empty
        // click deselects, double-click jumps into mesh editing
        // the texture atlas view is on: say so, so it's never mistaken for
        // the model looking wrong
        if self.atlas_view {
            let text = crate::i18n::tr("Texture Atlas View  ·  T to switch back");
            let galley = painter.layout_no_wrap(
                text.to_string(),
                FontId::proportional(11.5),
                theme::pal().text,
            );
            let at = view.left_top() + vec2(10.0, 10.0);
            painter.rect_filled(
                Rect::from_min_size(at - vec2(6.0, 3.0), galley.size() + vec2(12.0, 6.0)),
                4.0,
                theme::pal().chrome.gamma_multiply(0.92),
            );
            painter.galley(at, galley, theme::pal().text);
        }
        // the Inspector's eyedropper: a click on the art takes its colour
        // (and selects nothing); Esc lets go
        let eyedropping = self.color_pick.is_some();
        if let Some(kind) = self.color_pick {
            let ptr = ui.ctx().input(|i| i.pointer.latest_pos()).filter(|p| view.contains(*p));
            let sample = ptr.and_then(|p| {
                let c = s.puppet.model().canvas;
                let (origin, scale) = view_origin_scale(view, c, self.view_zoom, self.view_pan);
                let ux = ((p.x - origin.x) / scale - c.origin_x) / c.pixels_per_unit;
                let uy = ((p.y - origin.y) / scale - c.origin_y) / c.pixels_per_unit;
                color_at(&s.puppet, &s.texture_pngs, &mut self.pick_pages, ux, uy)
            });
            if let (Some(p), Some([r, g, b, _])) = (ptr, sample) {
                painter.circle(
                    p + vec2(18.0, -18.0),
                    9.0,
                    Color32::from_rgb(r, g, b),
                    Stroke::new(1.5, Color32::WHITE),
                );
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let cancel = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
            if resp.clicked() || cancel {
                if let (false, Some([r, g, b, _])) = (cancel, sample) {
                    self.color_picked = Some((kind, [r, g, b]));
                }
                self.color_pick = None;
                self.pick_pages.clear();
            }
        }
        let ctrl_click = !eyedropping && self.pc_canvas(ui, &cx);
        let bone_click = self.bones_layer(ui, &cx, eyedropping);
        self.arrow_picks(ui, &cx, eyedropping, bone_click || ctrl_click);
        let Some(s) = &mut self.session else { return };

        // picking clipping masks: say so on the canvas, Esc or another tool ends it
        if let Some(mask) = self.clip_with {
            let gone = s.puppet.model().art_meshes.get(mask).is_none();
            if gone
                || self.tool != Tool::Arrow
                || self.mesh_edit.is_some()
                || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.clip_with = None;
            } else {
                let text = crate::i18n::trf(
                    "Click the meshes {mask} should clip  ·  Alt+click clips inverted  ·  click again to take it off  ·  Esc to finish",
                    &[("mask", &s.mesh_name(mask))],
                );
                let at = content.center_top() + vec2(0.0, 14.0);
                let galley = vp.layout_no_wrap(text, FontId::proportional(12.0), Color32::WHITE);
                let bg =
                    Rect::from_center_size(at + vec2(0.0, galley.size().y / 2.0), galley.size())
                        .expand2(vec2(10.0, 5.0));
                vp.rect_filled(bg, 4.0, theme::pal().accent.gamma_multiply(0.9));
                vp.galley(bg.min + vec2(10.0, 5.0), galley, Color32::WHITE);
                for (mi, m) in s.puppet.model().art_meshes.iter().enumerate() {
                    if !m.masks.contains(&(mask as u32)) {
                        continue;
                    }
                    let Some(g) = s.puppet.mesh_geometry(mi) else { continue };
                    let (pos, _) = g.positions.as_chunks::<2>();
                    let stroke = Stroke::new(1.0, theme::pal().accent);
                    for t in g.indices.as_chunks::<3>().0 {
                        let (Some(a), Some(b), Some(c2)) = (
                            pos.get(t[0] as usize),
                            pos.get(t[1] as usize),
                            pos.get(t[2] as usize),
                        ) else {
                            continue;
                        };
                        let (a, b, c2) =
                            (to_screen(a[0], a[1]), to_screen(b[0], b[1]), to_screen(c2[0], c2[1]));
                        vp.line_segment([a, b], stroke);
                        vp.line_segment([b, c2], stroke);
                        vp.line_segment([c2, a], stroke);
                    }
                }
            }
        }
        if let Some(target) = self.clip_pick {
            let gone = s.puppet.model().art_meshes.get(target).is_none();
            if gone
                || self.tool != Tool::Arrow
                || self.mesh_edit.is_some()
                || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.clip_pick = None;
            } else {
                let text = crate::i18n::trf(
                    "Click the mesh that clips {mesh}  ·  Shift+click for more  ·  Esc to finish",
                    &[("mesh", &s.mesh_name(target))],
                );
                let at = content.center_top() + vec2(0.0, 14.0);
                let galley = vp.layout_no_wrap(text, FontId::proportional(12.0), Color32::WHITE);
                let bg =
                    Rect::from_center_size(at + vec2(0.0, galley.size().y / 2.0), galley.size())
                        .expand2(vec2(10.0, 5.0));
                vp.rect_filled(bg, 4.0, theme::pal().accent.gamma_multiply(0.9));
                vp.galley(bg.min + vec2(10.0, 5.0), galley, Color32::WHITE);
            }
        }

        // the Edit Mesh tool: clicking a mesh jumps straight into edit mode,
        // on the selected mesh when it is drawn there, else on the front one
        // drawn there; a click where nothing is drawn does nothing
        if self.tool == Tool::MeshManual
            && !space
            && self.mesh_edit.is_none()
            && resp.clicked()
            && let Some(ptr) = resp.interact_pointer_pos()
        {
            let ux = ((ptr.x - origin.x) / scale - c.origin_x) / c.pixels_per_unit;
            let uy = ((ptr.y - origin.y) / scale - c.origin_y) / c.pixels_per_unit;
            let hits =
                hits_visible(s, &mut self.pick_alpha, ux, uy, &|m| self.mesh_locked.contains(&m));
            let cur = match self.selected {
                Some(Sel::Mesh(m)) if hits.contains(&m) => Some(m),
                _ => None,
            };
            if let Some(mi) = cur.or(hits.first().copied()) {
                self.selected = Some(Sel::Mesh(mi));
                self.mesh_edit = Some(mi);
                self.mesh_edit_also = mesh_pick_others(&self.multi_sel, mi);
                self.mesh_drag = None;
                self.mesh_snapshot = Some(s.puppet.model().clone());
            } else {
                set_notice(&mut self.notice, crate::i18n::tr("Click an art mesh to edit it."));
            }
        }

        // creation tools: a click places the deformer around the selection
        if matches!(self.tool, Tool::WarpCreate | Tool::RotationCreate)
            && !space
            && self.mesh_edit.is_none()
            && resp.clicked()
            && let Some(ptr) = resp.interact_pointer_pos()
        {
            let ux = ((ptr.x - origin.x) / scale - c.origin_x) / c.pixels_per_unit;
            let uy = ((ptr.y - origin.y) / scale - c.origin_y) / c.pixels_per_unit;
            // nothing selected: the deformer holds the mesh under the click,
            // instead of quietly coming out empty and moving nothing
            // (the selection read by hand: the session is borrowed here)
            let nothing = self.multi_sel.is_empty()
                && !matches!(self.selected, Some(Sel::Mesh(_)) | Some(Sel::Deformer(_)));
            if nothing
                && let Some(mi) =
                    hit_visible(s, &mut self.pick_alpha, ux, uy, &|m| self.mesh_locked.contains(&m))
            {
                self.selected = Some(Sel::Mesh(mi));
                self.multi_sel = vec![mi];
            }
            self.pending_create = Some((self.tool == Tool::WarpCreate, Some((ux, uy))));
        }

        // the lasso: draw the freehand outline while dragging, select the
        // front-most mesh caught inside on release
        // with a mesh or warp selected the lasso picks its points instead (the
        // point tool handles that); otherwise it selects whole meshes
        let lasso_points = match self.selected {
            Some(Sel::Mesh(_)) => true,
            Some(Sel::Deformer(d)) => s.puppet.warp_grid(d).is_some(),
            _ => false,
        };
        if self.tool == Tool::Lasso && !space && self.mesh_edit.is_none() && lasso_points {
            // a click off the object's points and box lets go of it, so the
            // next lasso selects meshes again
            if resp.clicked() && !self.pts.hot && self.pts.picked.is_empty() {
                self.selected = None;
                self.multi_sel.clear();
            }
        }
        if self.tool == Tool::Lasso && !space && self.mesh_edit.is_none() && !lasso_points {
            if resp.drag_started() {
                self.lasso.clear();
            }
            if resp.dragged()
                && let Some(ptr) = resp.interact_pointer_pos()
                && self.lasso.last().is_none_or(|l| l.distance(ptr) > 2.0)
            {
                self.lasso.push(ptr);
            }
            if self.lasso.len() > 1 {
                vp.add(egui::Shape::line(
                    self.lasso.clone(),
                    Stroke::new(1.0, theme::pal().accent),
                ));
                if let (Some(&first), Some(&last)) = (self.lasso.first(), self.lasso.last()) {
                    vp.add(egui::Shape::dashed_line(
                        &[last, first],
                        Stroke::new(1.0, theme::pal().accent),
                        4.0,
                        3.0,
                    ));
                }
            }
            if resp.drag_stopped() {
                let mut caught_all: Vec<usize> = Vec::new();
                if self.lasso.len() > 2 {
                    let order: Vec<_> = s.puppet.drawables().map(|d| d.mesh).collect();
                    for &mi in &order {
                        if !mesh_pickable(s, mi) || self.mesh_locked.contains(&mi) {
                            continue;
                        }
                        let Some(g) = s.puppet.mesh_geometry(mi) else { continue };
                        let (pos, _) = g.positions.as_chunks::<2>();
                        let caught = pos.iter().any(|xy| {
                            point_edit::point_in_polygon(to_screen(xy[0], xy[1]), &self.lasso)
                        });
                        if caught {
                            caught_all.push(mi);
                        }
                    }
                }
                // the front-most is primary; the rest stay selected with it
                self.selected = caught_all.last().copied().map(Sel::Mesh);
                self.multi_sel = caught_all;
                if self.multi_sel.len() > 1 {
                    log::info!("lasso selected {} meshes", self.multi_sel.len());
                }
                self.lasso.clear();
            } else if resp.clicked() {
                self.selected = None;
                self.multi_sel.clear();
            }
        }

        // the lasso's extra picks get a lighter wireframe
        for &mi in &self.multi_sel {
            if self.selected == Some(Sel::Mesh(mi)) {
                continue;
            }
            if let Some(g) = s.puppet.mesh_geometry(mi) {
                let stroke = Stroke::new(1.0, theme::pal().accent.gamma_multiply(0.5));
                let (pos, _) = g.positions.as_chunks::<2>();
                let (tris, _) = g.indices.as_chunks::<3>();
                for &[a, b, cx] in tris {
                    let (Some(p0), Some(p1), Some(p2)) =
                        (pos.get(a as usize), pos.get(b as usize), pos.get(cx as usize))
                    else {
                        continue;
                    };
                    vp.line_segment([to_screen(p0[0], p0[1]), to_screen(p1[0], p1[1])], stroke);
                    vp.line_segment([to_screen(p1[0], p1[1]), to_screen(p2[0], p2[1])], stroke);
                    vp.line_segment([to_screen(p2[0], p2[1]), to_screen(p0[0], p0[1])], stroke);
                }
            }
        }

        self.selection_overlays(ui, &cx);
        let Some(s) = &mut self.session else { return };

        if self.tool != Tool::DeformBrush
            && let Some(st) = self.dbrush.take()
        {
            for (live, _, _, _) in &st.parts {
                live.restore(&mut s.puppet);
            }
            s.dirty = true;
        }
        self.deform_brush_tool(ui, &cx);

        self.brush_select_tool(ui, &cx);

        self.deform_path_tool(ui, &cx);

        self.art_path_tool(ui, &cx);

        let (mesh_op, mesh_switched) = self.mesh_edit_layer(ui, &cx);
        self.apply_mesh_op(ui, &cx, mesh_op, mesh_switched);

        self.glue_layer(ui, &cx);
        let Some(s) = &mut self.session else { return };

        if let Some(cmd) = self.pending_guide.take() {
            let px = |p: Pos2| ((p.x - origin.x) / scale, (p.y - origin.y) / scale);
            let mut lines: Vec<(bool, f32)> = Vec::new();
            match cmd {
                GuideCmd::Mouse(_, p) if !view.contains(p) => {}
                GuideCmd::At(which, p) | GuideCmd::Mouse(which, p) => {
                    let (x, y) = px(p);
                    if which != Some(false) {
                        lines.push((true, x));
                    }
                    if which != Some(true) {
                        lines.push((false, y));
                    }
                }
                GuideCmd::Center => {
                    lines.push((true, cw / 2.0));
                    lines.push((false, ch / 2.0));
                }
                GuideCmd::AtVertex => {
                    let at = |pos: &[f32], v: usize| {
                        let x = pos.get(v * 2).copied()?;
                        let y = pos.get(v * 2 + 1).copied()?;
                        Some((
                            x * c.pixels_per_unit + c.origin_x,
                            y * c.pixels_per_unit + c.origin_y,
                        ))
                    };
                    let first = self.pts.picked.iter().next().copied();
                    let found = match (self.pts.owner, first) {
                        (Some((1, mi)), Some(v)) => {
                            s.puppet.mesh_geometry(mi).and_then(|g| at(g.positions, v))
                        }
                        (Some((2, di)), Some(v)) => {
                            s.puppet.warp_grid(di).and_then(|(g, _, _)| at(g, v))
                        }
                        _ => None,
                    };
                    match found {
                        Some((x, y)) => {
                            lines.push((true, x));
                            lines.push((false, y));
                        }
                        None => log::info!("pick a vertex first (click a point of a mesh or warp)"),
                    }
                }
            }
            if !lines.is_empty() {
                log::info!("{} guide line(s) added", lines.len());
            }
            for (vertical, at) in lines {
                let at = at.round();
                // a second line on the same spot adds nothing but clutter
                if s.guides.iter().any(|g| g.vertical == vertical && g.at == at) {
                    continue;
                }
                s.guides.push(ayatsuri_format::GuideLine::new(vertical, at));
                s.modified = true;
            }
            self.show_guides = true;
        }
        self.guide_rulers(ui, &cx);
        let Some(s) = &mut self.session else { return };
        if self.show_guide_settings {
            let mut open = true;
            crate::windows::Dialog::new(crate::i18n::tr("Guide Line Settings"))
                .open(&mut open)
                .resizable(vec2(460.0, 380.0), vec2(380.0, 240.0))
                .show(ui.ctx(), |ui| {
                    let mut changed = false;
                    let mut remove = None;
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("New Guide Line")).clicked() {
                            s.guides
                                .push(ayatsuri_format::GuideLine::new(false, (ch / 2.0).round()));
                            changed = true;
                        }
                        ui.separator();
                        ui.label(crate::i18n::tr("Change color of all guide lines"));
                        let mut all = s
                            .guides
                            .first()
                            .map_or(ayatsuri_format::GuideLine::DEFAULT_COLOR, |g| g.color);
                        if ui.color_edit_button_srgba_unmultiplied(&mut all).changed() {
                            for g in &mut s.guides {
                                g.color = all;
                            }
                            changed = true;
                        }
                    });
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        egui::Grid::new("guide-lines").striped(true).show(ui, |ui| {
                            for h in ["No.", "Type", "Position", "Color", "Memo", ""] {
                                ui.weak(crate::i18n::tr(h));
                            }
                            ui.end_row();
                            for (i, g) in s.guides.iter_mut().enumerate() {
                                ui.label((i + 1).to_string());
                                egui::ComboBox::from_id_salt(("guide-type", i))
                                    .selected_text(if g.vertical {
                                        crate::i18n::tr("Vertical")
                                    } else {
                                        crate::i18n::tr("Horizontal")
                                    })
                                    .show_ui(ui, |ui| {
                                        changed |= ui
                                            .selectable_value(
                                                &mut g.vertical,
                                                false,
                                                crate::i18n::tr("Horizontal"),
                                            )
                                            .changed();
                                        changed |= ui
                                            .selectable_value(
                                                &mut g.vertical,
                                                true,
                                                crate::i18n::tr("Vertical"),
                                            )
                                            .changed();
                                    });
                                changed |= ui
                                    .add(egui::DragValue::new(&mut g.at).speed(1.0).suffix(" px"))
                                    .changed();
                                changed |=
                                    ui.color_edit_button_srgba_unmultiplied(&mut g.color).changed();
                                changed |= ui
                                    .add(
                                        egui::TextEdit::singleline(&mut g.memo)
                                            .desired_width(140.0),
                                    )
                                    .changed();
                                if ui
                                    .small_button("×")
                                    .on_hover_text(crate::i18n::tr("Delete"))
                                    .clicked()
                                {
                                    remove = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                    });
                    if let Some(i) = remove {
                        s.guides.remove(i);
                        changed = true;
                    }
                    if changed {
                        s.modified = true;
                    }
                });
            self.show_guide_settings = open;
        }
        if self.show_guide_image_settings {
            let mut open = true;
            crate::windows::Dialog::new(crate::i18n::tr("Guide Images"))
                .open(&mut open)
                .resizable(vec2(640.0, 340.0), vec2(460.0, 200.0))
                .show(ui.ctx(), |ui| {
                    let mut changed = false;
                    let mut remove = None;
                    ui.weak(crate::i18n::tr(
                        "Guide images are saved with the project and never exported.",
                    ));
                    ui.add_space(4.0);
                    if s.guide_images.is_empty() {
                        ui.label(crate::i18n::tr(
                            "No guide images yet: File > Import Guide Image… adds one.",
                        ));
                    }
                    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                        egui::Grid::new("guide-images").striped(true).show(ui, |ui| {
                            for h in
                                ["", "Name", "X", "Y", "Scale", "Opacity", "Above the model", ""]
                            {
                                ui.weak(crate::i18n::tr(h));
                            }
                            ui.end_row();
                            for (i, g) in s.guide_images.iter_mut().enumerate() {
                                changed |= ui.checkbox(&mut g.visible, "").changed();
                                changed |= ui
                                    .add(
                                        egui::TextEdit::singleline(&mut g.name)
                                            .desired_width(140.0),
                                    )
                                    .changed();
                                changed |= ui
                                    .add(egui::DragValue::new(&mut g.x).speed(1.0).suffix(" px"))
                                    .changed();
                                changed |= ui
                                    .add(egui::DragValue::new(&mut g.y).speed(1.0).suffix(" px"))
                                    .changed();
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut g.scale)
                                            .speed(0.01)
                                            .range(0.01..=100.0)
                                            .fixed_decimals(2),
                                    )
                                    .changed();
                                changed |= ui
                                    .add(
                                        egui::Slider::new(&mut g.opacity, 0.0..=1.0)
                                            .show_value(false),
                                    )
                                    .changed();
                                changed |= ui.checkbox(&mut g.above, "").changed();
                                if ui
                                    .small_button("×")
                                    .on_hover_text(crate::i18n::tr("Delete"))
                                    .clicked()
                                {
                                    remove = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                    });
                    if let Some(i) = remove {
                        s.guide_images.remove(i);
                        if i < s.guide_textures.len() {
                            s.guide_textures.remove(i);
                        }
                        changed = true;
                    }
                    if changed {
                        s.modified = true;
                    }
                });
            self.show_guide_image_settings = open;
        }

        if self.tdeform.is_some() {
            let xf = temp_deform::ViewXf {
                origin,
                scale,
                cx: c.origin_x,
                cy: c.origin_y,
                ppu: c.pixels_per_unit,
            };
            self.temp_deform_canvas(ui, &resp, view, xf, space);
        }

        // zoom strip
        let strip = Rect::from_min_max(pos2(content.min.x, view.max.y), content.max);
        painter.rect_filled(strip, 0.0, theme::pal().chrome);
        painter.line_segment(
            [strip.left_top(), strip.right_top()],
            Stroke::new(1.0, theme::pal().border),
        );
        let mut sb = ui.new_child(UiBuilder::new().max_rect(strip.shrink2(vec2(8.0, 2.0))));
        sb.horizontal_centered(|ui| {
            ui.label(egui::RichText::new(format!("{:.1} %", scale * 100.0)).size(11.0));
            if ui.small_button("−").clicked() {
                self.view_zoom = (self.view_zoom / 1.25).clamp(ZOOM_MIN, ZOOM_MAX);
            }
            if ui.small_button("+").clicked() {
                self.view_zoom = (self.view_zoom * 1.25).clamp(ZOOM_MIN, ZOOM_MAX);
            }
            if ui.small_button("1:1").clicked() {
                self.view_zoom = 1.0 / fit;
                self.view_pan = Vec2::ZERO;
            }
            if ui.small_button(crate::i18n::tr("Fit")).clicked() {
                self.view_zoom = 1.0;
                self.view_pan = Vec2::ZERO;
            }
            self.pc_view_buttons(ui);
        });
        // a window over the canvas (Settings, say) keeps its own cursor:
        // tool cursors are only for the canvas itself
        if !resp.hovered() && !resp.dragged() {
            ui.ctx().set_cursor_icon(cursor_before);
        }
    }

    /// The model itself: through the GPU renderer when there is one, else the CPU fallback, with Solo and Mesh Edit dimming.
    fn draw_model(&mut self, ui: &mut Ui, cx: &Scene) {
        let Scene { view, origin, scale, vp, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let Some(s) = &mut self.session else {
            return;
        };
        // Mesh Edit's solo dims everything but the mesh being edited, in
        // Solo's inactive color
        let view_solo = match self.mesh_edit.filter(|_| self.mesh_solo) {
            Some(mi) => Some(crate::gpu_view::Solo {
                meshes: std::iter::once(mi).collect(),
                tint: solo_tint(&self.prefs),
            }),
            None => solo_view(s, &self.prefs),
        };
        if self.gpu {
            // keep offering the textures until the renderer has them
            if s.gpu_pending.is_some() && s.gpu_uploaded.load(std::sync::atomic::Ordering::Acquire)
            {
                s.gpu_pending = None;
                log::debug!("textures are on the GPU");
            }
            // which pages this frame draws, and whether the small proxy is too
            // coarse for them at this zoom; residency decides what to load or drop
            let ppp = ui.ctx().pixels_per_point();
            let mut used: Vec<(usize, bool)> = Vec::new();
            for d in s.puppet.drawables() {
                if d.opacity <= 0.0 || d.indices.is_empty() {
                    continue;
                }
                let page = d.texture as usize;
                if used.iter().any(|(p, _)| *p == page) {
                    continue;
                }
                let proxy_w = s.preview_tex.get(page).map_or(1, |t| t.width.max(1)) as f32;
                let full_w = s.residency_page_width(page) as f32;
                let need = scale * ppp * (full_w / proxy_w) > 1.0;
                used.push((page, need));
            }
            let idle = ui.ctx().input(|i| {
                let v = i.viewport();
                v.minimized == Some(true) || v.focused == Some(false)
            });
            let budget_mb = match self.prefs.texture_budget_mb {
                0 => 512,
                mb => mb,
            };
            // the Settings budget rules, except after an out-of-memory, when the
            // halved budget stands until the model is reopened
            let pref_budget = budget_mb as usize * (1 << 20);
            s.residency.budget = if s.residency.oom_count == 0 {
                pref_budget
            } else {
                s.residency.budget.min(pref_budget)
            };
            if crate::gpu_out_of_memory() {
                let gone = s.residency.on_out_of_memory();
                s.gpu_drop.extend(gone);
                crate::gpu_memory_ok();
                log::warn!(
                    "video memory ran out; full texture pages dropped and the budget is now {} MB",
                    s.residency.budget >> 20
                );
            }
            let plan = s.residency.tick(&used, idle, &s.texture_pngs);
            if let Some((i, data)) = plan.upload {
                let mut pages = s.gpu_pages.take().map(|p| (*p).clone()).unwrap_or_default();
                pages.retain(|(k, _)| *k != i);
                pages.push((i, data));
                s.gpu_pages = Some(std::sync::Arc::new(pages));
                s.gpu_pages_uploaded.store(false, std::sync::atomic::Ordering::Release);
            }
            s.gpu_drop.extend(plan.drop);
            // nothing else wakes an idle editor: come back when the full
            // pages are due to go
            if let Some(wait) = s.residency.idle_wake() {
                ui.ctx().request_repaint_after(wait);
            }
            if s.residency.oom_count > 0 {
                let note = crate::i18n::tr(
                    "Video memory ran out: textures beyond the budget draw at lower detail. Close other models or windows to give it back.",
                );
                let at = view.left_top() + vec2(12.0, 12.0);
                let galley = vp.layout(
                    note.to_string(),
                    FontId::proportional(13.0),
                    Color32::WHITE,
                    view.width() - 48.0,
                );
                let back = Rect::from_min_size(at, galley.size() + vec2(16.0, 10.0));
                vp.rect_filled(back, 6.0, theme::pal().rotation_red.gamma_multiply(0.9));
                vp.galley(at + vec2(8.0, 5.0), galley, Color32::WHITE);
            }
            if s.gpu_pages.is_some()
                && s.gpu_pages_uploaded.load(std::sync::atomic::Ordering::Acquire)
            {
                s.gpu_pages = None;
            }
            let cb = crate::gpu_view::callback(
                view,
                &s.puppet,
                s.gpu_pending.clone(),
                s.gpu_uploaded.clone(),
                s.gpu_pages.clone(),
                s.gpu_pages_uploaded.clone(),
                None,
                pos2(origin.x, origin.y),
                scale,
                ui.ctx().pixels_per_point(),
                view_solo.as_ref(),
                // the atlas view leaves the art unclipped, as exported
                &if self.atlas_view { Vec::new() } else { s.art_boxes() },
                // Mesh Edit draws the mesh's art frozen above the scrim; the
                // live one under it would show every edit re-cutting it
                self.mesh_edit,
            );
            vp.add(cb);
        } else {
            // Solo: the others first behind the inactive color, then the
            // soloed meshes in front as they are
            let solo = view_solo;
            let draws: Vec<_> = s.puppet.drawables().collect();
            let soloed = |mi: usize| solo.as_ref().is_some_and(|v| v.meshes.contains(&mi));
            let order = draws
                .iter()
                .filter(|d| !soloed(d.mesh))
                .map(|d| (d, false))
                .chain(draws.iter().filter(|d| soloed(d.mesh)).map(|d| (d, true)));
            for (d, front) in order {
                if d.opacity <= 0.0 || d.indices.is_empty() || self.mesh_edit == Some(d.mesh) {
                    continue;
                }
                let texture = s.textures.get(d.texture as usize).and_then(|t| t.as_ref());
                let k = match (&solo, front) {
                    (Some(v), false) => v.tint,
                    _ => [1.0; 4],
                };
                let a = d.opacity * k[3];
                let tint = Color32::from_rgba_premultiplied(
                    (k[0] * a * 255.0) as u8,
                    (k[1] * a * 255.0) as u8,
                    (k[2] * a * 255.0) as u8,
                    (a * 255.0) as u8,
                );
                let mut mesh = match texture {
                    Some(t) => egui::Mesh::with_texture(t.id()),
                    None => egui::Mesh::default(),
                };
                mesh.vertices.reserve(d.positions.len() / 2);
                let (pairs, _) = d.positions.as_chunks::<2>();
                let (uv_pairs, _) = d.uvs.as_chunks::<2>();
                let mut uvs = uv_pairs.iter();
                for &[x, y] in pairs {
                    let uv = match (texture, uvs.next()) {
                        (Some(_), Some(&[u, v])) => pos2(u, v),
                        _ => egui::epaint::WHITE_UV,
                    };
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: to_screen(x, y),
                        uv,
                        color: tint,
                    });
                }
                mesh.indices.extend(d.indices.iter().map(|&i| i as u32));
                add_mesh_shape(vp, mesh);
            }
        }
    }

    /// Bones over the art: the Bone tool draws them, Weight Paint brushes their weights, and the arrow picks one under a click before the art under it. Returns whether a bone took the click.
    fn bones_layer(&mut self, ui: &mut Ui, cx: &Scene, eyedropping: bool) -> bool {
        let Scene { c, origin, scale, space, resp, vp, .. } = *cx;
        let Some(s) = &mut self.session else {
            return Default::default();
        };
        // bones, over the art: the Bone tool draws them, Weight Paint brushes
        // their weights, and the arrow picks one under a click before the
        // art under it
        let mut bone_click = false;
        if !self.prefs.bones_on() && matches!(self.tool, Tool::Bone | Tool::WeightPaint) {
            self.tool = Tool::Arrow;
        }
        if self.prefs.bones_on() && self.mesh_edit.is_none() {
            let bview = bones::View { origin, scale, canvas: c };
            let sel_def = match self.selected {
                Some(Sel::Deformer(d)) => Some(d),
                _ => None,
            };
            let sel_mesh = match self.selected {
                Some(Sel::Mesh(m)) => Some(m),
                _ => None,
            };
            // Esc lets go of picked bones, so the bones they hid come back
            if !self.bones.pick.is_empty()
                && self.deformer_dialog.is_none()
                && ui.ctx().memory(|m| m.focused().is_none())
                && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
            {
                self.bones.drop_multi(s);
                self.bones.pick.clear();
                if matches!(self.selected, Some(Sel::Deformer(d)) if s.puppet.model().deformers.get(d).is_some_and(|x| x.kind.is_bone()))
                {
                    self.selected = None;
                }
            }
            let group = def_group(self.selected, &self.def_pick);
            let nothing = self.selected.is_none();
            self.bones.follow(s.puppet.model(), nothing, sel_mesh, sel_def, &group);
            let mut segs = bones::segments(s, bview);
            // Only the bones being worked on show, so chains of objects on
            // top of each other do not pile up (#89): with bones picked,
            // just their chains; else the selected meshes' bones (Weight
            // Paint: the mesh it paints), or with nothing selected the
            // mesh under the pointer. The Bone and Weight Paint tools show
            // every bone when there is nothing to scope to, and Show all
            // bones in Tool Details shows them all anyway.
            let model = s.puppet.model();
            let bone_tool = matches!(self.tool, Tool::Bone | Tool::WeightPaint);
            let hover_mesh = self.bones.hover_mesh.take();
            let mut picked = self.bones.bones(model);
            if self.tool == Tool::WeightPaint {
                picked.extend(self.bones.active);
            }
            let meshes: Vec<usize> = if !picked.is_empty() {
                Vec::new()
            } else {
                match self.tool {
                    Tool::Bone => {
                        let mut v: Vec<usize> = self
                            .multi_sel
                            .iter()
                            .copied()
                            .filter(|&m| m < model.art_meshes.len())
                            .collect();
                        v.extend(sel_mesh.filter(|m| !v.contains(m)));
                        v
                    }
                    Tool::WeightPaint => self.bones.mesh_index(model).into_iter().collect(),
                    _ => sel_mesh.or(hover_mesh).into_iter().collect(),
                }
            };
            let show_all = self.tool_opts.bones.show_all
                || (bone_tool && picked.is_empty() && meshes.is_empty());
            if !show_all {
                // the chains filed in a mesh's own folder ("<mesh>_bones")
                // show with it too, before any weights tie them to it
                for &mi in &meshes {
                    let folder = format!("{}_bones", s.mesh_name(mi));
                    if let Some(f) = s.bone_folders.iter().find(|f| f.name == folder) {
                        picked.extend_from_slice(&f.bones);
                    }
                }
                let keep = bones::shown_bones(model, &picked, &meshes);
                segs.retain(|g| keep.contains(&g.0));
            }
            // several picked bones dragged with Ctrl: the same, for all of them
            let shift = ui.input(|i| i.modifiers.shift);
            if bones::ctrl_preview(&self.bones, &mut segs, bview, shift) {
                ui.ctx().request_repaint();
            }
            // Ctrl on a bone's handle: the bone turns or scales alone (the
            // art and the bones under it stay, as the edit leaves them);
            // nothing in the model moves until the release, so show it here
            if let Some(d) = self.rot_drag.as_ref().filter(|d| d.keep && !d.handle_only) {
                let pivot = segs.iter().find(|g| g.0 == d.deformer).map(|g| g.1);
                if let Some(o) = pivot {
                    let (sin, cos) = if d.turning && !d.scaling {
                        d.turn(shift).to_radians().sin_cos()
                    } else {
                        (0.0, 1.0)
                    };
                    let k = if d.scaling { d.factor } else { 1.0 };
                    let carry = |p: Pos2| {
                        let v = (p - o) * k;
                        o + vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
                    };
                    for g in segs.iter_mut().filter(|g| g.0 == d.deformer) {
                        g.1 = carry(g.1);
                        g.2 = carry(g.2);
                    }
                    ui.ctx().request_repaint();
                }
            }
            let free = !space && !eyedropping;
            let mut act = None;
            if free && self.tool == Tool::WeightPaint {
                let pen = self.pen.brush(&self.prefs);
                let opts = &self.tool_opts.bones;
                act =
                    bones::weight_paint(ui, vp, resp, &mut self.bones, s, &segs, bview, opts, pen);
            }
            let hover = ui
                .ctx()
                .input(|i| i.pointer.latest_pos())
                .filter(|_| resp.hovered() && free)
                .and_then(|p| bones::bone_at(&segs, p));
            let mut picked = self.bones.bones(s.puppet.model());
            if self.tool == Tool::WeightPaint {
                picked = self.bones.active.into_iter().collect();
            }
            bones::draw_bones(vp, &segs, &picked, hover, self.disp.bone_color);
            // the bone New Bone is asking about, until it is made or closed
            if let Some((j, t)) = self.deformer_dialog.as_ref().and_then(|d| d.drawn_bone()) {
                let (a, b) = (bview.screen(j), bview.screen(t));
                let ink = theme::pal().accent;
                vp.line_segment([a, b], Stroke::new(2.0, ink.gamma_multiply(0.7)));
                vp.circle_stroke(a, 4.0, Stroke::new(1.5, ink));
            }
            let model = s.puppet.model();
            let is_bone = |d: usize| model.deformers.get(d).is_some_and(|x| x.kind.is_bone());
            if free && self.tool == Tool::Bone {
                // a drag off the selected bone's tip makes its child; one
                // elsewhere goes under a selected warp or rotation deformer
                let tip_of = sel_def.filter(|&d| is_bone(d));
                let parent = sel_def.filter(|&d| !is_bone(d) && d < model.deformers.len());
                act = bones::bone_tool(ui, vp, resp, &mut self.bones, &segs, bview, tip_of, parent);
            }
            let mods = ui.ctx().input(|i| i.modifiers);
            if free
                && self.tool == Tool::Arrow
                && resp.clicked()
                && let Some(b) = resp.interact_pointer_pos().and_then(|p| bones::bone_at(&segs, p))
            {
                act = Some(bones::BoneAct::Pick { bone: Some(b), add: mods.command || mods.shift });
                bone_click = true;
            }
            // the arrow's marquee picks bones: from empty canvas, with
            // nothing or only bones selected (else the drag belongs to the
            // selection's own points and box)
            let on_bones = match self.selected {
                None => true,
                Some(Sel::Deformer(_)) => !group.is_empty() && group.iter().all(|&d| is_bone(d)),
                _ => false,
            };
            if free && self.tool == Tool::Arrow && act.is_none() {
                let busy = self.rot_drag.is_some();
                let start_ok =
                    |p: Pos2| on_bones && !busy && bones::off_bones(&segs, &picked, ROT_RING, p);
                act = bones::marquee(ui, vp, resp, &mut self.bones, &segs, start_ok);
            }
            match act {
                Some(bones::BoneAct::PickMany { bones, add }) => {
                    let pick = &mut self.bones.pick;
                    if !add {
                        pick.clear();
                    }
                    for b in bones {
                        if !pick.contains(&b) {
                            pick.push(b);
                        }
                    }
                    self.selected = pick.last().copied().map(Sel::Deformer);
                    self.def_pick = pick.clone();
                    self.multi_sel.clear();
                }
                Some(bones::BoneAct::Pick { bone, add }) => {
                    let pick = &mut self.bones.pick;
                    match (bone, add) {
                        (Some(b), true) if pick.contains(&b) => pick.retain(|&x| x != b),
                        (Some(b), true) => pick.push(b),
                        (Some(b), false) => *pick = vec![b],
                        (None, _) => pick.clear(),
                    }
                    self.selected = pick.last().copied().map(Sel::Deformer);
                    self.def_pick = pick.clone();
                }
                Some(bones::BoneAct::Create { parent, joint, tip }) => {
                    let model = s.puppet.model();
                    // in its parent's part, else the weights' mesh's
                    let part = parent
                        .and_then(|p| model.deformers.get(p))
                        .map(|d| d.parent_part)
                        .or_else(|| {
                            let mi = self.bones.mesh_index(model)?;
                            Some(model.art_meshes.get(mi)?.parent_part)
                        })
                        .flatten();
                    // the bone is made once New Bone has its name and ID
                    let mesh = self.bones.mesh.clone();
                    let drawn = deformer_dialog::DrawnBone { parent, joint, tip, mesh };
                    self.pending_bone = Some((drawn, part));
                }
                Some(bones::BoneAct::Paint { mesh, bone, hits }) => {
                    let brush = self.tool_opts.bones.brush;
                    let value = self.tool_opts.bones.value;
                    let values: Vec<f32> =
                        (0..s.puppet.model().parameters.len()).map(|p| s.puppet.value(p)).collect();
                    let mut failed = None;
                    if s.edit(|m| {
                        match ayatsuri_core::bone_edit::paint_weights(
                            m, mesh, bone, &hits, brush, value, &values,
                        ) {
                            Ok(changed) => changed,
                            Err(e) => {
                                failed = Some(e);
                                false
                            }
                        }
                    }) {
                        log::debug!(
                            "mesh {mesh}: {brush:?} on {} point(s) for bone {bone}",
                            hits.len()
                        );
                    }
                    if let Some(e) = failed {
                        set_notice(&mut self.notice, bones::bind_message(e));
                    }
                }
                None => {}
            }
        }
        bone_click
    }

    /// The arrow tool on the canvas: picking meshes and deformers under the pointer, the lasso, and the right-click layer list.
    fn arrow_picks(&mut self, ui: &mut Ui, cx: &Scene, eyedropping: bool, bone_click: bool) {
        let Scene { c, origin, scale, space, resp, vp, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let Some(s) = &mut self.session else {
            return;
        };
        if self.tool == Tool::Arrow
            && !space
            && self.mesh_edit.is_none()
            && !eyedropping
            && !bone_click
        {
            let unit_of = |ptr: Pos2| {
                (
                    ((ptr.x - origin.x) / scale - c.origin_x) / c.pixels_per_unit,
                    ((ptr.y - origin.y) / scale - c.origin_y) / c.pixels_per_unit,
                )
            };
            let hover_ptr = ui.ctx().input(|i| i.pointer.latest_pos());
            let hovered_mesh = if resp.hovered() && !resp.dragged() {
                hover_ptr.and_then(|ptr| {
                    let (ux, uy) = unit_of(ptr);
                    hit_visible(s, &mut self.pick_alpha, ux, uy, &|m| self.mesh_locked.contains(&m))
                })
            } else {
                None
            };
            self.bones.hover_mesh = hovered_mesh;
            if let Some(mi) = hovered_mesh
                && self.selected != Some(Sel::Mesh(mi))
                && let Some(g) = s.puppet.mesh_geometry(mi)
            {
                // a faint wireframe preview under the cursor
                let stroke = Stroke::new(1.0, theme::pal().accent.gamma_multiply(0.45));
                let (pos, _) = g.positions.as_chunks::<2>();
                let (tris, _) = g.indices.as_chunks::<3>();
                for &[a, b, cx] in tris {
                    let (Some(p0), Some(p1), Some(p2)) =
                        (pos.get(a as usize), pos.get(b as usize), pos.get(cx as usize))
                    else {
                        continue;
                    };
                    let s0 = to_screen(p0[0], p0[1]);
                    let s1 = to_screen(p1[0], p1[1]);
                    let s2 = to_screen(p2[0], p2[1]);
                    vp.line_segment([s0, s1], stroke);
                    vp.line_segment([s1, s2], stroke);
                    vp.line_segment([s2, s0], stroke);
                }
            }
            // a click on the selected object's points or box handles belongs
            // to editing, not to picking the mesh underneath; a click on the
            // box body picks, so another mesh inside it is one click away
            let ctrl_now = ui.ctx().input(|i| i.modifiers.command);
            if resp.clicked()
                && (!self.pts.on_handle || ctrl_now)
                && let Some(ptr) = resp.interact_pointer_pos()
            {
                let (ux, uy) = unit_of(ptr);
                let (alt, add) =
                    ui.ctx().input(|i| (i.modifiers.alt, i.modifiers.shift || i.modifiers.command));
                let hits = hits_visible(s, &mut self.pick_alpha, ux, uy, &|m| {
                    self.mesh_locked.contains(&m)
                });
                let hit = if add || self.clip_with.is_some() || self.clip_pick.is_some() {
                    hits.first().copied()
                } else {
                    let cur = match self.selected {
                        Some(Sel::Mesh(m)) => Some(m),
                        _ => None,
                    };
                    cycle_pick(&hits, cur, ptr, self.last_pick)
                };
                self.last_pick = (!add).then_some(ptr);
                if let Some(mask) = self.clip_with {
                    let hit = hit_mesh(&s.puppet, ux, uy, &|m| {
                        m == mask
                            || self.mesh_locked.contains(&m)
                            || !s.mesh_shown.get(m).copied().unwrap_or(true)
                    });
                    if let Some(mi) = hit
                        && let Some(mut list) =
                            s.puppet.model().art_meshes.get(mi).map(|m| m.masks.clone())
                    {
                        use ayatsuri_format::model::flags::INVERTED_MASK;
                        let on = !list.contains(&(mask as u32));
                        if on {
                            list.push(mask as u32);
                        } else {
                            list.retain(|&x| x != mask as u32);
                        }
                        let invert = self.clip_invert != alt;
                        let path = ayatsuri_core::edit::art_path_of(s.puppet.model(), mask)
                            .filter(|p| on && !p.mask_only)
                            .cloned()
                            .map(|p| ayatsuri_format::model::ArtPath { mask_only: true, ..p });
                        let ctx = ui.ctx().clone();
                        let done = s.art_path_edit(&ctx, |m, _| {
                            let mut changed = ayatsuri_core::edit::set_masks(m, mi, &list);
                            if let Some(t) = m.art_meshes.get_mut(mi) {
                                let flags = match (on, invert, list.is_empty()) {
                                    (true, true, _) => t.flags | INVERTED_MASK,
                                    (true, false, _) | (false, _, true) => t.flags & !INVERTED_MASK,
                                    (false, _, false) => t.flags,
                                };
                                changed |= flags != t.flags;
                                t.flags = flags;
                            }
                            if let Some(p) = path {
                                changed |= ayatsuri_core::edit::update_art_path(m, mask, p);
                            }
                            changed
                        });
                        if done {
                            if on {
                                log::info!(
                                    "{} now clips by {}{}",
                                    s.mesh_name(mi),
                                    s.mesh_name(mask),
                                    if invert { " (inverted)" } else { "" }
                                );
                            } else {
                                log::info!(
                                    "{} no longer clips by {}",
                                    s.mesh_name(mi),
                                    s.mesh_name(mask)
                                );
                            }
                        }
                    }
                } else if let Some(target) = self.clip_pick {
                    let c = s.puppet.model().canvas;
                    let hit = art_path_at(
                        s.puppet.model(),
                        ux * c.pixels_per_unit + c.origin_x,
                        uy * c.pixels_per_unit + c.origin_y,
                        6.0 / scale,
                    )
                    .filter(|&a| a != target && mesh_pickable(s, a))
                    .or(hit);
                    if let Some(mi) = hit
                        && mi != target
                    {
                        // the whole pick takes the mask, in one undo step;
                        // the mask itself is never clipped by itself
                        let targets: Vec<usize> = std::iter::once(target)
                            .chain(self.clip_also.iter().copied())
                            .filter(|&t| t != mi)
                            .collect();
                        let n = targets.len();
                        if s.edit(|m| add_mask_to(m, &targets, mi)) {
                            log::info!("{n} mesh(es) now clip by {}", s.mesh_name(mi));
                        }
                    }
                    if !add {
                        self.clip_pick = None;
                    }
                } else if add && !alt {
                    // Shift (or Ctrl) + click adds a mesh to the selection or
                    // takes it out; on empty canvas it keeps what is there
                    if let Some(mi) = hit {
                        if self.multi_sel.is_empty()
                            && let Some(Sel::Mesh(cur)) = self.selected
                        {
                            self.multi_sel.push(cur);
                        }
                        if let Some(at) = self.multi_sel.iter().position(|&m| m == mi) {
                            self.multi_sel.remove(at);
                            self.selected = self.multi_sel.last().copied().map(Sel::Mesh);
                        } else {
                            self.multi_sel.push(mi);
                            self.selected = Some(Sel::Mesh(mi));
                        }
                    }
                } else if add && alt {
                    // Shift+Alt+click adds the mesh's deformer to the pick,
                    // or takes it out when it is already in
                    let d = hit.and_then(|mi| {
                        s.puppet.model().art_meshes.get(mi).and_then(|m| m.parent_deformer)
                    });
                    if let Some(d) = d {
                        canvas_def_pick(
                            CanvasPick {
                                model: s.puppet.model(),
                                selected: &mut self.selected,
                                pick: &mut self.def_pick,
                                anchor: &mut self.def_anchor,
                                meshes: &mut self.multi_sel,
                                parts: &mut self.part_pick,
                            },
                            d as usize,
                            true,
                        );
                    }
                } else if alt {
                    // alt+click selects the mesh's deformer; again walks up
                    let start = match (self.selected, hit) {
                        (Some(Sel::Deformer(d)), _) => {
                            s.puppet.model().deformers.get(d).and_then(|d| d.parent_deformer)
                        }
                        (_, Some(mi)) => {
                            s.puppet.model().art_meshes.get(mi).and_then(|m| m.parent_deformer)
                        }
                        _ => None,
                    };
                    if let Some(d) = start {
                        self.selected = Some(Sel::Deformer(d as usize));
                    }
                } else {
                    // clicking empty canvas deselects
                    self.selected = hit.map(Sel::Mesh);
                    self.multi_sel.clear();
                    if let Some(mi) = hit {
                        self.multi_sel.push(mi);
                    }
                }
            }
            if resp.double_clicked()
                && let Some(ptr) = resp.interact_pointer_pos()
            {
                let (ux, uy) = unit_of(ptr);
                if let Some(mi) =
                    hit_visible(s, &mut self.pick_alpha, ux, uy, &|m| self.mesh_locked.contains(&m))
                {
                    self.selected = Some(Sel::Mesh(mi));
                    self.mesh_edit = Some(mi);
                    self.mesh_edit_also = mesh_pick_others(&self.multi_sel, mi);
                    self.mesh_drag = None;
                    self.mesh_snapshot = Some(s.puppet.model().clone());
                }
            }
        }
    }

    /// Overlays and handles for whatever is selected: warp grids, rotation and bone handles, group boxes, and their drags.
    fn selection_overlays(&mut self, ui: &mut Ui, cx: &Scene) {
        let Scene { c, origin, scale, mirror_x, mirror_tol, space, resp, vp, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let Some(s) = &mut self.session else {
            return;
        };
        // overlays for whatever is selected
        let mut warp_hot = false;
        let mut on_handle = false;
        let mut group_live = false;
        let many_bones = self.prefs.bones_on() && self.mesh_edit.is_none() && {
            let group = def_group(self.selected, &self.def_pick);
            let model = s.puppet.model();
            group.len() > 1
                && group.iter().all(|&d| model.deformers.get(d).is_some_and(|x| x.kind.is_bone()))
        };
        if !many_bones {
            self.bones.drop_multi(s);
        }
        match self.selected {
            Some(Sel::Mesh(_)) if self.multi_sel.len() > 1 => {
                let group: Vec<usize> = self
                    .multi_sel
                    .iter()
                    .copied()
                    .filter(|m| !self.mesh_locked.contains(m))
                    .collect();
                let any_weight = group.iter().any(|m| self.brush_w.contains_key(&(1, *m)));
                let mut owner: Vec<(usize, usize)> = Vec::new();
                let mut pts: Vec<Pos2> = Vec::new();
                let mut weights: Vec<f32> = Vec::new();
                let mut wires: Vec<(Vec<u16>, usize, Color32)> = Vec::new();
                for &gm in &group {
                    let Some(g) = s.puppet.mesh_geometry(gm) else { continue };
                    let base = pts.len();
                    let w = self.brush_w.get(&(1, gm));
                    for (vi, xy) in g.positions.as_chunks::<2>().0.iter().enumerate() {
                        pts.push(to_screen(xy[0], xy[1]));
                        owner.push((gm, vi));
                        if any_weight {
                            weights.push(w.and_then(|w| w.get(vi)).copied().unwrap_or(0.0));
                        }
                    }
                    wires.push((g.indices.to_vec(), base, mesh_wire(s, gm, self.disp.mesh_color)));
                }
                let editable = matches!(self.tool, Tool::Arrow | Tool::Lasso)
                    && !space
                    && self.mesh_edit.is_none()
                    && !pts.is_empty();
                let key =
                    group.iter().fold(0x9e37_usize, |h, m| h.wrapping_mul(31).wrapping_add(*m));
                let mut grab_hot = None;
                if editable {
                    self.pts.bind((3, key));
                    self.pts.weights = weights;
                    let inp = point_edit::PtInput::read(ui, resp);
                    let opts = point_edit::PtOpts {
                        whole_box: true,
                        marquee: true,
                        lasso: self.tool == Tool::Lasso,
                        reach: 7.0,
                        pad: 0.0,
                    };
                    let mut out = point_edit::point_tool(&mut self.pts, &inp, &mut pts, &opts);
                    if self.pts.settling {
                        ui.ctx().request_repaint();
                    }
                    if let (Some(ax), Some(m)) = (mirror_x, &mut out.commit) {
                        point_edit::mirror_moves(m, &pts, ax, mirror_tol);
                    }
                    warp_hot |= self.pts.hot;
                    on_handle |= self.pts.on_handle;
                    grab_hot = out.hover_grab;
                    if let Some(icon) = point_edit::cursor_for(&self.pts, grab_hot) {
                        ui.ctx().set_cursor_icon(icon);
                    }
                    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.pts.picked.clear();
                    }
                    // the art follows the box while it is dragged
                    group_live = true;
                    let from = self
                        .pts
                        .drag
                        .as_ref()
                        .filter(|d| d.grab != point_edit::Grab::Marquee && out.commit.is_none())
                        .map(|d| d.from.clone());
                    let objs: Vec<(GroupObj, usize)> = owner
                        .iter()
                        .map(|&(m, v)| (GroupObj::Live(LiveTarget::Mesh(m)), v))
                        .collect();
                    let k_unit = 1.0 / (scale * c.pixels_per_unit);
                    if self.live_group.update(&mut s.puppet, from.as_deref(), &pts, &objs, k_unit) {
                        s.dirty = true;
                    }
                    if let Some(moved) = out.commit {
                        let k_unit = 1.0 / (scale * c.pixels_per_unit);
                        let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                            .map(|i| s.puppet.value(i))
                            .collect();
                        let mut per: std::collections::BTreeMap<usize, Vec<(usize, f32, f32)>> =
                            std::collections::BTreeMap::new();
                        let mut locals: std::collections::HashMap<usize, Vec<f32>> =
                            std::collections::HashMap::new();
                        for &(i, d) in &moved {
                            let Some(&(gm, vi)) = owner.get(i) else { continue };
                            let local = locals.entry(gm).or_insert_with(|| {
                                s.puppet.mesh_local_positions(gm).unwrap_or_default()
                            });
                            let px = local.get(vi * 2).copied().unwrap_or(0.0);
                            let py = local.get(vi * 2 + 1).copied().unwrap_or(0.0);
                            let parent =
                                s.puppet.model().art_meshes.get(gm).and_then(|m| m.parent_deformer);
                            let (dx, dy) =
                                parent_delta(&s.puppet, parent, px, py, d.x * k_unit, d.y * k_unit);
                            per.entry(gm).or_default().push((vi, dx, dy));
                        }
                        let mut plan = Vec::new();
                        let mut between = 0usize;
                        for (gm, moves) in per {
                            let target = ayatsuri_core::edit::Target::ArtMesh(gm);
                            match ayatsuri_core::keyform::keyform_at(
                                s.puppet.model(),
                                target,
                                &values,
                            ) {
                                Some(k) => plan.push((gm, k, moves)),
                                None => between += 1,
                            }
                        }
                        let count = plan.len();
                        if !plan.is_empty()
                            && s.edit(|m| {
                                let mut any = false;
                                for (gm, k, moves) in &plan {
                                    any |= ayatsuri_core::edit::move_vertices_in(
                                        m,
                                        *gm,
                                        Some(*k),
                                        moves,
                                    );
                                }
                                any
                            })
                        {
                            log::debug!("{count} meshes moved together");
                        }
                        if between > 0 {
                            log::warn!(
                                "{between} mesh(es) sit between keys and did not move: put the parameters on a key"
                            );
                        }
                    }
                }
                for (idx, base, col) in &wires {
                    let stroke = Stroke::new(self.disp.mesh_width, *col);
                    for t in idx.as_chunks::<3>().0 {
                        let (Some(&a), Some(&b), Some(&c2)) = (
                            pts.get(base + t[0] as usize),
                            pts.get(base + t[1] as usize),
                            pts.get(base + t[2] as usize),
                        ) else {
                            continue;
                        };
                        vp.line_segment([a, b], stroke);
                        vp.line_segment([b, c2], stroke);
                        vp.line_segment([c2, a], stroke);
                    }
                }
                for (p, &(gm, _)) in pts.iter().zip(&owner) {
                    vp.circle_filled(*p, 1.8, mesh_wire(s, gm, self.disp.mesh_color));
                }
                if editable {
                    point_edit::draw_overlay(&self.pts, vp, &pts, true, 0.0, grab_hot);
                }
            }
            Some(Sel::Mesh(mi)) => {
                if let Some((gpos, gidx)) =
                    s.puppet.mesh_geometry(mi).map(|g| (g.positions.to_vec(), g.indices.to_vec()))
                {
                    let (pos, _) = gpos.as_chunks::<2>();
                    let mut pts: Vec<Pos2> = pos.iter().map(|xy| to_screen(xy[0], xy[1])).collect();
                    // the arrow tool edits the mesh's current keyform: the box
                    // moves, scales and rotates it all, picked points get their
                    // own box, and a brush selection moves by its weights
                    let editable = matches!(self.tool, Tool::Arrow | Tool::Lasso)
                        && !space
                        && self.mesh_edit.is_none()
                        && !self.mesh_locked.contains(&mi);
                    let mut grab_hot = None;
                    let mut hover_pt = None;
                    // the mesh's deform path at this edit level: dragging a
                    // control point bends the mesh along the path, points
                    // inside the width following, the hardness share fully
                    let level = self.edit_level;
                    let mut path_s: Vec<Pos2> = if level >= 2 {
                        self.deform_paths
                            .get(&(mi, level))
                            .map(|l| l.iter().filter_map(|p| pin_pos(*p, &pts, &gidx)).collect())
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    let mut near_cp = None;
                    let mut path_busy = false;
                    if editable && !path_s.is_empty() {
                        let inp = point_edit::PtInput::read(ui, resp);
                        let probe = if inp.drag_started { inp.origin.or(inp.ptr) } else { inp.ptr };
                        near_cp = probe.and_then(|p| nearest_within(&path_s, p, 8.0));
                        if inp.drag_started
                            && self.path_grab.is_none()
                            && let (Some(cp), Some(start)) = (near_cp, probe)
                            && let Some(local) = s.puppet.mesh_local_positions(mi)
                        {
                            let bind = point_edit::bind_path(
                                &path_s,
                                &pts,
                                self.path_width * scale,
                                self.path_hardness,
                            );
                            self.path_grab = Some(PathGrab {
                                mesh: mi,
                                point: cp,
                                start,
                                ptr: start,
                                bind: Some(bind),
                                control: ui.ctx().input(|i| i.modifiers.command),
                                verts: pts.clone(),
                                local,
                            });
                        }
                        let mut finish: Option<PathFinish> = None;
                        if let Some(gp) = &mut self.path_grab
                            && gp.mesh == mi
                            && let Some(bind) = &gp.bind
                        {
                            path_busy = true;
                            if let Some(p) = inp.ptr {
                                gp.ptr = p;
                            }
                            // Shift moves straight: across, up or at 45°
                            let mut d = gp.ptr - gp.start;
                            if inp.shift {
                                d = point_edit::straight(d);
                            }
                            let mut moved = bind.path.clone();
                            if let Some(cp) = moved.get_mut(gp.point) {
                                *cp += d;
                            }
                            let offs = if gp.control {
                                Vec::new()
                            } else {
                                point_edit::follow_path(bind, &gp.verts, &moved, gp.point)
                            };
                            for &(vi, d) in &offs {
                                if let (Some(p), Some(v)) = (pts.get_mut(vi), gp.verts.get(vi)) {
                                    *p = *v + d;
                                }
                            }
                            path_s = moved.clone();
                            // live preview: the art bends with the path, not
                            // just the dots; put back before the commit
                            live_for(
                                &mut self.live_drag,
                                &mut s.puppet,
                                Some(LiveTarget::Mesh(mi)),
                            );
                            if let Some(l) = &self.live_drag {
                                l.show(&mut s.puppet, &offs, 1.0 / (scale * c.pixels_per_unit));
                                s.dirty = true;
                            }
                            if inp.drag_stopped || !inp.any_down {
                                let to = moved.get(gp.point).copied().unwrap_or(gp.ptr);
                                // Mirror Edit on a mesh across the axis: the
                                // other side bends the mirrored way
                                let mut offs = offs;
                                if let Some(ax) = mirror_x
                                    && point_edit::straddles(&gp.verts, ax, mirror_tol)
                                {
                                    point_edit::mirror_moves(&mut offs, &gp.verts, ax, mirror_tol);
                                }
                                finish = Some((gp.point, to, offs, std::mem::take(&mut gp.local)));
                            }
                        }
                        if let Some((cp, to, offs, local)) = finish {
                            self.path_grab = None;
                            live_for(&mut self.live_drag, &mut s.puppet, None);
                            path_busy = false;
                            let parent =
                                s.puppet.model().art_meshes.get(mi).and_then(|m| m.parent_deformer);
                            let k_unit = 1.0 / (scale * c.pixels_per_unit);
                            let moves: Vec<(usize, f32, f32)> = offs
                                .iter()
                                .filter(|(_, d)| d.length() > 1e-3)
                                .map(|&(vi, d)| {
                                    let px = local.get(vi * 2).copied().unwrap_or(0.0);
                                    let py = local.get(vi * 2 + 1).copied().unwrap_or(0.0);
                                    let (dx, dy) = parent_delta(
                                        &s.puppet,
                                        parent,
                                        px,
                                        py,
                                        d.x * k_unit,
                                        d.y * k_unit,
                                    );
                                    (vi, dx, dy)
                                })
                                .collect();
                            let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                                .map(|i| s.puppet.value(i))
                                .collect();
                            let target = ayatsuri_core::edit::Target::ArtMesh(mi);
                            // Mirror Edit on a mesh to one side: its twin
                            // across the axis bends the mirrored way
                            let twin = mirror_x.and_then(|axis| {
                                let v =
                                    mirror_twin::View { axis, tol: mirror_tol, k_unit, to_screen };
                                mirror_twin::twin_moves(s, target, &offs, &v)
                            });
                            match ayatsuri_core::keyform::keyform_at(
                                s.puppet.model(),
                                target,
                                &values,
                            ) {
                                Some(k) => {
                                    if !moves.is_empty()
                                        && s.edit(|m| {
                                            ayatsuri_core::edit::move_vertices_in(
                                                m,
                                                mi,
                                                Some(k),
                                                &moves,
                                            )
                                        })
                                    {
                                        log::debug!(
                                            "deform path bent {} point(s) of mesh {mi} in keyform {k}",
                                            moves.len()
                                        );
                                        if let Some(t) = twin {
                                            mirror_twin::apply(s, t);
                                        }
                                    }
                                    // the control point stays where it was dropped,
                                    // pinned to the bent mesh
                                    if let Some(pin) = pin_at(&pts, &gidx, to)
                                        && let Some(slot) = self
                                            .deform_paths
                                            .get_mut(&(mi, level))
                                            .and_then(|l| l.get_mut(cp))
                                    {
                                        *slot = pin;
                                    }
                                }
                                None => log::warn!(
                                    "the parameters are between keys: move them onto a key to edit this mesh"
                                ),
                            }
                        }
                        if near_cp.is_some() || path_busy {
                            warp_hot = true;
                            on_handle = true;
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                    }
                    if editable && !path_busy && near_cp.is_none() {
                        self.pts.bind((1, mi));
                        self.pts.weights = self.brush_w.get(&(1, mi)).cloned().unwrap_or_default();
                        let inp = point_edit::PtInput::read(ui, resp);
                        let opts = point_edit::PtOpts {
                            whole_box: true,
                            marquee: true,
                            lasso: self.tool == Tool::Lasso,
                            reach: 7.0,
                            pad: 0.0,
                        };
                        let mut out = point_edit::point_tool(&mut self.pts, &inp, &mut pts, &opts);
                        if self.pts.settling {
                            ui.ctx().request_repaint();
                        }
                        // a mesh across the axis mirrors onto itself, its
                        // points paired on the rest shape so a bent key
                        // still finds them (one to a side goes to its twin)
                        if let (Some(ax), Some(m)) = (mirror_x, &mut out.commit)
                            && point_edit::straddles(&pts, ax, mirror_tol)
                        {
                            match ayatsuri_core::keyform::mesh_mirror_pairs(s.puppet.model(), mi) {
                                Some(pairs) => point_edit::mirror_moves_paired(m, &pairs),
                                None => point_edit::mirror_moves(m, &pts, ax, mirror_tol),
                            }
                        }
                        warp_hot |= self.pts.hot;
                        on_handle |= self.pts.on_handle;
                        grab_hot = out.hover_grab;
                        hover_pt = out.hover;
                        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                            self.pts.picked.clear();
                        }
                        // live preview: the art follows the pointer, not just
                        // the dots; put back before anything is committed
                        let dragging =
                            self.pts.drag.as_ref().filter(|d| d.grab != point_edit::Grab::Marquee);
                        let was_live = self.live_drag.is_some();
                        live_for(
                            &mut self.live_drag,
                            &mut s.puppet,
                            dragging.map(|_| LiveTarget::Mesh(mi)),
                        );
                        // Mirror Edit's twin (an object to one side) follows
                        // live too; found once as the drag starts
                        let was_twin = self.live_twin.is_some();
                        match (dragging.is_some(), mirror_x) {
                            (true, Some(axis)) => {
                                if self.live_twin.is_none() {
                                    let v = mirror_twin::View {
                                        axis,
                                        tol: mirror_tol,
                                        k_unit: 1.0 / (scale * c.pixels_per_unit),
                                        to_screen,
                                    };
                                    self.live_twin = mirror_twin::find(
                                        s,
                                        ayatsuri_core::edit::Target::ArtMesh(mi),
                                        &v,
                                    )
                                    .and_then(|(t, pairs)| {
                                        let lt = match t {
                                            ayatsuri_core::edit::Target::ArtMesh(j) => {
                                                LiveTarget::Mesh(j)
                                            }
                                            ayatsuri_core::edit::Target::Deformer(j) => {
                                                LiveTarget::Warp(j)
                                            }
                                            ayatsuri_core::edit::Target::Part(_) => return None,
                                        };
                                        Some((LiveDrag::start(&mut s.puppet, lt)?, pairs))
                                    });
                                }
                            }
                            _ => {
                                if let Some((l, _)) = self.live_twin.take() {
                                    l.restore(&mut s.puppet);
                                }
                            }
                        }
                        if let (Some(d), Some(l)) = (dragging, &self.live_drag) {
                            let k_unit = 1.0 / (scale * c.pixels_per_unit);
                            let mut shifts: Vec<(usize, Vec2)> = d
                                .from
                                .iter()
                                .filter_map(|&(i, p0)| Some((i, *pts.get(i)? - p0)))
                                .collect();
                            if let Some((tl, pairs)) = &self.live_twin {
                                let twin: Vec<(usize, Vec2)> = shifts
                                    .iter()
                                    .filter_map(|&(i, d)| Some((*pairs.get(i)?, vec2(-d.x, d.y))))
                                    .collect();
                                tl.show(&mut s.puppet, &twin, k_unit);
                            } else if let Some(ax) = mirror_x
                                && point_edit::straddles(&pts, ax, mirror_tol)
                            {
                                // the other side of this mesh, shown as it
                                // will land; its dots follow from the art
                                match ayatsuri_core::keyform::mesh_mirror_pairs(
                                    s.puppet.model(),
                                    mi,
                                ) {
                                    Some(pairs) => {
                                        point_edit::mirror_moves_paired(&mut shifts, &pairs)
                                    }
                                    None => {
                                        point_edit::mirror_moves(&mut shifts, &pts, ax, mirror_tol)
                                    }
                                }
                            }
                            l.show(&mut s.puppet, &shifts, k_unit);
                        }
                        if was_live || was_twin || self.live_drag.is_some() {
                            s.dirty = true;
                        }
                        if let Some(moved) = out.commit
                            && let Some(local) = s.puppet.mesh_local_positions(mi)
                        {
                            let twin = mirror_x.and_then(|axis| {
                                let v = mirror_twin::View {
                                    axis,
                                    tol: mirror_tol,
                                    k_unit: 1.0 / (scale * c.pixels_per_unit),
                                    to_screen,
                                };
                                mirror_twin::twin_moves(
                                    s,
                                    ayatsuri_core::edit::Target::ArtMesh(mi),
                                    &moved,
                                    &v,
                                )
                            });
                            let parent =
                                s.puppet.model().art_meshes.get(mi).and_then(|m| m.parent_deformer);
                            let k_unit = 1.0 / (scale * c.pixels_per_unit);
                            let moves: Vec<(usize, f32, f32)> = moved
                                .iter()
                                .map(|&(vi, d)| {
                                    let px = local.get(vi * 2).copied().unwrap_or(0.0);
                                    let py = local.get(vi * 2 + 1).copied().unwrap_or(0.0);
                                    let (dx, dy) = parent_delta(
                                        &s.puppet,
                                        parent,
                                        px,
                                        py,
                                        d.x * k_unit,
                                        d.y * k_unit,
                                    );
                                    (vi, dx, dy)
                                })
                                .collect();
                            let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                                .map(|i| s.puppet.value(i))
                                .collect();
                            let target = ayatsuri_core::edit::Target::ArtMesh(mi);
                            match ayatsuri_core::keyform::keyform_at(
                                s.puppet.model(),
                                target,
                                &values,
                            ) {
                                Some(k) => {
                                    if s.edit(|m| {
                                        ayatsuri_core::edit::move_vertices_in(
                                            m,
                                            mi,
                                            Some(k),
                                            &moves,
                                        )
                                    }) {
                                        log::debug!(
                                            "mesh {mi}: {} point(s) moved in keyform {k}",
                                            moves.len()
                                        );
                                        if let Some(t) = twin {
                                            mirror_twin::apply(s, t);
                                        }
                                    }
                                }
                                None => log::warn!(
                                    "the parameters are between keys: move them onto a key to edit this mesh"
                                ),
                            }
                        }
                        if let Some(icon) = point_edit::cursor_for(&self.pts, grab_hot) {
                            ui.ctx().set_cursor_icon(icon);
                        }
                    }
                    let (tris, _) = gidx.as_chunks::<3>();
                    let wire = mesh_wire(s, mi, self.disp.mesh_color);
                    let stroke = Stroke::new(self.disp.mesh_width, wire);
                    for &[a, b, cx] in tris {
                        let (Some(&s0), Some(&s1), Some(&s2)) =
                            (pts.get(a as usize), pts.get(b as usize), pts.get(cx as usize))
                        else {
                            continue;
                        };
                        vp.line_segment([s0, s1], stroke);
                        vp.line_segment([s1, s2], stroke);
                        vp.line_segment([s2, s0], stroke);
                    }
                    for (vi, p) in pts.iter().enumerate() {
                        let r =
                            if hover_pt == Some(vi) && self.pts.drag.is_none() { 4.0 } else { 1.8 };
                        vp.circle_filled(*p, r, wire);
                    }
                    draw_weights(vp, &pts, self.brush_w.get(&(1, mi)), self.disp.weight_color);
                    if !path_s.is_empty() {
                        draw_path(
                            vp,
                            &path_s,
                            self.path_width * scale,
                            self.path_hardness,
                            near_cp,
                        );
                    }
                    if editable {
                        point_edit::draw_overlay(&self.pts, vp, &pts, true, 0.0, grab_hot);
                    }
                }
            }
            Some(Sel::Deformer(_)) if many_bones => {
                // several bones picked: they turn, slide and scale together
                // with the arrow, each about its own joint (see multi_drag)
                let picked: Vec<usize> = def_group(self.selected, &self.def_pick)
                    .into_iter()
                    .filter(|d| !self.def_locked.contains(d))
                    .collect();
                if self.tool == Tool::Arrow && !space && !picked.is_empty() {
                    let bview = bones::View { origin, scale, canvas: c };
                    bones::multi_drag(
                        ui,
                        vp,
                        resp,
                        &mut self.bones,
                        s,
                        bview,
                        &picked,
                        ROT_RING,
                        self.disp.bone_color,
                        self.tool_opts.bones.lock_joints,
                    );
                } else {
                    self.bones.drop_multi(s);
                }
            }
            Some(Sel::Deformer(_)) if def_group(self.selected, &self.def_pick).len() > 1 => {
                // several deformers picked: one box over every warp's grid
                // and rotation deformer's origin moves, scales and rotates
                // them together, in the keyform the parameters sit on
                // a picked deformer inside another picked one rides along
                // with it, so only the outermost ones take the box (else
                // the inner ones would move twice); any level can be picked
                let picked = def_group(self.selected, &self.def_pick);
                let group: Vec<usize> = outermost(s.puppet.model(), &picked)
                    .into_iter()
                    .filter(|d| !self.def_locked.contains(d))
                    .collect();
                // (deformer, grid point; usize::MAX for a rotation origin)
                let mut owner: Vec<(usize, usize)> = Vec::new();
                let mut pts: Vec<Pos2> = Vec::new();
                let mut grids: Vec<(usize, u32, u32)> = Vec::new();
                for &d in &group {
                    if let Some((g, rows, cols)) = s.puppet.warp_grid(d) {
                        let base = pts.len();
                        for (gi, q) in g.as_chunks::<2>().0.iter().enumerate() {
                            pts.push(to_screen(q[0], q[1]));
                            owner.push((d, gi));
                        }
                        grids.push((base, rows, cols));
                    } else if let Some((x, y)) = s.puppet.rotation_local_origin(d) {
                        let parent =
                            s.puppet.model().deformers.get(d).and_then(|x| x.parent_deformer);
                        let (wx, wy) = match parent {
                            Some(p) => s.puppet.deformer_point(p as usize, x, y),
                            None => (x, y),
                        };
                        pts.push(to_screen(wx, wy));
                        owner.push((d, usize::MAX));
                    }
                }
                let editable =
                    matches!(self.tool, Tool::Arrow | Tool::Lasso) && !space && !pts.is_empty();
                let key =
                    group.iter().fold(0x51ed_usize, |h, d| h.wrapping_mul(31).wrapping_add(*d));
                let mut grab_hot = None;
                if editable {
                    self.pts.bind((4, key));
                    self.pts.weights = Vec::new();
                    let inp = point_edit::PtInput::read(ui, resp);
                    let opts = point_edit::PtOpts {
                        whole_box: true,
                        marquee: true,
                        lasso: self.tool == Tool::Lasso,
                        reach: 7.0,
                        pad: 0.0,
                    };
                    let mut out = point_edit::point_tool(&mut self.pts, &inp, &mut pts, &opts);
                    if self.pts.settling {
                        ui.ctx().request_repaint();
                    }
                    if let (Some(ax), Some(m)) = (mirror_x, &mut out.commit) {
                        point_edit::mirror_moves(m, &pts, ax, mirror_tol);
                    }
                    warp_hot |= self.pts.hot;
                    on_handle |= self.pts.on_handle;
                    grab_hot = out.hover_grab;
                    if let Some(icon) = point_edit::cursor_for(&self.pts, grab_hot) {
                        ui.ctx().set_cursor_icon(icon);
                    }
                    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.pts.picked.clear();
                    }
                    // the art follows the box while it is dragged
                    // with Ctrl the deformers move without what they hold,
                    // as in Cubism, so the art stays
                    group_live = true;
                    let keep_children = ui.input(|i| i.modifiers.command);
                    let from = self
                        .pts
                        .drag
                        .as_ref()
                        .filter(|d| {
                            d.grab != point_edit::Grab::Marquee
                                && out.commit.is_none()
                                && !keep_children
                        })
                        .map(|d| d.from.clone());
                    let objs: Vec<(GroupObj, usize)> = owner
                        .iter()
                        .map(|&(d, gi)| match gi {
                            usize::MAX => (GroupObj::Origin(d), 0),
                            _ => (GroupObj::Live(LiveTarget::Warp(d)), gi),
                        })
                        .collect();
                    let k_unit = 1.0 / (scale * c.pixels_per_unit);
                    if self.live_group.update(&mut s.puppet, from.as_deref(), &pts, &objs, k_unit) {
                        s.dirty = true;
                    }
                    if let Some(moved) = out.commit {
                        let k_unit = 1.0 / (scale * c.pixels_per_unit);
                        let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                            .map(|i| s.puppet.value(i))
                            .collect();
                        let mut per: std::collections::BTreeMap<usize, Vec<(usize, f32, f32)>> =
                            std::collections::BTreeMap::new();
                        let mut locals: std::collections::HashMap<usize, Vec<f32>> =
                            std::collections::HashMap::new();
                        let mut pivots: Vec<(usize, PivotMove)> = Vec::new();
                        for &(i, dv) in &moved {
                            let Some(&(d, gi)) = owner.get(i) else { continue };
                            // a rotation's centre moves as its pivot: what it
                            // holds stays
                            if gi == usize::MAX && keep_children {
                                if let Some(pm) =
                                    pivot_move(&s.puppet, d, dv.x * k_unit, dv.y * k_unit)
                                {
                                    pivots.push((d, pm));
                                }
                                continue;
                            }
                            let (px, py) = if gi == usize::MAX {
                                s.puppet.rotation_local_origin(d).unwrap_or((0.0, 0.0))
                            } else {
                                let local = locals.entry(d).or_insert_with(|| {
                                    s.puppet.warp_local_grid(d).unwrap_or_default()
                                });
                                (
                                    local.get(gi * 2).copied().unwrap_or(0.0),
                                    local.get(gi * 2 + 1).copied().unwrap_or(0.0),
                                )
                            };
                            let parent =
                                s.puppet.model().deformers.get(d).and_then(|x| x.parent_deformer);
                            let (dx, dy) = parent_delta(
                                &s.puppet,
                                parent,
                                px,
                                py,
                                dv.x * k_unit,
                                dv.y * k_unit,
                            );
                            per.entry(d).or_default().push((gi, dx, dy));
                        }
                        let mut plan = Vec::new();
                        let mut between = 0usize;
                        for (d, moves) in per {
                            let target = ayatsuri_core::edit::Target::Deformer(d);
                            match ayatsuri_core::keyform::keyform_at(
                                s.puppet.model(),
                                target,
                                &values,
                            ) {
                                Some(k) => plan.push((d, k, moves)),
                                None => between += 1,
                            }
                        }
                        let count = plan.len() + pivots.len();
                        if count > 0
                            && s.edit(|m| {
                                let mut any = false;
                                for (d, (deltas, child)) in &pivots {
                                    any |= ayatsuri_core::edit::move_rotation_pivot(
                                        m, *d, deltas, *child,
                                    );
                                }
                                for (d, k, moves) in &plan {
                                    match moves.first() {
                                        Some(&(usize::MAX, dx, dy)) => {
                                            any |= ayatsuri_core::edit::move_rotation_origin_in(
                                                m, *d, *k, dx, dy,
                                            );
                                        }
                                        _ if keep_children => {
                                            any |=
                                                ayatsuri_core::edit::move_warp_points_keep_children(
                                                    m, *d, *k, moves,
                                                );
                                        }
                                        _ => {
                                            any |= ayatsuri_core::edit::move_warp_points(
                                                m,
                                                *d,
                                                Some(*k),
                                                moves,
                                            );
                                        }
                                    }
                                }
                                any
                            })
                        {
                            log::debug!("{count} deformers moved together");
                        }
                        if between > 0 {
                            log::warn!(
                                "{between} deformer(s) sit between keys and did not move: put the parameters on a key"
                            );
                        }
                    }
                }
                let stroke = Stroke::new(1.0, theme::pal().accent.gamma_multiply(0.8));
                for &(base, rows, cols) in &grids {
                    let stride = cols as usize + 1;
                    let at = |r: usize, c2: usize| pts.get(base + r * stride + c2).copied();
                    for r in 0..=rows as usize {
                        for c2 in 0..=cols as usize {
                            let Some(p) = at(r, c2) else { continue };
                            if let Some(q) = at(r, c2 + 1).filter(|_| c2 < cols as usize) {
                                vp.line_segment([p, q], stroke);
                            }
                            if let Some(q) = at(r + 1, c2).filter(|_| r < rows as usize) {
                                vp.line_segment([p, q], stroke);
                            }
                        }
                    }
                }
                for (p, &(_, gi)) in pts.iter().zip(&owner) {
                    if gi == usize::MAX {
                        vp.circle_stroke(*p, 5.0, Stroke::new(1.5, theme::pal().accent));
                    }
                    vp.circle_filled(*p, 2.0, theme::pal().accent);
                }
                if editable {
                    point_edit::draw_overlay(&self.pts, vp, &pts, true, 0.0, grab_hot);
                }
            }
            Some(Sel::Deformer(di)) => {
                if let Some((grid, rows, cols)) = s.puppet.warp_grid(di) {
                    // Cubism's warp editing: the box around the grid moves,
                    // scales (red dots; Shift keeps the aspect, Alt from the
                    // centre) and rotates (just outside) the whole warp; click,
                    // Shift+click or drag a rectangle to pick grid points and
                    // the box works on those. Edits land in the keyform the
                    // parameters sit on, as one undo step per drag.
                    let stride = cols as usize + 1;
                    let (gp, _) = grid.as_chunks::<2>();
                    let mut screen_pts: Vec<Pos2> =
                        gp.iter().map(|p| to_screen(p[0], p[1])).collect();
                    let mut warp_commit: Option<Vec<(usize, f32, f32)>> = None;
                    let mut bez_grid: Option<Vec<f32>> = None;
                    let mut warp_commit_screen = false;
                    let editable = matches!(self.tool, Tool::Arrow | Tool::Lasso)
                        && !space
                        && !self.def_locked.contains(&di);
                    let mut grab_hot = None;
                    let mut hover_pt = None;
                    // the Bezier control lattice, fitted to the grid in the
                    // warp's parent space and drawn through the parent
                    let parent =
                        s.puppet.model().deformers.get(di).and_then(|de| de.parent_deformer);
                    let to_scr = |x: f32, y: f32| match parent {
                        Some(p) => {
                            let (mx, my) = s.puppet.deformer_point(p as usize, x, y);
                            to_screen(mx, my)
                        }
                        None => to_screen(x, y),
                    };
                    let bez_mode = editable && self.warp_bezier;
                    let mut bez: Option<(ayatsuri_core::bezier::Lattice, Vec<Pos2>)> = None;
                    let mut bez_hover: Option<usize> = None;
                    let mut bez_busy = false;
                    if bez_mode && let Some(local) = s.puppet.warp_local_grid(di) {
                        let (bw, bh) = if self.edit_level >= 3 {
                            (1, 1)
                        } else {
                            self.bezier_div
                                .get(&di)
                                .copied()
                                .unwrap_or((2.min(cols as usize), 2.min(rows as usize)))
                        };
                        let inp = point_edit::PtInput::read(ui, resp);
                        let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                            .map(|i| s.puppet.value(i))
                            .collect();
                        let keyform = ayatsuri_core::keyform::keyform_at(
                            s.puppet.model(),
                            ayatsuri_core::edit::Target::Deformer(di),
                            &values,
                        );
                        let kept = keyform
                            .and_then(|k| s.bezier_nets.get(&(di, k)))
                            .filter(|l| l.bw == bw && l.bh == bh)
                            .filter(|l| {
                                let made = l.to_grid(cols as usize, rows as usize);
                                let extent =
                                    local.iter().fold(0.0f32, |a, v| a.max(v.abs())).max(1e-6);
                                made.len() == local.len()
                                    && made
                                        .iter()
                                        .zip(&local)
                                        .all(|(a, b)| (a - b).abs() <= extent * 1e-4)
                            })
                            .cloned();
                        let mut lat = match &self.bez_drag {
                            Some(d) if d.deformer == di => d.lattice.clone(),
                            _ => kept.unwrap_or_else(|| {
                                ayatsuri_core::bezier::Lattice::fit(
                                    &local,
                                    cols as usize,
                                    rows as usize,
                                    bw,
                                    bh,
                                )
                            }),
                        };
                        let net_s: Vec<Pos2> = lat.net.iter().map(|&(x, y)| to_scr(x, y)).collect();
                        // a drag decides its grab where the button went down
                        let probe = if inp.drag_started { inp.origin.or(inp.ptr) } else { inp.ptr };
                        bez_hover = probe.and_then(|p| {
                            net_s
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| {
                                    lat.kind(*i) != ayatsuri_core::bezier::NetPoint::Inner
                                })
                                .map(|(i, q)| (i, q.distance(p)))
                                .filter(|(_, d)| *d < 8.0)
                                .min_by(|a, b| a.1.total_cmp(&b.1))
                                .map(|(i, _)| i)
                        });
                        if inp.drag_started
                            && self.bez_drag.is_none()
                            && let (Some(idx), Some(start)) =
                                (bez_hover, inp.origin.or(inp.press).or(inp.ptr))
                        {
                            self.bez_drag = Some(BezierDrag {
                                deformer: di,
                                idx,
                                start,
                                ptr: start,
                                lattice: lat.clone(),
                                local: local.clone(),
                            });
                        }
                        if let Some(d) = &mut self.bez_drag
                            && d.deformer == di
                        {
                            bez_busy = true;
                            if let Some(p) = inp.ptr {
                                d.ptr = p;
                            }
                            // screen motion to the warp's parent space, through
                            // the parent's local jacobian at the grabbed point
                            let k_unit = 1.0 / (scale * c.pixels_per_unit);
                            let at = d.lattice.net.get(d.idx).copied().unwrap_or((0.0, 0.0));
                            let sd = d.ptr - d.start;
                            let sd =
                                if inp.shift { crate::point_edit::axis_locked(sd) } else { sd };
                            let (dx, dy) = parent_delta(
                                &s.puppet,
                                parent,
                                at.0,
                                at.1,
                                sd.x * k_unit,
                                sd.y * k_unit,
                            );
                            lat = d.lattice.clone();
                            let mut moving = vec![d.idx];
                            if lat.kind(d.idx) == ayatsuri_core::bezier::NetPoint::Anchor {
                                moving.extend(lat.handles_of(d.idx));
                            }
                            for i in moving {
                                if let Some(q) = lat.net.get_mut(i) {
                                    q.0 += dx;
                                    q.1 += dy;
                                }
                            }
                            lat.derive_inner();
                            let new_grid = lat.to_grid(cols as usize, rows as usize);
                            bez_grid = Some(new_grid.clone());
                            let (ng, _) = new_grid.as_chunks::<2>();
                            for (sp, &[x, y]) in screen_pts.iter_mut().zip(ng) {
                                *sp = to_scr(x, y);
                            }
                            if inp.drag_stopped || !inp.any_down {
                                let (old, _) = d.local.as_chunks::<2>();
                                let moves: Vec<(usize, f32, f32)> = ng
                                    .iter()
                                    .zip(old)
                                    .enumerate()
                                    .map(|(gi, (&[nx, ny], &[ox, oy]))| (gi, nx - ox, ny - oy))
                                    .filter(|(_, x, y)| x.abs() > 1e-7 || y.abs() > 1e-7)
                                    .collect();
                                self.bez_drag = None;
                                bez_busy = false;
                                warp_commit = Some(moves);
                                if let Some(k) = keyform {
                                    if s.bezier_nets.len() > 256 {
                                        s.bezier_nets.clear();
                                    }
                                    s.bezier_nets.insert((di, k), lat.clone());
                                    s.modified = true;
                                }
                            }
                        }
                        let net_now: Vec<Pos2> =
                            lat.net.iter().map(|&(x, y)| to_scr(x, y)).collect();
                        bez = Some((lat, net_now));
                    }
                    if bez_hover.is_some() || bez_busy {
                        ui.ctx().set_cursor_icon(if bez_busy {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::PointingHand
                        });
                    }
                    if editable && !bez_busy && bez_hover.is_none() {
                        self.pts.bind((2, di));
                        // a brush selection drives division points, not handles
                        self.pts.weights = if self.warp_bezier {
                            Vec::new()
                        } else {
                            self.brush_w.get(&(2, di)).cloned().unwrap_or_default()
                        };
                        let inp = point_edit::PtInput::read(ui, resp);
                        let reach = if self.warp_bezier { 0.0 } else { 8.0 };
                        // in Bezier mode the box stands off the grid so its dots
                        // don't sit on the outer anchors
                        let opts = point_edit::PtOpts {
                            whole_box: true,
                            marquee: !self.warp_bezier,
                            lasso: self.tool == Tool::Lasso,
                            reach,
                            pad: if self.warp_bezier { 16.0 } else { 0.0 },
                        };
                        let mut out =
                            point_edit::point_tool(&mut self.pts, &inp, &mut screen_pts, &opts);
                        if self.pts.settling {
                            ui.ctx().request_repaint();
                        }
                        if let (Some(ax), Some(m)) = (mirror_x, &mut out.commit) {
                            point_edit::mirror_moves(m, &screen_pts, ax, mirror_tol);
                        }
                        warp_hot = self.pts.hot;
                        on_handle |= self.pts.on_handle;
                        if let Some(m) = out.commit {
                            warp_commit =
                                Some(m.into_iter().map(|(gi, d)| (gi, d.x, d.y)).collect());
                            warp_commit_screen = true;
                        }
                        grab_hot = out.hover_grab;
                        hover_pt = out.hover;
                        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                            self.pts.picked.clear();
                        }
                        if let Some(icon) = point_edit::cursor_for(&self.pts, grab_hot) {
                            ui.ctx().set_cursor_icon(icon);
                        }
                    }
                    if bez_hover.is_some() || bez_busy {
                        warp_hot = true;
                        on_handle = true;
                    }
                    // live preview: whatever the warp holds follows the drag;
                    // put back before the real edit below
                    let point_drag = self
                        .pts
                        .drag
                        .as_ref()
                        .filter(|d| d.grab != point_edit::Grab::Marquee)
                        .map(|d| d.from.clone());
                    // Ctrl moves the warp without what it holds, as in
                    // Cubism: only the grid follows the drag, the art stays
                    let keep_children = ui.input(|i| i.modifiers.command);
                    let live_target = (!keep_children
                        && (self.bez_drag.is_some() || point_drag.is_some()))
                    .then_some(LiveTarget::Warp(di));
                    if std::env::var_os("AYATSURI_DEV_DEFORMER").is_some() {
                        if !self.dev_def_logged {
                            self.dev_def_logged = true;
                            let ppp = ui.ctx().pixels_per_point();
                            for (gi, sp) in screen_pts.iter().enumerate() {
                                log::info!(
                                    "dev warp point {gi} at {:.0} {:.0}",
                                    sp.x * ppp,
                                    sp.y * ppp
                                );
                            }
                        }
                        if live_target.is_some() {
                            log::debug!(
                                "dev warp live: bez_drag {} point_drag {} bez_grid {} live {}",
                                self.bez_drag.is_some(),
                                point_drag.is_some(),
                                bez_grid.as_ref().map_or(0, Vec::len),
                                self.live_drag.as_ref().map_or("none".to_string(), |l| format!(
                                    "{:?} base {}",
                                    l.target,
                                    l.base.len()
                                ))
                            );
                        }
                    }
                    let was_live = self.live_drag.is_some();
                    live_for(&mut self.live_drag, &mut s.puppet, live_target);
                    if let Some(l) = &self.live_drag {
                        match (&bez_grid, &point_drag) {
                            (Some(grid), _) if self.bez_drag.is_some() => {
                                l.show_local(&mut s.puppet, grid);
                            }
                            (_, Some(from)) => {
                                let k_unit = 1.0 / (scale * c.pixels_per_unit);
                                let shifts: Vec<(usize, Vec2)> = from
                                    .iter()
                                    .filter_map(|&(i, p0)| Some((i, *screen_pts.get(i)? - p0)))
                                    .collect();
                                l.show(&mut s.puppet, &shifts, k_unit);
                            }
                            _ => {}
                        }
                    }
                    if was_live || self.live_drag.is_some() {
                        s.dirty = true;
                    }
                    // land the edit in the keyform the parameters sit on. Box
                    // and point drags hand back screen offsets; Bezier drags
                    // hand back parent-space ones already
                    if let Some(moved) = warp_commit.take() {
                        // Mirror Edit's twin, for point and box drags (Bezier
                        // moves are in parent space already, and stay one-sided)
                        let twin = match mirror_x {
                            Some(axis) if warp_commit_screen && !keep_children => {
                                let screen: Vec<(usize, Vec2)> =
                                    moved.iter().map(|&(gi, x, y)| (gi, vec2(x, y))).collect();
                                let v = mirror_twin::View {
                                    axis,
                                    tol: mirror_tol,
                                    k_unit: 1.0 / (scale * c.pixels_per_unit),
                                    to_screen,
                                };
                                mirror_twin::twin_moves(
                                    s,
                                    ayatsuri_core::edit::Target::Deformer(di),
                                    &screen,
                                    &v,
                                )
                            }
                            _ => None,
                        };
                        let k_unit = 1.0 / (scale * c.pixels_per_unit);
                        let moves: Vec<(usize, f32, f32)> = if warp_commit_screen {
                            let local = s.puppet.warp_local_grid(di).unwrap_or_default();
                            moved
                                .iter()
                                .map(|&(gi, sx, sy)| {
                                    let px = local.get(gi * 2).copied().unwrap_or(0.0);
                                    let py = local.get(gi * 2 + 1).copied().unwrap_or(0.0);
                                    let (dx, dy) = parent_delta(
                                        &s.puppet,
                                        parent,
                                        px,
                                        py,
                                        sx * k_unit,
                                        sy * k_unit,
                                    );
                                    (gi, dx, dy)
                                })
                                .collect()
                        } else {
                            moved
                        };
                        let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                            .map(|i| s.puppet.value(i))
                            .collect();
                        let target = ayatsuri_core::edit::Target::Deformer(di);
                        let old_local = s.puppet.warp_local_grid(di).unwrap_or_default();
                        match ayatsuri_core::keyform::keyform_at(s.puppet.model(), target, &values)
                        {
                            Some(k) => {
                                if !moves.is_empty()
                                    && s.edit(|m| {
                                        if keep_children {
                                            ayatsuri_core::edit::move_warp_points_keep_children(
                                                m, di, k, &moves,
                                            )
                                        } else {
                                            ayatsuri_core::edit::move_warp_points(
                                                m,
                                                di,
                                                Some(k),
                                                &moves,
                                            )
                                        }
                                    })
                                {
                                    log::debug!(
                                        "warp {di}: {} grid point(s) moved in keyform {k}",
                                        moves.len()
                                    );
                                    if let Some(t) = twin {
                                        mirror_twin::apply(s, t);
                                    }
                                    if warp_commit_screen
                                        && let Some(l) = s.bezier_nets.get(&(di, k)).cloned()
                                        && let Some(new_local) = s.puppet.warp_local_grid(di)
                                    {
                                        let extent = old_local
                                            .iter()
                                            .fold(0.0f32, |a, v| a.max(v.abs()))
                                            .max(1e-6);
                                        let tol = extent * 1e-4;
                                        let made = l.to_grid(cols as usize, rows as usize);
                                        let was_theirs = made.len() == old_local.len()
                                            && made
                                                .iter()
                                                .zip(&old_local)
                                                .all(|(a, b)| (a - b).abs() <= tol);
                                        match ayatsuri_core::bezier::affine_between(
                                            &old_local, &new_local, tol,
                                        ) {
                                            Some(a) if was_theirs => {
                                                s.bezier_nets.insert((di, k), l.mapped(a));
                                            }
                                            _ => {
                                                s.bezier_nets.remove(&(di, k));
                                            }
                                        }
                                    }
                                }
                            }
                            None => log::warn!(
                                "the parameters are between keys: move them onto a key to edit this warp"
                            ),
                        }
                    }

                    // in Bezier mode the division points are only a readout: grey
                    let grid_col = if bez.is_some() {
                        Color32::from_gray(150).gamma_multiply(0.6)
                    } else {
                        self.disp.warp_color
                    };
                    let stroke = Stroke::new(1.0, grid_col);
                    for r in 0..=rows as usize {
                        for q in 0..=cols as usize {
                            let gi = r * stride + q;
                            let Some(&pa) = screen_pts.get(gi) else { continue };
                            if q < cols as usize
                                && let Some(&b) = screen_pts.get(gi + 1)
                            {
                                vp.line_segment([pa, b], stroke);
                            }
                            if r < rows as usize
                                && let Some(&b) = screen_pts.get(gi + stride)
                            {
                                vp.line_segment([pa, b], stroke);
                            }
                            if hover_pt == Some(gi) && self.pts.drag.is_none() {
                                vp.circle(
                                    pa,
                                    4.0,
                                    theme::pal().accent,
                                    Stroke::new(1.0, theme::pal().warp_green),
                                );
                            } else if bez.is_some() {
                                vp.circle_filled(pa, 1.3, grid_col);
                            } else {
                                vp.circle_filled(pa, 2.2, grid_col);
                            }
                        }
                    }
                    draw_weights(
                        vp,
                        &screen_pts,
                        self.brush_w.get(&(2, di)),
                        self.disp.weight_color,
                    );
                    if let Some((lat, net_s)) = &bez {
                        let green = self.disp.warp_color;
                        for (i, &p) in net_s.iter().enumerate() {
                            if lat.kind(i) != ayatsuri_core::bezier::NetPoint::Anchor {
                                continue;
                            }
                            for h in lat.handles_of(i) {
                                if let Some(&hp) = net_s.get(h) {
                                    vp.line_segment([p, hp], Stroke::new(1.2, green));
                                    let hot = bez_hover == Some(h);
                                    let col = if hot { theme::pal().accent } else { green };
                                    vp.circle_filled(hp, if hot { 4.0 } else { 2.6 }, col);
                                }
                            }
                            let hot = bez_hover == Some(i);
                            vp.circle(
                                p,
                                if hot { 5.5 } else { 4.2 },
                                if hot { theme::pal().accent } else { green },
                                Stroke::new(1.0, Color32::WHITE),
                            );
                        }
                    }
                    if editable && !bez_busy {
                        point_edit::draw_overlay(
                            &self.pts,
                            vp,
                            &screen_pts,
                            true,
                            if self.warp_bezier { 16.0 } else { 0.0 },
                            grab_hot,
                        );
                    }
                } else if let Some(rot) = s.puppet.rotation_state(di) {
                    let mut o = to_screen(rot.origin.x, rot.origin.y);
                    let mut angle = rot.angle;
                    let ptr = ui.ctx().input(|i| i.pointer.latest_pos());

                    // live preview while a grab is in flight
                    if let Some(d) = &self.rot_drag
                        && d.deformer == di
                    {
                        let shift = ui.input(|i| i.modifiers.shift);
                        if d.turning && !d.handle_only && d.ik.is_none() {
                            angle += d.turn(shift);
                        } else if !d.turning
                            && !d.scaling
                            && let Some(ptr) = ptr
                            && resp.dragged()
                        {
                            o = ptr;
                        }
                    }
                    let a = angle.to_radians();
                    let handle = self.rot_handle.get(&di).copied().unwrap_or(26.0);
                    let dir = vec2(a.sin(), -a.cos()) * handle;
                    // a bone turns by its tip or anywhere along it
                    let bone_tip = if self.prefs.bones_on() {
                        ayatsuri_core::bone_edit::bone_ends(&s.puppet, di)
                            .map(|(_, t)| to_screen(t.0, t.1))
                            .filter(|t| t.distance(o) > 9.0)
                    } else {
                        None
                    };
                    let tip = bone_tip.unwrap_or(o + dir);
                    let on_bone = |p: Pos2| bone_tip.is_some() && bones::near_segment(p, o, tip);

                    // a drag only starts once the pointer has gone past the
                    // click distance (wider in pen mode), so what it grabs
                    // is where the press began, not where the pointer is now
                    let press = ui.ctx().input(|i| i.pointer.press_origin());
                    let at = if resp.drag_started() { press.or(ptr) } else { ptr };
                    // Lock joints: a bone on a parent bone turns from its
                    // joint instead of sliding off it
                    let joint_held = bone_tip.is_some()
                        && self.tool_opts.bones.lock_joints
                        && bones::joint_held(s.puppet.model(), di);
                    let near_origin = at.is_some_and(|p| p.distance(o) < 9.0)
                        && self.rot_drag.is_none()
                        && !joint_held;
                    let near_tip = at.is_some_and(|p| p.distance(tip) < 9.0 || on_bone(p))
                        && !near_origin
                        && self.rot_drag.is_none();
                    // the round scale handle: the ring around the centre
                    let near_ring = at.is_some_and(|p| (p.distance(o) - ROT_RING).abs() < 5.0)
                        && !near_origin
                        && !near_tip
                        && self.rot_drag.is_none();
                    if !space && !matches!(self.tool, Tool::Bone | Tool::WeightPaint) {
                        if resp.drag_started()
                            && !self.def_locked.contains(&di)
                            && (near_origin || near_tip || near_ring)
                            && let Some(ptr) = ptr
                            && let Some(local) = s.puppet.rotation_local_origin(di)
                        {
                            let start = press.unwrap_or(ptr);
                            // the way already come before the drag started,
                            // less this frame's step, which the drag adds
                            let ahead = (ptr - start) - resp.drag_delta();
                            let (wx, wy) = (
                                ahead.x / (scale * c.pixels_per_unit),
                                ahead.y / (scale * c.pixels_per_unit),
                            );
                            let parent = s
                                .puppet
                                .model()
                                .deformers
                                .get(di)
                                .and_then(|de| de.parent_deformer);
                            let (dx, dy) = if near_tip {
                                (0.0, 0.0)
                            } else {
                                parent_delta(&s.puppet, parent, local.0, local.1, wx, wy)
                            };
                            let mods = ui.input(|i| i.modifiers);
                            // Auto IK: a bone's tip drags its chain along
                            let ik = (near_tip
                                && bone_tip.is_some()
                                && self.tool_opts.bones.auto_ik
                                && !mods.command
                                && !mods.alt)
                                .then(|| {
                                    let model = s.puppet.model();
                                    let chain = ayatsuri_core::bone_edit::auto_ik_chain(
                                        model,
                                        di,
                                        self.tool_opts.bones.ik_chain,
                                    );
                                    let values: Vec<f32> = (0..model.parameters.len())
                                        .map(|i| s.puppet.value(i))
                                        .collect();
                                    let base = chain
                                        .iter()
                                        .map(|&b| {
                                            let k = ayatsuri_core::keyform::keyform_at(
                                                model,
                                                ayatsuri_core::edit::Target::Deformer(b),
                                                &values,
                                            )?;
                                            let r = model.deformers.get(b)?.kind.rotation()?;
                                            Some((k, *r.angles.get(k)?))
                                        })
                                        .collect();
                                    let turns = vec![0.0; chain.len()];
                                    IkDrag { chain, base, turns }
                                });
                            self.rot_drag = Some(RotDrag {
                                deformer: di,
                                turning: near_tip,
                                local_origin: local,
                                dx,
                                dy,
                                wx: if near_tip { 0.0 } else { wx },
                                wy: if near_tip { 0.0 } else { wy },
                                degrees: 0.0,
                                last_ptr: start,
                                keep: ui.input(|i| i.modifiers.command),
                                handle_only: near_tip && ui.input(|i| i.modifiers.alt),
                                origin_base: None,
                                scaling: near_ring,
                                scale_from: (start - o).length().max(1.0),
                                factor: 1.0,
                                scale_base: None,
                                ik,
                            });
                        }
                        // live turn: what the rotation holds swings with the
                        // handle; the angles go back before the real edit
                        let turning_now = self.rot_drag.as_ref().filter(|d| {
                            d.turning
                                && d.deformer == di
                                && !d.keep
                                && !d.handle_only
                                && d.ik.is_none()
                        });
                        let shift_now = ui.input(|i| i.modifiers.shift);
                        match (turning_now, &self.rot_live) {
                            (Some(d), _) => {
                                if self.rot_live.as_ref().is_none_or(|(rd, _)| *rd != di)
                                    && let Some(a) = s.puppet.rotation_angles_mut(di)
                                {
                                    self.rot_live = Some((di, a.to_vec()));
                                }
                                let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                                    .map(|i| s.puppet.value(i))
                                    .collect();
                                let at = ayatsuri_core::keyform::keyform_at(
                                    s.puppet.model(),
                                    ayatsuri_core::edit::Target::Deformer(di),
                                    &values,
                                );
                                let turn = d.turn(shift_now);
                                if let Some((_, base)) = &self.rot_live
                                    && let Some(a) = s.puppet.rotation_angles_mut(di)
                                    && a.len() == base.len()
                                {
                                    for (k, (x, b)) in a.iter_mut().zip(base).enumerate() {
                                        *x = if at == Some(k) { b + turn } else { *b };
                                    }
                                    s.dirty = true;
                                }
                            }
                            (None, Some(_)) => {
                                if let Some((rd, base)) = self.rot_live.take()
                                    && let Some(a) = s.puppet.rotation_angles_mut(rd)
                                    && a.len() == base.len()
                                {
                                    a.copy_from_slice(&base);
                                    s.dirty = true;
                                }
                            }
                            (None, None) => {}
                        }
                        if resp.dragged()
                            && let Some(ptr) = ptr
                            && let Some(d) = &mut self.rot_drag
                            && d.deformer == di
                        {
                            if d.scaling {
                                d.factor = ((ptr - o).length() / d.scale_from).clamp(0.05, 20.0);
                                // without Ctrl the art grows with it, live in
                                // the keyform the parameters sit on
                                if !d.keep {
                                    if d.scale_base.is_none() {
                                        let values: Vec<f32> =
                                            (0..s.puppet.model().parameters.len())
                                                .map(|i| s.puppet.value(i))
                                                .collect();
                                        let target = ayatsuri_core::edit::Target::Deformer(di);
                                        if let Some(k) = ayatsuri_core::keyform::keyform_at(
                                            s.puppet.model(),
                                            target,
                                            &values,
                                        ) && let Some(base) = s
                                            .puppet
                                            .rotation_scales_mut(di)
                                            .and_then(|v| v.get(k).copied())
                                        {
                                            d.scale_base = Some((k, base));
                                        }
                                    }
                                    if let Some((k, base)) = d.scale_base
                                        && let Some(v) = s
                                            .puppet
                                            .rotation_scales_mut(di)
                                            .and_then(|v| v.get_mut(k))
                                    {
                                        *v = base * d.factor;
                                        s.dirty = true;
                                    }
                                }
                            } else if let Some(ik) = &mut d.ik {
                                // from the pose shown (last frame's turns in),
                                // the turns still wanted, added to the rest
                                let view = bones::View { origin, scale, canvas: c };
                                let goal = view.model(ptr);
                                if let Some(more) = s.puppet.reach(&ik.chain, goal) {
                                    for (i, (&b, add)) in ik.chain.iter().zip(more).enumerate() {
                                        let (Some(Some((k, a0))), Some(t)) =
                                            (ik.base.get(i), ik.turns.get_mut(i))
                                        else {
                                            continue;
                                        };
                                        *t += add;
                                        if let Some(a) = s
                                            .puppet
                                            .rotation_angles_mut(b)
                                            .and_then(|v| v.get_mut(*k))
                                        {
                                            *a = a0 + *t;
                                            s.dirty = true;
                                        }
                                    }
                                }
                            } else if d.turning && d.handle_only {
                                self.rot_handle.insert(di, (ptr - o).length().clamp(12.0, 600.0));
                            } else if d.turning {
                                let prev = d.last_ptr - o;
                                let cur = ptr - o;
                                if prev.length() > 2.0 && cur.length() > 2.0 {
                                    let mut diff = cur.y.atan2(cur.x) - prev.y.atan2(prev.x);
                                    while diff > std::f32::consts::PI {
                                        diff -= std::f32::consts::TAU;
                                    }
                                    while diff < -std::f32::consts::PI {
                                        diff += std::f32::consts::TAU;
                                    }
                                    d.degrees += diff.to_degrees();
                                }
                                d.last_ptr = ptr;
                            } else {
                                let parent = s
                                    .puppet
                                    .model()
                                    .deformers
                                    .get(di)
                                    .and_then(|de| de.parent_deformer);
                                let delta = resp.drag_delta();
                                let mdx = delta.x / (scale * c.pixels_per_unit);
                                let mdy = delta.y / (scale * c.pixels_per_unit);
                                let px = d.local_origin.0 + d.dx;
                                let py = d.local_origin.1 + d.dy;
                                let (ldx, ldy) = parent_delta(&s.puppet, parent, px, py, mdx, mdy);
                                d.dx += ldx;
                                d.dy += ldy;
                                d.wx += mdx;
                                d.wy += mdy;
                                // without Ctrl the art comes along: the origin
                                // of the keyform the parameters sit on moves
                                // live, put back before the real edit
                                if !d.keep {
                                    if d.origin_base.is_none() {
                                        let values: Vec<f32> =
                                            (0..s.puppet.model().parameters.len())
                                                .map(|i| s.puppet.value(i))
                                                .collect();
                                        let target = ayatsuri_core::edit::Target::Deformer(di);
                                        if let Some(k) = ayatsuri_core::keyform::keyform_at(
                                            s.puppet.model(),
                                            target,
                                            &values,
                                        ) && let Some((x, y)) =
                                            s.puppet.rotation_origin_mut(di, k)
                                        {
                                            d.origin_base = Some((k, *x, *y));
                                        }
                                    }
                                    if let Some((k, bx, by)) = d.origin_base
                                        && let Some((x, y)) = s.puppet.rotation_origin_mut(di, k)
                                    {
                                        (*x, *y) = (bx + d.dx, by + d.dy);
                                        s.dirty = true;
                                    }
                                }
                            }
                        }
                        if resp.drag_stopped()
                            && let Some(d) = self.rot_drag.take()
                            && d.deformer == di
                        {
                            // the live angles and origin go back first; the
                            // edit below changes the real model once
                            if let Some((rd, base)) = self.rot_live.take()
                                && let Some(a) = s.puppet.rotation_angles_mut(rd)
                                && a.len() == base.len()
                            {
                                a.copy_from_slice(&base);
                            }
                            if let Some((k, bx, by)) = d.origin_base
                                && let Some((x, y)) = s.puppet.rotation_origin_mut(di, k)
                            {
                                (*x, *y) = (bx, by);
                                s.dirty = true;
                            }
                            if let Some((k, base)) = d.scale_base
                                && let Some(v) =
                                    s.puppet.rotation_scales_mut(di).and_then(|v| v.get_mut(k))
                            {
                                *v = base;
                                s.dirty = true;
                            }
                            // Auto IK: the chain's live angles go back, then
                            // its turns go in as one edit
                            if let Some(ik) = &d.ik {
                                for (&b, base) in ik.chain.iter().zip(&ik.base) {
                                    if let Some((k, a0)) = *base
                                        && let Some(a) = s
                                            .puppet
                                            .rotation_angles_mut(b)
                                            .and_then(|v| v.get_mut(k))
                                    {
                                        *a = a0;
                                        s.dirty = true;
                                    }
                                }
                                let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                                    .map(|i| s.puppet.value(i))
                                    .collect();
                                let mut left = Vec::new();
                                if s.edit(|m| {
                                    let (changed, skipped) = ayatsuri_core::bone_edit::turn_chain(
                                        m, &ik.chain, &ik.turns, &values,
                                    );
                                    left = skipped;
                                    changed
                                }) {
                                    log::debug!("auto IK bent {:?}", ik.chain);
                                }
                                if !left.is_empty() {
                                    set_notice(
                                        &mut self.notice,
                                        crate::i18n::tr(
                                            "Some bones of the chain are between keys and did not turn. Move the parameters onto a key.",
                                        ),
                                    );
                                }
                            }
                            // meshes weighted to bones under it: without Ctrl
                            // they bend and stay bent, so their bones are
                            // bound where they were read from so far; with
                            // Ctrl they are bound again where they now sit
                            if !d.keep {
                                s.amend(|m| ayatsuri_core::bone_edit::pin_binds(m, di));
                            }
                            let keep_from = d.keep.then(|| s.puppet.model().clone());
                            let deg = d.turn(ui.input(|i| i.modifiers.shift));
                            if d.scaling {
                                let (dfm, f) = (d.deformer, d.factor);
                                if (f - 1.0).abs() > 1e-4 {
                                    let done = match (d.keep, d.scale_base) {
                                        (true, _) => s.edit(|m| {
                                            ayatsuri_core::edit::scale_rotation_keep_children(
                                                m, dfm, f,
                                            )
                                        }),
                                        (false, Some((k, _))) => s.edit(|m| {
                                            ayatsuri_core::edit::scale_rotation_in(m, dfm, k, f)
                                        }),
                                        (false, None) => {
                                            log::warn!(
                                                "the parameters are between keys: move them onto a key to scale this rotation deformer"
                                            );
                                            false
                                        }
                                    };
                                    if done {
                                        log::debug!(
                                            "rotation {dfm} scaled x{f:.3}{}",
                                            if d.keep { " alone" } else { "" }
                                        );
                                    }
                                }
                            } else if d.turning && d.handle_only {
                                // only the handle's length, already shown
                            } else if d.turning && d.keep && deg.abs() > 1e-3 {
                                let dfm = d.deformer;
                                if s.edit(|m| {
                                    ayatsuri_core::edit::rotate_rotation_keep_children(m, dfm, deg)
                                }) {
                                    log::debug!("rotation {dfm} turned {deg:.2} deg alone");
                                }
                            } else if !d.turning
                                && !d.keep
                                && let Some((k, _, _)) = d.origin_base
                                && (d.dx != 0.0 || d.dy != 0.0)
                            {
                                let (dfm, dx, dy) = (d.deformer, d.dx, d.dy);
                                if s.edit(|m| {
                                    ayatsuri_core::edit::move_rotation_origin_in(m, dfm, k, dx, dy)
                                }) {
                                    log::debug!(
                                        "rotation {dfm} moved with its art in keyform {k} ({dx:.3}, {dy:.3})"
                                    );
                                }
                            } else if d.turning && deg.abs() > 1e-3 {
                                let dfm = d.deformer;
                                // only the keyform the parameters sit on turns
                                // (a blend shape's, with its parameter on a key)
                                let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                                    .map(|i| s.puppet.value(i))
                                    .collect();
                                match ayatsuri_core::keyform::keyform_at(
                                    s.puppet.model(),
                                    ayatsuri_core::edit::Target::Deformer(dfm),
                                    &values,
                                ) {
                                    Some(k) => {
                                        if s.edit(|m| {
                                            ayatsuri_core::edit::rotate_rotation_at(m, dfm, k, deg)
                                        }) {
                                            log::debug!(
                                                "rotation {dfm} turned {deg:.2} deg in keyform {k}"
                                            );
                                        }
                                    }
                                    None => log::warn!(
                                        "the parameters are between keys: move them onto a key to turn this rotation deformer"
                                    ),
                                }
                            } else if !d.turning && !d.keep && (d.dx != 0.0 || d.dy != 0.0) {
                                log::warn!(
                                    "the parameters are between keys: move them onto a key to move this rotation deformer"
                                );
                            } else if !d.turning && (d.wx != 0.0 || d.wy != 0.0) {
                                // the centre is the pivot: it moves, the mesh stays
                                match pivot_move(&s.puppet, d.deformer, d.wx, d.wy) {
                                    Some((deltas, child)) => {
                                        let dfm = d.deformer;
                                        if s.edit(|m| {
                                            ayatsuri_core::edit::move_rotation_pivot(
                                                m, dfm, &deltas, child,
                                            )
                                        }) {
                                            log::debug!(
                                                "rotation {dfm} pivot moved ({:.3}, {:.3})",
                                                d.wx,
                                                d.wy
                                            );
                                        }
                                    }
                                    None => log::warn!(
                                        "the parameters are between keys: move them onto a key to move this pivot"
                                    ),
                                }
                            }
                            // Ctrl: the weighted art stays where it was, in
                            // the same undo step as the move
                            if let Some(before) = keep_from {
                                let values: Vec<f32> = (0..s.puppet.model().parameters.len())
                                    .map(|i| s.puppet.value(i))
                                    .collect();
                                if s.edit(|m| {
                                    ayatsuri_core::bone_edit::keep_bound(&before, m, &values, di)
                                }) {
                                    s.join_last_edit();
                                    log::debug!("deformer {di} moved alone: its meshes rebound");
                                }
                            }
                        }
                        if near_origin || near_tip || near_ring || self.rot_drag.is_some() {
                            on_handle = true;
                        }
                        if near_origin || near_tip {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        } else if near_ring {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                        }
                    }

                    let stroke = Stroke::new(1.4, self.disp.rotation_color);
                    let scaling = self.rot_drag.as_ref().filter(|d| d.scaling && d.deformer == di);
                    let ring = ROT_RING * scaling.map_or(1.0, |d| d.factor);
                    if near_ring || scaling.is_some() {
                        vp.circle_stroke(o, ring, Stroke::new(2.2, theme::pal().accent));
                    } else {
                        vp.circle_stroke(o, ring, stroke);
                    }
                    vp.line_segment([o, tip], stroke);
                    let turning = self.rot_drag.as_ref().is_some_and(|d| d.turning);
                    if near_tip || turning {
                        vp.circle(tip, 4.5, theme::pal().accent, stroke);
                    } else {
                        vp.circle_filled(tip, 3.0, self.disp.rotation_color);
                    }
                    if near_origin
                        || self.rot_drag.as_ref().is_some_and(|d| !d.turning && !d.scaling)
                    {
                        vp.circle(o, 4.5, theme::pal().accent, stroke);
                    } else {
                        vp.circle_filled(o, 2.5, self.disp.rotation_color);
                    }
                }
            }
            _ => {}
        }

        // a group preview whose box is gone (selection changed) puts back
        if !group_live && self.live_group.restore(&mut s.puppet) {
            s.dirty = true;
        }
        self.pts.hot = warp_hot;
        self.pts.on_handle = on_handle;
    }

    /// The Deform Brush: push, expand or (on a warp) smooth the points
    /// under the brush.
    fn deform_brush_tool(&mut self, ui: &mut Ui, cx: &Scene) {
        use crate::brush::{self, DeformKind};
        let Scene { view, c, scale, mirror_x, mirror_tol, space, resp, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        // Mirror Edit: a second brush across the axis moves the mirrored way
        let mirror = |q: Pos2| mirror_x.map(|ax| pos2(2.0 * ax - q.x, q.y));
        let Some(s) = &mut self.session else {
            return;
        };
        if self.tool == Tool::DeformBrush && !space && self.mesh_edit.is_none() {
            let kind = self.dbrush_kind;
            let set = self.dbrush_sets.of(kind);
            let sizing = size_brush(ui, resp, &mut set.size, 4.0);
            let turning = turn_brush(ui, resp, &mut set.angle, Some(&mut set.hardness));
            let sizing = sizing || turning;
            let set = *set;
            // a pen's pressure sizes and weights the stroke as set
            let (pen_size, pen_strength) = self.pen.brush(&self.prefs);
            let r = set.size.clamp(4.0, 400.0) * pen_size;
            let (ptr, any_down, primary, shift, dt) = ui.ctx().input(|i| {
                (
                    i.pointer.latest_pos(),
                    i.pointer.any_down(),
                    i.pointer.primary_down(),
                    i.modifiers.shift,
                    i.stable_dt.clamp(0.0, 0.1),
                )
            });
            let k_unit = 1.0 / (scale * c.pixels_per_unit);
            let targets: Vec<LiveTarget> = match self.selected {
                Some(Sel::Deformer(d)) if s.puppet.warp_grid(d).is_some() => {
                    vec![LiveTarget::Warp(d)]
                }
                // shaping evens out a warp's grid and has nothing to do on a mesh
                _ if kind == DeformKind::Shape => Vec::new(),
                _ => {
                    let mut v = self.multi_sel.clone();
                    if let Some(Sel::Mesh(m)) = self.selected
                        && !v.contains(&m)
                    {
                        v.push(m);
                    }
                    v.into_iter()
                        .filter(|m| !self.mesh_locked.contains(m))
                        .map(LiveTarget::Mesh)
                        .collect()
                }
            };
            let off_key: Vec<LiveTarget> = {
                let values: Vec<f32> =
                    (0..s.puppet.model().parameters.len()).map(|i| s.puppet.value(i)).collect();
                targets
                    .iter()
                    .copied()
                    .filter(|t| {
                        let target = match t {
                            LiveTarget::Mesh(m) => ayatsuri_core::edit::Target::ArtMesh(*m),
                            LiveTarget::Warp(d) => ayatsuri_core::edit::Target::Deformer(*d),
                        };
                        ayatsuri_core::keyform::keyform_at(s.puppet.model(), target, &values)
                            .is_none()
                    })
                    .collect()
            };
            if !off_key.is_empty() {
                let mut snap = false;
                egui::Area::new(egui::Id::new("dbrush-off-key"))
                    .fixed_pos(view.center_top() + vec2(-170.0, 22.0))
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(crate::i18n::tr(
                                    "The parameters are between keys: edits land on a key",
                                ));
                                snap = ui.button(crate::i18n::tr("Snap to nearest keys")).clicked();
                            });
                        });
                    });
                if snap {
                    for t in &off_key {
                        let model = s.puppet.model();
                        let binding = match t {
                            LiveTarget::Mesh(m) => {
                                model.art_meshes.get(*m).map(|a| a.binding.clone())
                            }
                            LiveTarget::Warp(d) => {
                                model.deformers.get(*d).map(|x| x.binding.clone())
                            }
                        };
                        for axis in binding.map(|b| b.axes).unwrap_or_default() {
                            let p = axis.parameter as usize;
                            let v = s.puppet.value(p);
                            if let Some(k) = axis
                                .keys
                                .iter()
                                .copied()
                                .min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()))
                            {
                                s.puppet.set_value(p, k);
                            }
                        }
                    }
                    s.dirty = true;
                    log::info!("parameters snapped to the nearest keys");
                }
            }
            // pushing follows the drag; expanding and shaping work while
            // the button is held, so they start on the press
            let press = match kind {
                DeformKind::Push => resp.drag_started(),
                _ => self.dbrush.is_none() && primary && resp.is_pointer_button_down_on(),
            };
            if press
                && !sizing
                && let Some(p) = ptr
            {
                if targets.is_empty() {
                    if kind == DeformKind::Shape {
                        log::info!("Warp shaping brush: select a warp deformer first");
                    } else {
                        log::info!("Deform Brush: select meshes or a warp deformer first");
                    }
                }
                let mut parts = Vec::new();
                let mut between = 0usize;
                for t in targets {
                    let screen: Vec<Pos2> = match t {
                        LiveTarget::Mesh(m) => s
                            .puppet
                            .mesh_geometry(m)
                            .map(|g| {
                                g.positions
                                    .as_chunks::<2>()
                                    .0
                                    .iter()
                                    .map(|q| to_screen(q[0], q[1]))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        LiveTarget::Warp(d) => s
                            .puppet
                            .warp_grid(d)
                            .map(|(g, _, _)| {
                                g.as_chunks::<2>().0.iter().map(|q| to_screen(q[0], q[1])).collect()
                            })
                            .unwrap_or_default(),
                    };
                    let key = match t {
                        LiveTarget::Mesh(m) => (1, m),
                        LiveTarget::Warp(d) => (2, d),
                    };
                    let mask = self.brush_w.get(&key).filter(|w| w.len() == screen.len()).cloned();
                    match LiveDrag::start(&mut s.puppet, t) {
                        Some(live) => {
                            let n = screen.len();
                            parts.push((live, screen, vec![Vec2::ZERO; n], mask));
                        }
                        None => between += 1,
                    }
                }
                if between > 0 {
                    log::warn!(
                        "Deform Brush: {between} object(s) sit between keys; put the parameters on a key to brush them"
                    );
                }
                self.dbrush = Some(DeformStroke { parts, last: p, lock: None, kind });
            }
            if !sizing
                && primary
                && let (Some(st), Some(p)) = (&mut self.dbrush, ptr)
                && st.kind != DeformKind::Push
            {
                st.last = p;
                // held still, the brush keeps working: time, not travel,
                // sets how far the points go
                ui.ctx().request_repaint();
                let (hard, strength) = (set.hardness, set.strength * pen_strength);
                for (live, start, shifts, mask) in &mut st.parts {
                    let cur: Vec<Pos2> =
                        start.iter().zip(shifts.iter()).map(|(a, d)| *a + *d).collect();
                    let goal = match (st.kind, live.target) {
                        (DeformKind::Shape, LiveTarget::Warp(d)) => {
                            let Some((_, rows, cols)) = s.puppet.warp_grid(d) else { continue };
                            brush::relax_targets(&cur, rows as usize, cols as usize)
                        }
                        (DeformKind::Shape, LiveTarget::Mesh(_)) => continue,
                        _ => Vec::new(),
                    };
                    for (j, sh) in shifts.iter_mut().enumerate() {
                        let Some(&q) = cur.get(j) else { continue };
                        let sel = mask.as_ref().map_or(1.0, |m| m.get(j).copied().unwrap_or(0.0));
                        let t = brush::reach(q - p, r, set.shape, set.angle);
                        let w = brush::falloff(t, hard) * strength * sel;
                        // each point follows the nearer of the brush and its mirror
                        let (w, at) = match mirror(p) {
                            Some(pm) => {
                                let tm = brush::reach(q - pm, r, set.shape, -set.angle);
                                let wm = brush::falloff(tm, hard) * strength * sel;
                                if wm > w { (wm, pm) } else { (w, p) }
                            }
                            None => (w, p),
                        };
                        if w <= 0.0 {
                            continue;
                        }
                        match goal.get(j) {
                            Some(g) => *sh += (*g - q) * (w * brush::RELAX_RATE * dt).min(1.0),
                            None => {
                                *sh += brush::expand_step(
                                    q,
                                    at,
                                    w,
                                    brush::EXPAND_RATE * r * dt,
                                    shift,
                                );
                            }
                        }
                    }
                    let moved: Vec<(usize, Vec2)> = shifts
                        .iter()
                        .copied()
                        .enumerate()
                        .filter(|(_, d)| d.length_sq() > 0.0)
                        .collect();
                    live.show(&mut s.puppet, &moved, k_unit);
                }
                s.dirty = true;
            }
            if !sizing
                && resp.dragged()
                && let (Some(st), Some(mut p)) = (&mut self.dbrush, ptr)
                && st.kind == DeformKind::Push
            {
                // Shift holds the stroke to X or Y, whichever it moves along
                // first, from where Shift went down
                if ui.input(|i| i.modifiers.shift) {
                    let (anchor, axis) = st.lock.get_or_insert((st.last, None));
                    let d = p - *anchor;
                    if axis.is_none() && d.length() > 4.0 {
                        *axis = Some(d.x.abs() >= d.y.abs());
                    }
                    match *axis {
                        Some(true) => p.y = anchor.y,
                        Some(false) => p.x = anchor.x,
                        None => p = st.last,
                    }
                } else {
                    st.lock = None;
                }
                let delta = p - st.last;
                let from = st.last;
                st.last = p;
                if delta.length_sq() > 0.0 {
                    let (hard, strength) = (set.hardness, set.strength * pen_strength);
                    for (live, start, shifts, mask) in &mut st.parts {
                        for (j, sh) in shifts.iter_mut().enumerate() {
                            let Some(&p0) = start.get(j) else { continue };
                            let sel =
                                mask.as_ref().map_or(1.0, |m| m.get(j).copied().unwrap_or(0.0));
                            let t = brush::reach(p0 + *sh - from, r, set.shape, set.angle);
                            let w = brush::falloff(t, hard) * strength * sel;
                            // the mirror brush pushes the mirrored way; each
                            // point follows the nearer of the two
                            let wm = mirror(from).map_or(0.0, |fm| {
                                let tm = brush::reach(p0 + *sh - fm, r, set.shape, -set.angle);
                                brush::falloff(tm, hard) * strength * sel
                            });
                            if wm > w {
                                *sh += vec2(-delta.x, delta.y) * wm;
                            } else if w > 0.0 {
                                *sh += delta * w;
                            }
                        }
                        let moved: Vec<(usize, Vec2)> = shifts
                            .iter()
                            .copied()
                            .enumerate()
                            .filter(|(_, d)| d.length_sq() > 0.0)
                            .collect();
                        live.show(&mut s.puppet, &moved, k_unit);
                    }
                    s.dirty = true;
                }
            }
            if (resp.drag_stopped() || !any_down)
                && let Some(st) = self.dbrush.take()
            {
                for (live, _, _, _) in &st.parts {
                    live.restore(&mut s.puppet);
                }
                // Mirror Edit across objects: a brushed object on one side
                // moves its twin on the other (unless the twin was brushed too)
                let k_unit_twin = 1.0 / (scale * c.pixels_per_unit);
                let twins: Vec<mirror_twin::Twin> = match mirror_x {
                    Some(axis) => {
                        let brushed: Vec<ayatsuri_core::edit::Target> =
                            st.parts.iter().map(|(live, ..)| twin_target(live.target)).collect();
                        let v = mirror_twin::View {
                            axis,
                            tol: mirror_tol,
                            k_unit: k_unit_twin,
                            to_screen,
                        };
                        st.parts
                            .iter()
                            .filter_map(|(live, _, shifts, _)| {
                                let moved: Vec<(usize, Vec2)> = shifts
                                    .iter()
                                    .copied()
                                    .enumerate()
                                    .filter(|(_, d)| d.length_sq() > 1e-6)
                                    .collect();
                                mirror_twin::twin_moves(s, twin_target(live.target), &moved, &v)
                            })
                            .filter(|t| !brushed.contains(&t.target()))
                            .collect()
                    }
                    None => Vec::new(),
                };
                let plan: BrushPlan = st
                    .parts
                    .iter()
                    .map(|(live, _, shifts, _)| {
                        let moves: Vec<(usize, f32, f32)> = shifts
                            .iter()
                            .enumerate()
                            .filter(|(_, d)| d.length_sq() > 1e-6)
                            .map(|(i, d)| {
                                let px = live.local.get(i * 2).copied().unwrap_or(0.0);
                                let py = live.local.get(i * 2 + 1).copied().unwrap_or(0.0);
                                let (dx, dy) = parent_delta(
                                    &s.puppet,
                                    live.parent,
                                    px,
                                    py,
                                    d.x * k_unit,
                                    d.y * k_unit,
                                );
                                (i, dx, dy)
                            })
                            .collect();
                        (live.target, live.keyform, moves)
                    })
                    .filter(|(_, _, moves)| !moves.is_empty())
                    .collect();
                let points: usize = plan.iter().map(|(_, _, m)| m.len()).sum();
                if !plan.is_empty()
                    && s.edit(|m| {
                        let mut any = false;
                        for (target, k, moves) in &plan {
                            any |= match target {
                                LiveTarget::Mesh(mi) => {
                                    ayatsuri_core::edit::move_vertices_in(m, *mi, Some(*k), moves)
                                }
                                LiveTarget::Warp(d) => {
                                    ayatsuri_core::edit::move_warp_points(m, *d, Some(*k), moves)
                                }
                            };
                        }
                        any
                    })
                {
                    log::debug!("Deform Brush moved {points} point(s)");
                    for t in twins {
                        mirror_twin::apply(s, t);
                    }
                }
                s.dirty = true;
            }
            if let Some(p) = ptr
                && view.contains(p)
            {
                // a contracting brush shows dimmer than a growing one
                let col = if kind == DeformKind::Expand && shift {
                    theme::pal().accent.gamma_multiply(0.6)
                } else {
                    theme::pal().accent
                };
                brush_outline(ui.ctx(), view, p, r, set.shape, set.angle, col);
                if set.hardness > 0.02 {
                    brush_outline(
                        ui.ctx(),
                        view,
                        p,
                        r * set.hardness,
                        set.shape,
                        set.angle,
                        col.gamma_multiply(0.5),
                    );
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
    }

    /// Brush Selection: paint a soft selection onto the selected meshes' or warp's points.
    fn brush_select_tool(&mut self, ui: &mut Ui, cx: &Scene) {
        let Scene { view, c, origin, scale, space, resp, vp, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let Some(s) = &mut self.session else {
            return;
        };
        // Brush Selection: paint a soft selection onto the selected meshes' or
        // warp's points. A click picks the object under the pointer, as the
        // arrow tool does (Shift adds to the pick); dragging paints weight
        // onto the pick's points and recruits nothing else, as in Cubism.
        // Alt takes weight away, dabs are spaced by distance so the speed of
        // the stroke doesn't matter; B + drag sizes the brush; Esc clears.
        // The arrow tool then moves every painted point by its weight.
        if self.tool == Tool::BrushSelect && !space && self.mesh_edit.is_none() {
            let b_down = size_brush(ui, resp, &mut self.tool_opts.brush_size, 2.0)
                | turn_brush(ui, resp, &mut self.bsel_angle, None);
            let (ptr, alt, esc) = ui.ctx().input(|i| {
                (i.pointer.latest_pos(), i.modifiers.alt, i.key_pressed(egui::Key::Escape))
            });
            if resp.clicked()
                && !b_down
                && !alt
                && let Some(at) = resp.interact_pointer_pos()
            {
                let ux = ((at.x - origin.x) / scale - c.origin_x) / c.pixels_per_unit;
                let uy = ((at.y - origin.y) / scale - c.origin_y) / c.pixels_per_unit;
                let add = ui.ctx().input(|i| i.modifiers.shift || i.modifiers.command);
                let hits = hits_visible(s, &mut self.pick_alpha, ux, uy, &|m| {
                    self.mesh_locked.contains(&m)
                });
                let cur = match self.selected {
                    Some(Sel::Mesh(m)) => Some(m),
                    _ => None,
                };
                let hit = if add {
                    hits.first().copied()
                } else {
                    cycle_pick(&hits, cur, at, self.last_pick)
                };
                self.last_pick = (!add).then_some(at);
                match (add, hit) {
                    (true, Some(mi)) => {
                        if self.multi_sel.is_empty()
                            && let Some(cur) = cur
                        {
                            self.multi_sel.push(cur);
                        }
                        if let Some(i) = self.multi_sel.iter().position(|&m| m == mi) {
                            self.multi_sel.remove(i);
                        } else {
                            self.multi_sel.push(mi);
                        }
                        self.selected = self.multi_sel.last().copied().map(Sel::Mesh);
                    }
                    (true, None) => {}
                    // clicking empty canvas deselects, as with the arrow
                    (false, hit) => {
                        self.selected = hit.map(Sel::Mesh);
                        self.multi_sel.clear();
                        self.multi_sel.extend(hit);
                    }
                }
            }
            let mut targets: Vec<((u8, usize), Vec<Pos2>)> = Vec::new();
            for key in brush_targets(s, self.selected, &self.multi_sel, &self.mesh_locked) {
                let pts: Option<Vec<Pos2>> = match key {
                    (2, di) => s.puppet.warp_grid(di).map(|(grid, _, _)| {
                        grid.as_chunks::<2>().0.iter().map(|p| to_screen(p[0], p[1])).collect()
                    }),
                    (_, mi) => s.puppet.mesh_geometry(mi).map(|g| {
                        g.positions
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|p| to_screen(p[0], p[1]))
                            .collect()
                    }),
                };
                if let Some(pts) = pts {
                    targets.push((key, pts));
                }
            }
            let (pen_size, pen_strength) = self.pen.brush(&self.prefs);
            let r = self.tool_opts.brush_size.clamp(2.0, 400.0) * pen_size;
            if esc {
                self.brush_w.clear();
                log::debug!("brush selection cleared");
            }
            if b_down {
            } else if let Some(p) = ptr
                && (resp.drag_started() || resp.dragged())
            {
                let dab = resp.drag_started()
                    || self.brush_last.is_none_or(|l| l.distance(p) >= r * 0.15);
                if dab {
                    self.brush_last = Some(p);
                    let sign = if alt { -1.0 } else { 1.0 };
                    for (key, pts) in &targets {
                        let w = self.brush_w.entry(*key).or_default();
                        if w.len() != pts.len() {
                            w.resize(pts.len(), 0.0);
                        }
                        for (q, wt) in pts.iter().zip(w.iter_mut()) {
                            let d =
                                crate::brush::reach(*q - p, r, self.bsel_shape, self.bsel_angle);
                            if d < 1.0 {
                                let t = 1.0 - d;
                                let f = t * t * (3.0 - 2.0 * t);
                                *wt = (*wt + sign * self.brush_weight * pen_strength * f)
                                    .clamp(0.0, 1.0);
                            }
                        }
                    }
                }
            }
            if resp.drag_stopped() {
                self.brush_last = None;
                // an object painted back to nothing has no selection
                self.brush_w.retain(|_, w| w.iter().any(|x| *x > 1e-3));
            }
            for (key, pts) in &targets {
                draw_weights(vp, pts, self.brush_w.get(key), self.disp.weight_color);
            }
            if let Some(p) = ptr
                && resp.hovered()
            {
                let col = if alt { theme::pal().text_faint } else { self.disp.weight_color };
                brush_outline(
                    ui.ctx(),
                    view,
                    p,
                    r,
                    self.bsel_shape,
                    self.bsel_angle,
                    col.gamma_multiply(2.0),
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
    }

    /// The Deform Path tool: lay and edit a path on the selected mesh.
    fn deform_path_tool(&mut self, ui: &mut Ui, cx: &Scene) {
        let Scene { c, origin, scale, space, resp, vp, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let Some(s) = &mut self.session else {
            return;
        };
        // the Deform Path tool lays a path on the selected mesh: click adds a
        // control point, dragging one moves it, Alt+click deletes it,
        // Backspace removes the last. Placing deforms nothing; the arrow tool
        // drags the points to bend the mesh. Levels 2 and 3 each keep their
        // own path, level 1 hides them, as in Cubism.
        if self.tool == Tool::DeformPath && !space && self.mesh_edit.is_none() {
            let level = self.edit_level;
            let inp = point_edit::PtInput::read(ui, resp);
            let target = match self.selected {
                Some(Sel::Mesh(mi)) => Some(mi),
                _ => None,
            };
            let geo = target.and_then(|mi| {
                s.puppet.mesh_geometry(mi).map(|g| {
                    let (gp, _) = g.positions.as_chunks::<2>();
                    let pts: Vec<Pos2> = gp.iter().map(|p| to_screen(p[0], p[1])).collect();
                    (pts, g.indices.to_vec())
                })
            });
            match (target, geo) {
                (Some(mi), Some((pts, idx))) if level >= 2 => {
                    let key = (mi, level);
                    let pins = self.deform_paths.get(&key).cloned().unwrap_or_default();
                    let mut path_s: Vec<Pos2> =
                        pins.iter().filter_map(|p| pin_pos(*p, &pts, &idx)).collect();
                    let probe = if inp.drag_started { inp.origin.or(inp.ptr) } else { inp.ptr };
                    let near = probe.and_then(|p| nearest_within(&path_s, p, 8.0));
                    if inp.drag_started {
                        self.path_press = if near.is_none() { probe } else { None };
                    }
                    let tap = if inp.clicked {
                        inp.press.or(inp.ptr)
                    } else if inp.drag_stopped
                        && let Some(at) = self.path_press.take()
                    {
                        inp.ptr.filter(|p| p.distance(at) <= 10.0).map(|_| at)
                    } else {
                        None
                    };
                    if let Some(at) = tap {
                        match near {
                            Some(i) if inp.alt => {
                                if let Some(list) = self.deform_paths.get_mut(&key)
                                    && i < list.len()
                                {
                                    list.remove(i);
                                }
                            }
                            None => match pin_at(&pts, &idx, at) {
                                Some(pin) => self.deform_paths.entry(key).or_default().push(pin),
                                None => {
                                    log::warn!("deform path: the mesh needs faces to hold a path")
                                }
                            },
                            _ => {}
                        }
                    }
                    if ui.ctx().input(|i| i.key_pressed(egui::Key::Backspace))
                        && !ui.ctx().egui_wants_keyboard_input()
                        && let Some(list) = self.deform_paths.get_mut(&key)
                    {
                        list.pop();
                    }
                    if inp.drag_started
                        && let (Some(i), Some(start)) = (near, probe)
                    {
                        self.path_grab = Some(PathGrab {
                            mesh: mi,
                            point: i,
                            start,
                            ptr: start,
                            bind: None,
                            control: false,
                            verts: Vec::new(),
                            local: Vec::new(),
                        });
                    }
                    if let Some(gp) = &mut self.path_grab
                        && gp.mesh == mi
                        && gp.bind.is_none()
                    {
                        if let Some(p) = inp.ptr {
                            gp.ptr = p;
                        }
                        let moved_to = path_s.get(gp.point).map(|p| *p + (gp.ptr - gp.start));
                        if let (Some(dst), Some(to)) = (path_s.get_mut(gp.point), moved_to) {
                            *dst = to;
                        }
                        if inp.drag_stopped || !inp.any_down {
                            if let Some(to) = moved_to
                                && let Some(pin) = pin_at(&pts, &idx, to)
                                && let Some(slot) = self
                                    .deform_paths
                                    .get_mut(&key)
                                    .and_then(|l| l.get_mut(gp.point))
                            {
                                *slot = pin;
                            }
                            self.path_grab = None;
                        }
                    }
                    let stroke = Stroke::new(1.0, self.disp.mesh_color.gamma_multiply(0.6));
                    for t in idx.as_chunks::<3>().0 {
                        let (Some(&a), Some(&b), Some(&c2)) = (
                            pts.get(t[0] as usize),
                            pts.get(t[1] as usize),
                            pts.get(t[2] as usize),
                        ) else {
                            continue;
                        };
                        vp.line_segment([a, b], stroke);
                        vp.line_segment([b, c2], stroke);
                        vp.line_segment([c2, a], stroke);
                    }
                    draw_path(vp, &path_s, self.path_width * scale, self.path_hardness, near);
                    if near.is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    } else {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    path_s.clear();
                }
                (Some(_), _) => {
                    // level 1 shows no paths, as in Cubism, so say so rather
                    // than ignore the clicks
                    if resp.hovered()
                        && let Some(p) = inp.ptr
                    {
                        vp.text(
                            p + vec2(14.0, 14.0),
                            Align2::LEFT_TOP,
                            crate::i18n::tr("Deform Path works at edit level 2 or 3"),
                            FontId::proportional(12.0),
                            theme::pal().text,
                        );
                    }
                }
                (None, _) => {
                    // no mesh yet: a click picks one
                    if inp.clicked
                        && let Some(ptr) = inp.press.or(inp.ptr)
                    {
                        let ux = ((ptr.x - origin.x) / scale - c.origin_x) / c.pixels_per_unit;
                        let uy = ((ptr.y - origin.y) / scale - c.origin_y) / c.pixels_per_unit;
                        if let Some(mi) = hit_visible(s, &mut self.pick_alpha, ux, uy, &|m| {
                            self.mesh_locked.contains(&m)
                        }) {
                            self.selected = Some(Sel::Mesh(mi));
                        }
                    }
                }
            }
        }
    }

    /// The Art Path tool: stroke a path that becomes a mesh.
    fn art_path_tool(&mut self, ui: &mut Ui, cx: &Scene) {
        let Scene { c, origin, scale, space, resp, vp, .. } = *cx;
        let Some(s) = &mut self.session else {
            return;
        };
        if self.tool == Tool::ArtPath && !space && self.mesh_edit.is_none() {
            use ayatsuri_format::model::ArtPath;
            let guides = if self.show_guides { s.guides.clone() } else { Vec::new() };
            let snap = |q: [f32; 2]| snap_to_guides(&guides, q, 6.0 / scale);
            let inp = point_edit::PtInput::read(ui, resp);
            let to_px = |p: Pos2| [(p.x - origin.x) / scale, (p.y - origin.y) / scale];
            let on_screen = |q: [f32; 2]| pos2(origin.x + q[0] * scale, origin.y + q[1] * scale);
            let editing = match self.selected {
                Some(Sel::Mesh(mi))
                    if self.art_draft.is_none()
                        && ayatsuri_core::edit::art_path_of(s.puppet.model(), mi).is_some() =>
                {
                    Some(mi)
                }
                _ => None,
            };
            let mut path: ArtPath = match editing {
                Some(mi) => match &self.art_edit {
                    Some((m, p)) if *m == mi => p.clone(),
                    _ => ayatsuri_core::edit::art_path_of(s.puppet.model(), mi)
                        .cloned()
                        .unwrap_or_default(),
                },
                None => self.art_draft.clone().unwrap_or_else(|| ArtPath {
                    anchors: Vec::new(),
                    mesh: String::new(),
                    ..self.art_style.clone()
                }),
            };
            let probe = if inp.drag_started { inp.origin.or(inp.ptr) } else { inp.ptr };
            let hit = probe.and_then(|p| {
                let mut best: Option<((usize, u8), f32)> = None;
                for (i, a) in path.anchors.iter().enumerate() {
                    let [x, y, ix, iy, ox, oy] = *a;
                    for (k, hx, hy) in [(0u8, 0.0, 0.0), (1, ix, iy), (2, ox, oy)] {
                        if k > 0 && hx == 0.0 && hy == 0.0 {
                            continue;
                        }
                        let d = on_screen([x + hx, y + hy]).distance(p);
                        if d <= 8.0 && best.is_none_or(|(_, bd)| d < bd) {
                            best = Some(((i, k), d));
                        }
                    }
                }
                best.map(|(h, _)| h)
            });
            let mut picking = self.art_pick;
            let mut pick_commit = false;
            if let Some(slot) = picking {
                let sample = inp.ptr.and_then(|p| {
                    let [px, py] = to_px(p);
                    let ux = (px - c.origin_x) / c.pixels_per_unit;
                    let uy = (py - c.origin_y) / c.pixels_per_unit;
                    color_at(&s.puppet, &s.texture_pngs, &mut self.pick_pages, ux, uy)
                });
                if let (Some(p), Some(col)) = (inp.ptr, sample) {
                    let [r, g, b, _] = col;
                    vp.circle(
                        p + vec2(18.0, -18.0),
                        9.0,
                        Color32::from_rgb(r, g, b),
                        Stroke::new(1.5, Color32::WHITE),
                    );
                }
                let cancel = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
                if inp.clicked || cancel {
                    if let (false, Some(col)) = (cancel, sample) {
                        match slot {
                            0 => path.stroke_color = col,
                            _ => path.fill_color = col,
                        }
                        self.art_style.stroke_color = path.stroke_color;
                        self.art_style.fill_color = path.fill_color;
                        pick_commit = editing.is_some();
                    }
                    self.art_pick = None;
                    self.pick_pages.clear();
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            let typing = ui.ctx().egui_wants_keyboard_input() || picking.is_some();
            let (enter, esc, back) = ui.ctx().input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::Backspace),
                )
            });
            let mut finish = std::mem::take(&mut self.art_finish) && path.anchors.len() >= 2;
            let mut commit = pick_commit;
            if inp.drag_started
                && picking.is_none()
                && let Some(at) = probe
            {
                match hit {
                    Some((i, k)) => {
                        self.art_grab = path.anchors.get(i).map(|a| ArtGrab {
                            anchor: i,
                            part: k,
                            start: to_px(at),
                            orig: *a,
                        });
                    }
                    None if editing.is_none() => {
                        let q = snap(to_px(at));
                        let a = [q[0], q[1], 0.0, 0.0, 0.0, 0.0];
                        path.anchors.push(a);
                        self.art_grab = Some(ArtGrab {
                            anchor: path.anchors.len() - 1,
                            part: 2,
                            start: q,
                            orig: a,
                        });
                    }
                    None => {}
                }
            }
            if let Some(g) = self.art_grab
                && let Some(p) = inp.ptr
            {
                let now = to_px(p);
                let (dx, dy) = (now[0] - g.start[0], now[1] - g.start[1]);
                let (dx, dy) = if inp.shift {
                    let d = crate::point_edit::axis_locked(vec2(dx, dy));
                    (d.x, d.y)
                } else {
                    (dx, dy)
                };
                let [x, y, ix, iy, ox, oy] = g.orig;
                let moved = match g.part {
                    0 => {
                        let q = snap([x + dx, y + dy]);
                        [q[0], q[1], ix, iy, ox, oy]
                    }
                    1 if inp.alt => [x, y, ix + dx, iy + dy, ox, oy],
                    1 => [x, y, ix + dx, iy + dy, -(ix + dx), -(iy + dy)],
                    _ if inp.alt => [x, y, ix, iy, ox + dx, oy + dy],
                    _ => [x, y, -(ox + dx), -(oy + dy), ox + dx, oy + dy],
                };
                if let Some(slot) = path.anchors.get_mut(g.anchor) {
                    *slot = moved;
                }
            }
            if self.art_grab.is_some() && (inp.drag_stopped || !inp.any_down) {
                self.art_grab = None;
                commit = editing.is_some();
            }
            if inp.clicked
                && picking.is_none()
                && let Some(at) = inp.press.or(inp.ptr)
            {
                match hit {
                    Some((i, 0)) if inp.alt => {
                        if i < path.anchors.len() && (editing.is_none() || path.anchors.len() > 2) {
                            path.anchors.remove(i);
                            commit = editing.is_some();
                        }
                    }
                    Some((0, 0)) if editing.is_none() && path.anchors.len() >= 3 => {
                        path.closed = true;
                        finish = true;
                    }
                    Some(_) => {}
                    None if editing.is_none() => {
                        let q = snap(to_px(at));
                        path.anchors.push([q[0], q[1], 0.0, 0.0, 0.0, 0.0]);
                    }
                    None => {}
                }
            }
            if !typing {
                match editing {
                    None => {
                        if enter && path.anchors.len() >= 2 {
                            finish = true;
                        }
                        if esc {
                            path.anchors.clear();
                        }
                        if back {
                            path.anchors.pop();
                        }
                    }
                    Some(_) if esc => self.selected = None,
                    Some(_) => {}
                }
            }
            if finish {
                let part = match self.selected {
                    Some(Sel::Part(p)) => Some(p as u32),
                    Some(Sel::Mesh(mi)) => {
                        s.puppet.model().art_meshes.get(mi).and_then(|m| m.parent_part)
                    }
                    _ => None,
                };
                let draft = path.clone();
                let mut made = None;
                if s.art_path_edit(ui.ctx(), |m, page| {
                    made = ayatsuri_core::edit::create_art_path(m, draft, part, page);
                    made.is_some()
                }) {
                    if let Some(mi) = made {
                        log::info!("ArtPath drawn as mesh {mi}");
                        self.selected = Some(Sel::Mesh(mi));
                    }
                } else {
                    log::warn!(
                        "ArtPath: nothing to draw (it needs a stroke, or fill on a closed path)"
                    );
                }
                path.anchors.clear();
                path.closed = false;
            }
            if commit && let Some(mi) = editing {
                let next = path.clone();
                if s.art_path_edit(ui.ctx(), |m, _| {
                    ayatsuri_core::edit::update_art_path(m, mi, next)
                }) {
                    log::info!("ArtPath {mi} redrawn");
                }
            }
            match editing {
                Some(mi) if self.art_grab.is_some() => self.art_edit = Some((mi, path.clone())),
                Some(_) => self.art_edit = None,
                None if path.anchors.is_empty() => self.art_draft = None,
                None => self.art_draft = Some(path.clone()),
            }

            let samples = ayatsuri_core::artpath::sample(&path.anchors, path.closed, path.step);
            let scr: Vec<Pos2> = samples.iter().map(|q| on_screen(*q)).collect();
            let rgba = |c: [u8; 4]| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
            let live = editing.is_none() || self.art_grab.is_some();
            if live && path.fill && path.closed && scr.len() >= 3 {
                let mut mesh = egui::Mesh::default();
                for p in &scr {
                    mesh.colored_vertex(*p, rgba(path.fill_color));
                }
                for [a, b, c2] in ayatsuri_core::artpath::triangulate(&samples) {
                    mesh.add_triangle(a as u32, b as u32, c2 as u32);
                }
                vp.add(egui::Shape::mesh(mesh));
            }
            let mut outline = scr.clone();
            if path.closed
                && let Some(first) = scr.first()
            {
                outline.push(*first);
            }
            if live && path.stroke && outline.len() >= 2 {
                vp.add(egui::Shape::line(
                    outline.clone(),
                    Stroke::new((path.width * scale).max(1.0), rgba(path.stroke_color)),
                ));
            }
            let green = theme::pal().warp_green;
            if outline.len() >= 2 {
                vp.add(egui::Shape::line(outline, Stroke::new(1.0, green)));
            }
            if editing.is_none()
                && self.art_grab.is_none()
                && let (Some(last), Some(p)) = (scr.last(), inp.ptr)
            {
                vp.line_segment([*last, p], Stroke::new(1.0, green.gamma_multiply(0.5)));
            }
            for (i, a) in path.anchors.iter().enumerate() {
                let [x, y, ix, iy, ox, oy] = *a;
                let at = on_screen([x, y]);
                for (hx, hy) in [(ix, iy), (ox, oy)] {
                    if hx != 0.0 || hy != 0.0 {
                        let h = on_screen([x + hx, y + hy]);
                        vp.line_segment([at, h], Stroke::new(1.0, Color32::from_gray(190)));
                        vp.circle(h, 3.5, Color32::WHITE, Stroke::new(1.0, green));
                    }
                }
                let hot = hit.map(|(j, _)| j) == Some(i);
                let r = if hot { 5.5 } else { 4.0 };
                let fill = if i == 0 && editing.is_none() { theme::pal().accent } else { green };
                let sq = Rect::from_center_size(at, vec2(r * 2.0, r * 2.0));
                vp.rect_filled(sq, 1.0, fill);
                vp.rect_stroke(sq, 1.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Middle);
            }
            if picking.take().is_none() {
                ui.ctx().set_cursor_icon(if hit.is_some() {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::Crosshair
                });
            }
        }
    }

    /// Mesh Edit mode: dim everything, redraw the target mesh with a strong wireframe and draggable vertex handles. Returns the op this frame asks for, and whether a click moved the editing to another mesh.
    fn mesh_edit_layer(&mut self, ui: &mut Ui, cx: &Scene) -> (Option<MeshOp>, bool) {
        let Scene { view, c, origin, scale, mirror_x, mirror_tol, space, resp, vp, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let Some(s) = &mut self.session else {
            return Default::default();
        };
        // mesh edit mode: dim everything, redraw the target mesh on top with
        // a strong wireframe and draggable vertex handles
        if let Some(mi) = self.mesh_edit
            && s.puppet.model().art_meshes.get(mi).is_none()
        {
            self.mesh_edit = None;
            self.mesh_drag = None;
        }
        let mut mesh_op: Option<MeshOp> = None;
        // a click that moved the editing to another mesh does nothing else
        let mut mesh_switched = false;
        if self.mesh_edit.is_none() {
            self.mesh_art = None;
            self.stroke_edit = None;
        }
        if let Some(mi) = self.mesh_edit {
            vp.rect_filled(view, 0.0, Color32::from_black_alpha(150));
            let ptr = ui.ctx().input(|i| i.pointer.latest_pos());
            // the session's other meshes: their lines faint, and a click on
            // one (off the mesh being edited) moves the editing to it
            let mut switch_to = None;
            let screen_tris = |m: usize| -> Vec<[Pos2; 3]> {
                let Some(g) = s.puppet.mesh_geometry(m) else { return Vec::new() };
                let (pairs, _) = g.positions.as_chunks::<2>();
                let pts: Vec<Pos2> = pairs.iter().map(|q| to_screen(q[0], q[1])).collect();
                g.indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter_map(|t| {
                        Some([
                            *pts.get(t[0] as usize)?,
                            *pts.get(t[1] as usize)?,
                            *pts.get(t[2] as usize)?,
                        ])
                    })
                    .collect()
            };
            let inside = |tris: &[[Pos2; 3]], p: Pos2| {
                tris.iter().any(|t| point_edit::point_in_polygon(p, t))
            };
            let pick = resp.clicked() && self.mesh_mode == 0 && !self.mesh_solo;
            let here = pick.then(|| resp.interact_pointer_pos()).flatten();
            let on_current = here.is_some_and(|p| inside(&screen_tris(mi), p));
            for &other in self.mesh_edit_also.iter().filter(|_| !self.mesh_solo) {
                let tris = screen_tris(other);
                let faint = mesh_wire(s, other, theme::pal().text_faint).gamma_multiply(0.5);
                for t in &tris {
                    vp.add(egui::Shape::closed_line(t.to_vec(), Stroke::new(0.6, faint)));
                }
                if switch_to.is_none()
                    && !on_current
                    && let Some(p) = here
                    && inside(&tris, p)
                {
                    switch_to = Some(other);
                }
            }
            if let Some(other) = switch_to {
                let unfinished =
                    s.puppet.model().art_meshes.get(mi).and_then(|m| {
                        mesh_unfinished(m.vertex_count as usize, m.indices.len() / 3)
                    });
                if let Some(why) = unfinished {
                    set_notice(&mut self.notice, crate::i18n::tr(why));
                } else {
                    self.mesh_edit_also.retain(|&m| m != other);
                    self.mesh_edit_also.push(mi);
                    self.mesh_edit = Some(other);
                    self.selected = Some(Sel::Mesh(other));
                    self.mesh_drag = None;
                    self.edge_first = None;
                    self.mesh_picked.clear();
                    self.cut_sweep = None;
                    self.cut_marked.clear();
                    mesh_switched = true;
                    ui.ctx().request_repaint();
                }
            }
            let mesh_id = Some(s.mesh_name(mi));
            let parent = s.puppet.model().art_meshes.get(mi).and_then(|m| m.parent_deformer);
            let tex_slot =
                s.puppet.model().art_meshes.get(mi).map(|m| m.texture as usize).unwrap_or(0);
            // the palette thumbs are 256px; editing wants the real texture
            let tex_id = s.full_texture(&ui.ctx().clone(), tex_slot).map(|t| t.id());

            if let Some(g) = s.puppet.mesh_geometry(mi) {
                let (pairs, _) = g.positions.as_chunks::<2>();
                let mut screen_pts: Vec<Pos2> =
                    pairs.iter().map(|xy| to_screen(xy[0], xy[1])).collect();
                // the art is shown as it was on entering Mesh Edit and stays
                // put; only the nodes and lines move over it (Cubism's way)
                if self.mesh_art.as_ref().is_none_or(|a| a.mesh != mi)
                    && let Some(reference) = s.puppet.model().art_meshes.get(mi).cloned()
                {
                    self.mesh_art = Some(MeshArt {
                        mesh: mi,
                        positions: g.positions.to_vec(),
                        uvs: g.uvs.to_vec(),
                        indices: g.indices.to_vec(),
                        reference,
                    });
                }

                // dev: where the vertices are in window points, for scripted drags
                if !self.dev_mesh_logged && std::env::var_os("AYATSURI_DEV_MESHEDIT").is_some() {
                    self.dev_mesh_logged = true;
                    let ppp = ui.ctx().pixels_per_point();
                    for (vi, sp) in screen_pts.iter().enumerate().take(64) {
                        log::info!(
                            "dev mesh edit vertex {vi} at {:.0} {:.0}",
                            sp.x * ppp,
                            sp.y * ppp
                        );
                    }
                }
                // the nearest vertex within reach, for hover and drag start
                let mut near: Option<(usize, f32)> = None;
                let reach = self.pick_radius.clamp(2.0, 40.0);
                if let Some(ptr) = ptr {
                    for (vi, sp) in screen_pts.iter().enumerate() {
                        let d = sp.distance(ptr);
                        if d < reach && near.is_none_or(|(_, nd)| d < nd) {
                            near = Some((vi, d));
                        }
                    }
                }

                let (alt, ctrl, shift) =
                    ui.ctx().input(|i| (i.modifiers.alt, i.modifiers.ctrl, i.modifiers.shift));
                // the edge (face edge or drawn line) under the pointer
                let edge_at = |ptr: Pos2| -> Option<(u16, u16)> {
                    let (tris, _) = g.indices.as_chunks::<3>();
                    let lines = self.pending_edges.get(&mi).map(Vec::as_slice).unwrap_or(&[]);
                    tris.iter()
                        .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
                        .chain(lines.iter().copied())
                        .filter_map(|(a, b)| {
                            let pa = *screen_pts.get(a as usize)?;
                            let pb = *screen_pts.get(b as usize)?;
                            let seg = pb - pa;
                            let k =
                                ((ptr - pa).dot(seg) / seg.length_sq().max(1e-6)).clamp(0.0, 1.0);
                            Some(((a, b), ptr.distance(pa + seg * k)))
                        })
                        .filter(|&(_, d)| d < 6.0)
                        .min_by(|x, y| x.1.total_cmp(&y.1))
                        .map(|(e, _)| e)
                };
                // whether a new line from a to the pointer would cross an
                // edge or line already there (Cubism leaves the point single)
                let crosses_any = |a: usize, ptr: Pos2| -> bool {
                    let Some(&pa) = screen_pts.get(a) else { return true };
                    let (tris, _) = g.indices.as_chunks::<3>();
                    let lines = self.pending_edges.get(&mi).map(Vec::as_slice).unwrap_or(&[]);
                    let o =
                        |p: Pos2, q: Pos2, r: Pos2| (q - p).x * (r - p).y - (q - p).y * (r - p).x;
                    tris.iter()
                        .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
                        .chain(lines.iter().copied())
                        .any(|(x, y)| {
                            if x as usize == a || y as usize == a {
                                return false;
                            }
                            let (Some(&px), Some(&py)) =
                                (screen_pts.get(x as usize), screen_pts.get(y as usize))
                            else {
                                return false;
                            };
                            o(pa, ptr, px) * o(pa, ptr, py) < 0.0
                                && o(px, py, pa) * o(px, py, ptr) < 0.0
                        })
                };
                if self.edge_first.is_some_and(|v| v >= screen_pts.len()) {
                    self.edge_first = None;
                }
                // Alt+click deletes, as in Cubism: the point under the
                // pointer, or else the edge or line
                let editing_lines = matches!(self.mesh_mode, 1 | 3 | 4);
                if !space && editing_lines && alt && resp.clicked() {
                    if let Some((vi, _)) = near {
                        mesh_op = Some(MeshOp::Del(mi, vi));
                    } else if let Some(ptr) = resp.interact_pointer_pos()
                        && let Some((a, b)) = edge_at(ptr)
                    {
                        mesh_op = Some(MeshOp::Cut(mi, a, b));
                    }
                    self.edge_first = None;
                }
                // the cut tool takes a line with one click
                if !space
                    && self.mesh_mode == 4
                    && !alt
                    && resp.clicked()
                    && near.is_none()
                    && let Some(ptr) = resp.interact_pointer_pos()
                    && let Some((a, b)) = edge_at(ptr)
                {
                    mesh_op = Some(MeshOp::Cut(mi, a, b));
                }
                // a drag with the cut tool that starts off a point sweeps:
                // every edge or line it crosses goes, in one undo step
                if !space && self.mesh_mode == 4 && !alt {
                    if resp.drag_started() && near.is_none() {
                        self.cut_sweep = resp.interact_pointer_pos();
                        self.cut_marked.clear();
                    }
                    if let (Some(from), Some(to)) = (self.cut_sweep, ptr)
                        && resp.dragged()
                    {
                        let (tris, _) = g.indices.as_chunks::<3>();
                        let lines = self.pending_edges.get(&mi).map(Vec::as_slice).unwrap_or(&[]);
                        for (a, b) in tris
                            .iter()
                            .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
                            .chain(lines.iter().copied())
                        {
                            let (Some(&pa), Some(&pb)) =
                                (screen_pts.get(a as usize), screen_pts.get(b as usize))
                            else {
                                continue;
                            };
                            if point_edit::segments_cross(from, to, pa, pb)
                                || point_edit::segment_distance(to, pa, pb) < 6.0
                            {
                                self.cut_marked.insert((a.min(b), a.max(b)));
                            }
                        }
                        self.cut_sweep = Some(to);
                    }
                    for &(a, b) in &self.cut_marked {
                        if let (Some(&pa), Some(&pb)) =
                            (screen_pts.get(a as usize), screen_pts.get(b as usize))
                        {
                            vp.line_segment([pa, pb], Stroke::new(3.0, theme::pal().rotation_red));
                        }
                    }
                    if resp.drag_stopped() && self.cut_sweep.take().is_some() {
                        let edges: Vec<(u16, u16)> =
                            std::mem::take(&mut self.cut_marked).into_iter().collect();
                        if !edges.is_empty() {
                            mesh_op = Some(MeshOp::CutMany(mi, edges));
                        }
                    }
                } else {
                    self.cut_sweep = None;
                    self.cut_marked.clear();
                }
                // Add vertex on an existing point: the chain moves to it,
                // drawing a line from the chain's end first
                if !space
                    && self.mesh_mode == 1
                    && !alt
                    && resp.clicked()
                    && let Some((vi, _)) = near
                {
                    match self.edge_first {
                        Some(first) if first == vi => self.edge_first = None,
                        Some(first) if !ctrl => {
                            mesh_op = Some(MeshOp::Connect(mi, first as u16, vi as u16));
                            if !shift {
                                self.edge_first = Some(vi);
                            }
                        }
                        _ => self.edge_first = Some(vi),
                    }
                }
                if !space
                    && self.mesh_mode == 1
                    && !alt
                    && resp.clicked()
                    && near.is_none()
                    && let Some(ptr) = resp.interact_pointer_pos()
                {
                    // the line from the chain's end, as Cubism draws it:
                    // not with Ctrl (a single point) and not across an edge
                    let chain = self
                        .edge_first
                        .filter(|&c| self.mesh_autoconnect && !ctrl && !crosses_any(c, ptr));
                    // add: inside a face splits it (or drops a loose point
                    // with auto connect off); outside, the point closes a face
                    // onto the nearest open edge; with no faces at all it is
                    // placed against the three nearest points. A point drawn
                    // from the chain is always loose, joined by its line only
                    let (tris, _) = g.indices.as_chunks::<3>();
                    let bary = |c: [usize; 3]| -> Option<[f32; 3]> {
                        let s0 = *screen_pts.get(c[0])?;
                        let s1 = *screen_pts.get(c[1])?;
                        let s2 = *screen_pts.get(c[2])?;
                        let den = (s1.y - s2.y) * (s0.x - s2.x) + (s2.x - s1.x) * (s0.y - s2.y);
                        if den.abs() < 1e-6 {
                            return None;
                        }
                        let w0 =
                            ((s1.y - s2.y) * (ptr.x - s2.x) + (s2.x - s1.x) * (ptr.y - s2.y)) / den;
                        let w1 =
                            ((s2.y - s0.y) * (ptr.x - s2.x) + (s0.x - s2.x) * (ptr.y - s2.y)) / den;
                        Some([w0, w1, 1.0 - w0 - w1])
                    };
                    let mut inside: Option<(usize, [usize; 3], [f32; 3])> = None;
                    let mut closest: Option<([usize; 3], [f32; 3], f32)> = None;
                    for (ti, t) in tris.iter().enumerate() {
                        let c = [t[0] as usize, t[1] as usize, t[2] as usize];
                        let Some(w) = bary(c) else { continue };
                        let worst = w[0].min(w[1]).min(w[2]);
                        if worst >= 0.0 {
                            inside = Some((ti, c, w));
                            break;
                        }
                        if closest.is_none_or(|(_, _, cw)| worst > cw) {
                            closest = Some((c, w, worst));
                        }
                    }
                    let links: Vec<u16> = chain.map(|c| c as u16).into_iter().collect();
                    // a loose point is placed on the art as it was on
                    // entering Mesh Edit: its triangle under the pointer (or
                    // the nearest one), else three of its points
                    let on_art = self.mesh_art.as_ref().filter(|a| a.mesh == mi).and_then(|a| {
                        let pts: Vec<Pos2> = a
                            .positions
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|xy| to_screen(xy[0], xy[1]))
                            .collect();
                        let bary = |c: [usize; 3]| -> Option<[f32; 3]> {
                            let (s0, s1, s2) = (*pts.get(c[0])?, *pts.get(c[1])?, *pts.get(c[2])?);
                            let den = (s1.y - s2.y) * (s0.x - s2.x) + (s2.x - s1.x) * (s0.y - s2.y);
                            if den.abs() < 1e-6 {
                                return None;
                            }
                            let w0 = ((s1.y - s2.y) * (ptr.x - s2.x)
                                + (s2.x - s1.x) * (ptr.y - s2.y))
                                / den;
                            let w1 = ((s2.y - s0.y) * (ptr.x - s2.x)
                                + (s0.x - s2.x) * (ptr.y - s2.y))
                                / den;
                            Some([w0, w1, 1.0 - w0 - w1])
                        };
                        let best = a
                            .indices
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .filter_map(|t| {
                                let c = [t[0] as usize, t[1] as usize, t[2] as usize];
                                bary(c).map(|w| (c, w, w[0].min(w[1]).min(w[2])))
                            })
                            .max_by(|x, y| x.2.total_cmp(&y.2))
                            .map(|(c, w, _)| (c, w));
                        best.or_else(|| {
                            let mut order: Vec<usize> = (0..pts.len()).collect();
                            order.sort_by(|&x, &y| {
                                let d = |i: usize| pts.get(i).map_or(f32::MAX, |p| p.distance(ptr));
                                d(x).total_cmp(&d(y))
                            });
                            let (&p0, &p1) = (order.first()?, order.get(1)?);
                            order
                                .iter()
                                .skip(2)
                                .find_map(|&p2| bary([p0, p1, p2]).map(|w| ([p0, p1, p2], w)))
                        })
                    });
                    if let Some((ti, _, w)) = inside
                        && self.mesh_autoconnect
                        && chain.is_none()
                    {
                        // the texture spot from the art as shown, as a drag's
                        let art_spot =
                            self.mesh_art.as_ref().filter(|a| a.mesh == mi).and_then(|a| {
                                art_uv(&art_screen(a, &to_screen), &a.indices, &a.uvs, ptr)
                            });
                        mesh_op = Some(MeshOp::Add(mi, ti, w, art_spot));
                    } else if let Some((c, w)) = on_art {
                        // outside the faces, auto connect closes a face onto
                        // the nearest open edge (unless drawing a line)
                        let connect =
                            if self.mesh_autoconnect && chain.is_none() && inside.is_none() {
                                let mut count: std::collections::HashMap<(u16, u16), u32> =
                                    std::collections::HashMap::new();
                                for t in tris {
                                    for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                                        *count.entry((x.min(y), x.max(y))).or_insert(0) += 1;
                                    }
                                }
                                let mut best: Option<((u16, u16), f32)> = None;
                                for (&(x, y), &n) in &count {
                                    if n != 1 {
                                        continue;
                                    }
                                    let (Some(&px), Some(&py)) =
                                        (screen_pts.get(x as usize), screen_pts.get(y as usize))
                                    else {
                                        continue;
                                    };
                                    let seg = py - px;
                                    let len2 = seg.length_sq().max(1e-6);
                                    let k = ((ptr - px).dot(seg) / len2).clamp(0.0, 1.0);
                                    let d = ptr.distance(px + seg * k);
                                    if best.is_none_or(|(_, bd)| d < bd) {
                                        best = Some(((x, y), d));
                                    }
                                }
                                best.map(|(e, _)| e)
                            } else {
                                None
                            };
                        mesh_op = Some(MeshOp::AddRef(mi, c, w, connect, links, !shift));
                    } else if let Some((c, w, _)) = closest {
                        let connect = if self.mesh_autoconnect && chain.is_none() {
                            // open edges belong to exactly one face
                            let mut count: std::collections::HashMap<(u16, u16), u32> =
                                std::collections::HashMap::new();
                            for t in tris {
                                for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                                    *count.entry((x.min(y), x.max(y))).or_insert(0) += 1;
                                }
                            }
                            let mut best: Option<((u16, u16), f32)> = None;
                            for (&(x, y), &n) in &count {
                                if n != 1 {
                                    continue;
                                }
                                let (Some(&px), Some(&py)) =
                                    (screen_pts.get(x as usize), screen_pts.get(y as usize))
                                else {
                                    continue;
                                };
                                let seg = py - px;
                                let len2 = seg.length_sq().max(1e-6);
                                let k = ((ptr - px).dot(seg) / len2).clamp(0.0, 1.0);
                                let d = ptr.distance(px + seg * k);
                                if best.is_none_or(|(_, bd)| d < bd) {
                                    best = Some(((x, y), d));
                                }
                            }
                            best.map(|(e, _)| e)
                        } else {
                            None
                        };
                        mesh_op = Some(MeshOp::AddFree(mi, c, w, connect, links, !shift));
                    } else {
                        // no faces: the nearest three points that are not in
                        // a line give the placement
                        let mut order: Vec<usize> = (0..screen_pts.len()).collect();
                        order.sort_by(|&a, &b| {
                            let da = screen_pts.get(a).map_or(f32::MAX, |p| p.distance(ptr));
                            let db = screen_pts.get(b).map_or(f32::MAX, |p| p.distance(ptr));
                            da.total_cmp(&db)
                        });
                        let basis = match (order.first(), order.get(1)) {
                            (Some(&a), Some(&b)) => order
                                .iter()
                                .skip(2)
                                .find_map(|&c| bary([a, b, c]).map(|w| ([a, b, c], w))),
                            _ => None,
                        };
                        match basis {
                            Some((c, w)) => {
                                mesh_op = Some(MeshOp::AddFree(mi, c, w, None, links, !shift));
                            }
                            None => log::warn!(
                                "add point: the mesh's points all lie on one line; place one off it first"
                            ),
                        }
                    }
                }
                // the erase brush: everything the circle sweeps is marked,
                // and the whole stroke goes in one undo step on release
                if self.mesh_mode == 5 && !space {
                    let sizing = size_brush(ui, resp, &mut self.tool_opts.brush_size, 4.0);
                    let r =
                        self.tool_opts.brush_size.clamp(4.0, 400.0) * self.pen.brush(&self.prefs).0;
                    let painting =
                        !sizing && (resp.dragged() || resp.drag_started() || resp.clicked());
                    if painting && let Some(ptr) = resp.interact_pointer_pos() {
                        for (vi, sp) in screen_pts.iter().enumerate() {
                            if sp.distance(ptr) <= r {
                                self.erase_marked.insert(vi);
                            }
                        }
                    }
                    if (resp.drag_stopped() || resp.clicked()) && !self.erase_marked.is_empty() {
                        let marked: Vec<usize> = self.erase_marked.iter().copied().collect();
                        mesh_op = Some(MeshOp::EraseMany(mi, marked));
                        self.erase_marked.clear();
                    }
                    if let Some(ptr) = ptr {
                        brush_ring(ui.ctx(), view, ptr, r, theme::pal().rotation_red);
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                } else {
                    self.erase_marked.clear();
                }
                // connect and cut both work on a pair: first click picks a
                // point, second click acts; clicking empty space resets
                let pairing = matches!(self.mesh_mode, 3 | 4);
                if !space && pairing && !alt && resp.clicked() {
                    match (near, self.edge_first) {
                        (Some((vi, _)), None) => self.edge_first = Some(vi),
                        (Some((vi, _)), Some(first)) if vi == first => self.edge_first = None,
                        (Some((vi, _)), Some(first)) => {
                            mesh_op = Some(if self.mesh_mode == 3 {
                                MeshOp::Connect(mi, first as u16, vi as u16)
                            } else {
                                MeshOp::Cut(mi, first as u16, vi as u16)
                            });
                            // connecting chains: the far point becomes the
                            // next start, so an outline draws click by click
                            self.edge_first = (self.mesh_mode == 3).then_some(vi);
                        }
                        (None, _) => self.edge_first = None,
                    }
                }
                if !pairing && self.mesh_mode != 1 {
                    self.edge_first = None;
                }
                if !space
                    && self.mesh_mode == 2
                    && resp.clicked()
                    && let Some((vi, _)) = near
                {
                    mesh_op = Some(MeshOp::Del(mi, vi));
                }
                // Select points: the picks belong to this mesh only
                if self.mesh_picked_on != Some(mi) {
                    self.mesh_picked.clear();
                    self.mesh_lasso.clear();
                    self.mesh_picked_on = Some(mi);
                }
                self.mesh_picked.retain(|&v| v < screen_pts.len());
                if !space && self.mesh_mode == 6 {
                    let add = ui.ctx().input(|i| i.modifiers.shift);
                    let on_pick = ui.ctx().input(|i| i.pointer.press_origin()).is_some_and(|o| {
                        self.mesh_picked
                            .iter()
                            .any(|&v| screen_pts.get(v).is_some_and(|sp| sp.distance(o) < reach))
                    });
                    if resp.drag_started()
                        && !on_pick
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        self.mesh_lasso = vec![p];
                    }
                    if resp.dragged()
                        && let Some(p) = resp.interact_pointer_pos()
                        && self.mesh_lasso.last().is_none_or(|q| q.distance(p) > 2.0)
                    {
                        self.mesh_lasso.push(p);
                    }
                    if resp.drag_stopped() {
                        let lasso = std::mem::take(&mut self.mesh_lasso);
                        if !add {
                            self.mesh_picked.clear();
                        }
                        if lasso.len() >= 3 {
                            for (vi, sp) in screen_pts.iter().enumerate() {
                                if crate::point_edit::point_in_polygon(*sp, &lasso) {
                                    self.mesh_picked.insert(vi);
                                }
                            }
                        }
                    }
                    if resp.clicked() {
                        match near {
                            Some((vi, _)) if add => {
                                if !self.mesh_picked.remove(&vi) {
                                    self.mesh_picked.insert(vi);
                                }
                            }
                            Some((vi, _)) => {
                                self.mesh_picked.clear();
                                self.mesh_picked.insert(vi);
                            }
                            None if !add => self.mesh_picked.clear(),
                            None => {}
                        }
                    }
                    if self.mesh_lasso.len() > 1 {
                        let mut ring = self.mesh_lasso.clone();
                        if let Some(&first) = ring.first() {
                            ring.push(first);
                        }
                        vp.add(egui::Shape::dashed_line(
                            &ring,
                            Stroke::new(1.2, theme::pal().accent),
                            5.0,
                            3.0,
                        ));
                    }
                    if ptr.is_some() && near.is_none() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                } else {
                    self.mesh_lasso.clear();
                }
                // copy, paste and delete for picked points, in any mode
                let typing = ui.ctx().egui_wants_keyboard_input();
                let (copy_key, paste_key, delete_key) = ui.ctx().input(|i| {
                    let cmd = i.modifiers.command;
                    (
                        i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                            || (cmd && i.key_pressed(egui::Key::C)),
                        i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))
                            || (cmd && i.key_pressed(egui::Key::V)),
                        i.key_pressed(egui::Key::Delete),
                    )
                });
                let menu = self.point_clip_cmd.take();
                let copy = menu == Some(true) || (!typing && copy_key);
                let paste = menu == Some(false) || (!typing && paste_key);
                let (model_pts, _) = g.positions.as_chunks::<2>();
                let model_pts: Vec<Pos2> = model_pts.iter().map(|p| pos2(p[0], p[1])).collect();
                if copy {
                    if self.mesh_picked.is_empty() {
                        log::warn!("copy points: pick some with Select points first");
                    } else {
                        let picked: Vec<usize> = self.mesh_picked.iter().copied().collect();
                        let slot = |v: u16| picked.iter().position(|&p| p == v as usize);
                        let faces: Vec<[usize; 3]> = g
                            .indices
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .filter_map(|t| Some([slot(t[0])?, slot(t[1])?, slot(t[2])?]))
                            .collect();
                        let points: Vec<Pos2> =
                            picked.iter().filter_map(|&v| model_pts.get(v).copied()).collect();
                        log::info!(
                            "copied {} point(s) and {} face(s) from {}",
                            points.len(),
                            faces.len(),
                            s.mesh_name(mi)
                        );
                        // something on the system clipboard, or egui never
                        // reports the Ctrl+V that pastes them
                        ui.ctx().copy_text(format!("Ayatsuri2D points: {}", points.len()));
                        self.point_clip = Some(PointClip { points, faces, from: s.mesh_name(mi) });
                    }
                }
                if paste && let Some(clip) = &self.point_clip {
                    // a pasted point on an existing one (within 3 screen px)
                    // merges into it, so the meshes line up for glue
                    let merge = 3.0 / (scale * c.pixels_per_unit).max(1e-6);
                    let mut placed = Vec::with_capacity(clip.points.len());
                    for &p in &clip.points {
                        let nearest = model_pts
                            .iter()
                            .enumerate()
                            .map(|(v, q)| (v, q.distance(p)))
                            .min_by(|a, b| a.1.total_cmp(&b.1));
                        let point = match nearest {
                            Some((v, d)) if d <= merge => {
                                Some(ayatsuri_core::edit::PastedPoint::Existing(v))
                            }
                            _ => (!g.indices.is_empty())
                                .then(|| mesh_weights(&model_pts, g.indices, p))
                                .flatten()
                                .or_else(|| basis_weights(&model_pts, p))
                                .map(|(c, w)| ayatsuri_core::edit::PastedPoint::At(c, w))
                                // a cleared mesh has too few points to place
                                // on: place it on the art as Mesh Edit began,
                                // as a click does
                                .or_else(|| {
                                    let a = self.mesh_art.as_ref().filter(|a| a.mesh == mi)?;
                                    let (rp, _) = a.positions.as_chunks::<2>();
                                    let rp: Vec<Pos2> =
                                        rp.iter().map(|q| pos2(q[0], q[1])).collect();
                                    (!a.indices.is_empty())
                                        .then(|| mesh_weights(&rp, &a.indices, p))
                                        .flatten()
                                        .or_else(|| basis_weights(&rp, p))
                                        .map(|(c, w)| ayatsuri_core::edit::PastedPoint::OnRef(c, w))
                                }),
                        };
                        match point {
                            Some(pp) => placed.push(pp),
                            None => break,
                        }
                    }
                    if placed.len() == clip.points.len() {
                        mesh_op = Some(MeshOp::Paste(mi, placed, clip.faces.clone()));
                    } else {
                        log::warn!(
                            "paste points: this mesh needs three points not in a line to place them"
                        );
                    }
                }
                if !typing && delete_key && !self.mesh_picked.is_empty() && mesh_op.is_none() {
                    mesh_op =
                        Some(MeshOp::EraseMany(mi, self.mesh_picked.iter().copied().collect()));
                }
                // points drag in Select and in the point and line tools
                // a drag only starts once the pointer has gone past the click
                // distance (wider in pen mode), so the point it grabs is the
                // one where the press began, and that first stretch counts
                let press = ui.ctx().input(|i| i.pointer.press_origin());
                let near_press = press.and_then(|o| {
                    screen_pts
                        .iter()
                        .enumerate()
                        .map(|(vi, sp)| (vi, sp.distance(o)))
                        .filter(|&(_, d)| d < reach)
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                });
                // in Select points a drag that starts on a picked point moves
                // the pick; elsewhere it draws the lasso
                let grabs_pick =
                    near_press.or(near).is_some_and(|(vi, _)| self.mesh_picked.contains(&vi));
                if !space
                    && !alt
                    && (matches!(self.mesh_mode, 0 | 1 | 3 | 4)
                        || (self.mesh_mode == 6 && grabs_pick))
                {
                    if resp.drag_started()
                        && let Some((vi, _)) = near_press.or(near)
                        && let Some(local) = s.puppet.mesh_local_positions(mi)
                    {
                        // a grabbed picked point brings the rest of the pick
                        let group: Vec<(usize, f32, f32)> = if self.mesh_picked.contains(&vi) {
                            self.mesh_picked
                                .iter()
                                .filter(|&&v| v != vi)
                                .map(|&v| (v, 0.0, 0.0))
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let m_uvs = s
                            .puppet
                            .model()
                            .art_meshes
                            .get(mi)
                            .map(|m| m.uvs.clone())
                            .unwrap_or_default();
                        // a group moves as it is, without mirroring
                        let partner = mirror_x
                            .filter(|_| group.is_empty())
                            .and_then(|ax| {
                                point_edit::mirror_partner(&screen_pts, vi, ax, mirror_tol)
                            })
                            .map(|j| (j, 0.0, 0.0));
                        self.mesh_drag = Some(MeshDrag {
                            group,
                            vertex: vi,
                            local,
                            dx: 0.0,
                            dy: 0.0,
                            start: screen_pts.clone(),
                            indices: g.indices.to_vec(),
                            model_uvs: m_uvs,
                            partner,
                        });
                    }
                    if resp.dragged()
                        && let Some(d) = &mut self.mesh_drag
                    {
                        // screen motion to model units, then through the
                        // parent deformer's local jacobian to parent space
                        let delta = match (resp.drag_started(), press, ptr) {
                            (true, Some(o), Some(p)) => p - o,
                            _ => resp.drag_delta(),
                        };
                        let mdx = delta.x / (scale * c.pixels_per_unit);
                        let mdy = delta.y / (scale * c.pixels_per_unit);
                        let at = d.vertex * 2;
                        let px = d.local.get(at).copied().unwrap_or(0.0) + d.dx;
                        let py = d.local.get(at + 1).copied().unwrap_or(0.0) + d.dy;
                        let (ldx, ldy) = parent_delta(&s.puppet, parent, px, py, mdx, mdy);
                        d.dx += ldx;
                        d.dy += ldy;
                        // the mirror moves the other way across the axis
                        if let Some((j, pdx, pdy)) = &mut d.partner {
                            let qx = d.local.get(*j * 2).copied().unwrap_or(0.0) + *pdx;
                            let qy = d.local.get(*j * 2 + 1).copied().unwrap_or(0.0) + *pdy;
                            let (ldx, ldy) = parent_delta(&s.puppet, parent, qx, qy, -mdx, mdy);
                            *pdx += ldx;
                            *pdy += ldy;
                        }
                        // the rest of the pick moves the same way on screen
                        for (j, gdx, gdy) in &mut d.group {
                            let qx = d.local.get(*j * 2).copied().unwrap_or(0.0) + *gdx;
                            let qy = d.local.get(*j * 2 + 1).copied().unwrap_or(0.0) + *gdy;
                            let (ldx, ldy) = parent_delta(&s.puppet, parent, qx, qy, mdx, mdy);
                            *gdx += ldx;
                            *gdy += ldy;
                        }
                    }
                    if resp.drag_stopped()
                        && let Some(d) = self.mesh_drag.take()
                        && (d.dx != 0.0 || d.dy != 0.0)
                    {
                        // the texture coordinate under the drop, read from
                        // the art as shown (the mesh as Mesh Edit began):
                        // read from the mesh as edited so far, each edit's
                        // rounding fed the next and the art drifted
                        let art = self
                            .mesh_art
                            .as_ref()
                            .filter(|a| a.mesh == mi)
                            .map(|a| (art_screen(a, &to_screen), a));
                        let uv_at = |p: Pos2| match &art {
                            Some((pts, a)) => art_uv(pts, &a.indices, &a.uvs, p),
                            None => mesh_weights(&d.start, &d.indices, p)
                                .and_then(|(t, w)| mix_uv(&d.model_uvs, t, w)),
                        };
                        let uv = ptr.and_then(uv_at);
                        let moved = ptr.zip(d.start.get(d.vertex)).map(|(p, &a)| p - a);
                        mesh_op = Some(match (uv, d.partner) {
                            _ if !d.group.is_empty() => {
                                let mut moves = vec![(d.vertex, d.dx, d.dy, uv)];
                                for &(j, gdx, gdy) in &d.group {
                                    let to = moved.zip(d.start.get(j)).map(|(m, &b)| b + m);
                                    moves.push((j, gdx, gdy, to.and_then(uv_at)));
                                }
                                MeshOp::SlideMany(mi, moves)
                            }
                            (uv, Some((j, pdx, pdy))) => {
                                // the mirror's drop: its start, moved the
                                // pointer's way flipped across the axis
                                let drop = ptr.zip(d.start.get(d.vertex)).zip(d.start.get(j)).map(
                                    |((p, &a), &b)| pos2(b.x - (p.x - a.x), b.y + (p.y - a.y)),
                                );
                                let puv = drop.and_then(uv_at);
                                MeshOp::SlideMany(
                                    mi,
                                    vec![(d.vertex, d.dx, d.dy, uv), (j, pdx, pdy, puv)],
                                )
                            }
                            (Some(uv), None) => MeshOp::Slide(mi, d.vertex, d.dx, d.dy, uv),
                            (None, None) => MeshOp::Move(mi, d.vertex, d.dx, d.dy),
                        });
                    }
                }
                // Mirror Edit: deleting a point deletes its mirror too
                if let Some(ax) = mirror_x {
                    let with_mirrors = |list: Vec<usize>| -> Vec<usize> {
                        let mut out = list.clone();
                        for &v in &list {
                            if let Some(j) =
                                point_edit::mirror_partner(&screen_pts, v, ax, mirror_tol)
                                && !out.contains(&j)
                            {
                                out.push(j);
                            }
                        }
                        out
                    };
                    mesh_op = match mesh_op {
                        Some(MeshOp::Del(m, v)) => {
                            let all = with_mirrors(vec![v]);
                            Some(if all.len() > 1 {
                                MeshOp::EraseMany(m, all)
                            } else {
                                MeshOp::Del(m, v)
                            })
                        }
                        Some(MeshOp::EraseMany(m, list)) => {
                            Some(MeshOp::EraseMany(m, with_mirrors(list)))
                        }
                        other => other,
                    };
                }

                // live preview: the dragged vertex follows the pointer, and
                // its mirror the other way across the axis
                if let (Some(d), Some(ptr)) = (&self.mesh_drag, ptr) {
                    if let Some(&a) = d.start.get(d.vertex) {
                        for &(j, _, _) in &d.group {
                            if let (Some(&b), Some(sp)) = (d.start.get(j), screen_pts.get_mut(j)) {
                                *sp = b + (ptr - a);
                            }
                        }
                    }
                    if let Some((j, _, _)) = d.partner
                        && let (Some(&a), Some(&b)) = (d.start.get(d.vertex), d.start.get(j))
                        && let Some(sp) = screen_pts.get_mut(j)
                    {
                        *sp = pos2(b.x - (ptr.x - a.x), b.y + (ptr.y - a.y));
                    }
                    if let Some(sp) = screen_pts.get_mut(d.vertex) {
                        *sp = ptr;
                    }
                }

                // the art above the scrim, frozen as it was on entry: moving,
                // adding or erasing nodes never re-cuts or stretches it
                if let Some(art) = &self.mesh_art {
                    let mut mesh = match tex_id {
                        Some(id) => egui::Mesh::with_texture(id),
                        None => egui::Mesh::default(),
                    };
                    let (pos_pairs, _) = art.positions.as_chunks::<2>();
                    let (uv_pairs, _) = art.uvs.as_chunks::<2>();
                    for (i, p) in pos_pairs.iter().enumerate() {
                        let uv = match (tex_id, uv_pairs.get(i)) {
                            (Some(_), Some(&[u, v])) => pos2(u, v),
                            _ => egui::epaint::WHITE_UV,
                        };
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: to_screen(p[0], p[1]),
                            uv,
                            color: Color32::WHITE,
                        });
                    }
                    mesh.indices.extend(art.indices.iter().map(|&i| i as u32));
                    add_mesh_shape(vp, mesh);
                }

                let wire = mesh_wire(s, mi, theme::pal().accent);
                let stroke = Stroke::new(1.2, wire);
                let (tris, _) = g.indices.as_chunks::<3>();
                for &[a, b, cx] in tris {
                    let (Some(&s0), Some(&s1), Some(&s2)) = (
                        screen_pts.get(a as usize),
                        screen_pts.get(b as usize),
                        screen_pts.get(cx as usize),
                    ) else {
                        continue;
                    };
                    vp.line_segment([s0, s1], stroke);
                    vp.line_segment([s1, s2], stroke);
                    vp.line_segment([s2, s0], stroke);
                }
                let drag_vi = self.mesh_drag.as_ref().map(|d| d.vertex);
                let hover_vi = near.map(|(vi, _)| vi);
                for (vi, sp) in screen_pts.iter().enumerate() {
                    let hot = drag_vi == Some(vi) || (drag_vi.is_none() && hover_vi == Some(vi));
                    let (r, fill) = if self.erase_marked.contains(&vi) {
                        (4.0, theme::pal().rotation_red)
                    } else if self.mesh_picked.contains(&vi) {
                        (4.2, theme::pal().accent)
                    } else if hot && self.mesh_mode != 5 {
                        (4.0, theme::pal().accent)
                    } else {
                        (2.6, Color32::WHITE)
                    };
                    vp.circle(*sp, r, fill, Stroke::new(1.0, wire));
                }
                // a held point shows the closed hand; one under the pointer
                // the pointing hand
                if self.mesh_drag.is_some() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if hover_vi.is_some() && !space && !matches!(self.mesh_mode, 5 | 7) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                for &(x, y) in self.pending_edges.get(&mi).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if let (Some(&px), Some(&py)) =
                        (screen_pts.get(x as usize), screen_pts.get(y as usize))
                    {
                        vp.line_segment([px, py], Stroke::new(1.4, theme::pal().accent));
                    }
                }
                if let Some(first) = self.edge_first
                    && let Some(&fp) = screen_pts.get(first)
                {
                    vp.circle_stroke(fp, 7.0, Stroke::new(1.5, theme::pal().accent));
                    if let Some(ptr) = ptr {
                        vp.add(egui::Shape::dashed_line(
                            &[fp, ptr],
                            Stroke::new(1.2, theme::pal().accent),
                            5.0,
                            3.0,
                        ));
                    }
                }
                // stroke mesh-mapping, drawn over the mesh:
                // strokes stay put while another tool is used, and go with
                // Mesh Edit
                if self.mesh_mode == 7 && !space {
                    let sv = stroke_tool::View { origin, scale, rect: view };
                    let act = stroke_tool::stroke_tool(
                        ui,
                        vp,
                        resp,
                        &mut self.stroke_edit,
                        mi,
                        &self.tool_opts.stroke,
                        sv,
                        (alt, ctrl, shift),
                        (&screen_pts, g.indices),
                        mirror_x.map(|ax| (ax - origin.x) / scale),
                    );
                    if act == Some(stroke_tool::StrokeAct::Confirm) {
                        self.stroke_confirm = true;
                    }
                }
            }

            // a small header bar with the mesh name and the way out
            let bar = Rect::from_min_size(
                pos2(view.center().x - 150.0, view.min.y + 8.0),
                vec2(300.0, 26.0),
            );
            vp.rect_filled(bar, 6.0, theme::pal().chrome);
            vp.rect_stroke(bar, 6.0, Stroke::new(1.0, theme::pal().border), StrokeKind::Outside);
            vp.text(
                pos2(bar.min.x + 10.0, bar.center().y),
                Align2::LEFT_CENTER,
                crate::i18n::trf(
                    "Editing {name}",
                    &[(
                        "name",
                        &truncate(mesh_id.as_deref().unwrap_or(crate::i18n::tr("mesh")), 24),
                    )],
                ),
                FontId::proportional(11.5),
                theme::pal().text,
            );
            let done =
                Rect::from_min_size(pos2(bar.max.x - 56.0, bar.min.y + 4.0), vec2(48.0, 18.0));
            let dresp = ui.interact(done, egui::Id::new("mesh-edit-done"), Sense::click());
            let why_not = s
                .puppet
                .model()
                .art_meshes
                .get(mi)
                .and_then(|am| mesh_unfinished(am.vertex_count as usize, am.indices.len() / 3));
            let fill = if why_not.is_some() {
                theme::pal().accent.gamma_multiply(0.35)
            } else {
                theme::pal().accent
            };
            vp.rect_filled(done, 4.0, fill);
            vp.text(
                done.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Done"),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
            let mut esc = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
            if esc && self.edge_first.is_some() {
                // the first Esc only lets go of the chain (Cubism's deselect)
                self.edge_first = None;
                esc = false;
            }
            if (dresp.clicked() || esc)
                && let Some(why) = why_not
            {
                set_notice(&mut self.notice, crate::i18n::tr(why));
            } else if dresp.clicked() || esc {
                self.mesh_edit = None;
                self.mesh_drag = None;
                if self.tool == Tool::MeshManual {
                    self.tool = Tool::Arrow;
                }
            }
        }
        (mesh_op, mesh_switched)
    }

    /// Apply a Mesh Edit op: move, add, erase or paste points, reading their texture spots again where they end up drawn.
    fn apply_mesh_op(
        &mut self,
        ui: &mut Ui,
        cx: &Scene,
        mesh_op: Option<MeshOp>,
        mesh_switched: bool,
    ) {
        let Scene { mirror_x, mirror_tol, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let Some(s) = &mut self.session else {
            return;
        };
        if let Some(op) = mesh_op.filter(|_| !mesh_switched) {
            // the points this op moves or adds, whose texture spot is read
            // again where they end up drawn
            let settle: Option<(usize, Vec<usize>)> = {
                let count = |mi: usize| {
                    s.puppet.model().art_meshes.get(mi).map_or(0, |m| m.vertex_count as usize)
                };
                match &op {
                    MeshOp::Slide(mi, vi, ..) => Some((*mi, vec![*vi])),
                    MeshOp::SlideMany(mi, moves) => {
                        Some((*mi, moves.iter().filter(|m| m.3.is_some()).map(|m| m.0).collect()))
                    }
                    MeshOp::Add(mi, ..) | MeshOp::AddRef(mi, ..) | MeshOp::AddFree(mi, ..) => {
                        Some((*mi, vec![count(*mi)]))
                    }
                    _ => None,
                }
            };
            // Mirror Edit: an added point gets its mirror across the axis,
            // joined to the mirrors of its lines (Cubism's Add vertex)
            let click = ui.ctx().input(|i| i.pointer.interact_pos());
            let mirror_add = match (&op, mirror_x, click) {
                (
                    MeshOp::Add(mi, ..) | MeshOp::AddRef(mi, ..) | MeshOp::AddFree(mi, ..),
                    Some(ax),
                    Some(p),
                ) if (p.x - ax).abs() > mirror_tol => {
                    let (links, connect) = match &op {
                        MeshOp::AddRef(_, _, _, c, l, _) | MeshOp::AddFree(_, _, _, c, l, _) => {
                            (l.clone(), *c)
                        }
                        _ => (Vec::new(), None),
                    };
                    let split = matches!(op, MeshOp::Add(..));
                    let before: Vec<Pos2> = s
                        .puppet
                        .mesh_geometry(*mi)
                        .map(|g| {
                            g.positions
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|q| to_screen(q[0], q[1]))
                                .collect()
                        })
                        .unwrap_or_default();
                    Some((*mi, ax, pos2(2.0 * ax - p.x, p.y), links, connect, split, before))
                }
                _ => None,
            };
            let applied = match op {
                MeshOp::Move(mi, vi, dx, dy) => {
                    s.edit(|m| ayatsuri_core::edit::move_vertex(m, mi, vi, dx, dy))
                }
                MeshOp::Slide(mi, vi, dx, dy, uv) => {
                    s.edit(|m| ayatsuri_core::edit::slide_vertex(m, mi, vi, dx, dy, uv))
                }
                MeshOp::SlideMany(mi, moves) => {
                    log::debug!("mesh {mi}: {} point(s) moved (Mirror Edit)", moves.len());
                    s.edit(|m| {
                        let mut any = false;
                        for &(vi, dx, dy, uv) in &moves {
                            any |= match uv {
                                Some(uv) => {
                                    ayatsuri_core::edit::slide_vertex(m, mi, vi, dx, dy, uv)
                                }
                                None => ayatsuri_core::edit::move_vertex(m, mi, vi, dx, dy),
                            };
                        }
                        any
                    })
                }
                MeshOp::Add(mi, ti, w, spot) => {
                    let n = s.puppet.model().art_meshes.get(mi).map_or(0, |m| m.vertex_count);
                    let ok = s.edit(|m| {
                        let Some(v) = ayatsuri_core::edit::add_vertex(m, mi, ti, w) else {
                            return false;
                        };
                        if let Some((u, t)) = spot
                            && let Some(am) = m.art_meshes.get_mut(mi)
                            && let Some(pair) = am.uvs.get_mut(v * 2..v * 2 + 2)
                        {
                            pair.copy_from_slice(&[u, t]);
                        }
                        true
                    });
                    if ok && self.mesh_mode == 1 {
                        self.edge_first = Some(n as usize);
                    }
                    ok
                }
                MeshOp::AddRef(mi, corners, w, connect, links, follow) => {
                    let n =
                        s.puppet.model().art_meshes.get(mi).map_or(0, |m| m.vertex_count) as u16;
                    let reference = self.mesh_art.as_ref().map(|a| a.reference.clone());
                    let ok = reference.is_some_and(|r| {
                        s.edit(|m| {
                            ayatsuri_core::edit::add_vertex_from(m, mi, &r, corners, w, connect)
                                .is_some()
                        })
                    });
                    if ok {
                        for l in links {
                            connect_pair(&mut self.pending_edges, s, mi, n, l);
                        }
                        if follow && self.mesh_mode == 1 {
                            self.edge_first = Some(n as usize);
                        }
                    }
                    ok
                }
                MeshOp::AddFree(mi, corners, w, connect, links, follow) => {
                    let n =
                        s.puppet.model().art_meshes.get(mi).map_or(0, |m| m.vertex_count) as u16;
                    let ok = s.edit(|m| {
                        ayatsuri_core::edit::add_free_vertex(m, mi, corners, w, connect).is_some()
                    });
                    // the chain's line, closing a face if it makes a triangle
                    if ok {
                        for l in links {
                            connect_pair(&mut self.pending_edges, s, mi, n, l);
                        }
                        if follow && self.mesh_mode == 1 {
                            self.edge_first = Some(n as usize);
                        }
                    }
                    ok
                }
                MeshOp::Connect(mi, a, b) => connect_pair(&mut self.pending_edges, s, mi, a, b),
                MeshOp::Cut(mi, a, b) => {
                    let key = (a.min(b), a.max(b));
                    let has_edge = ayatsuri_core::edit::has_edge(s.puppet.model(), mi, a, b);
                    let pending = self.pending_edges.entry(mi).or_default();
                    if let Some(at) = pending.iter().position(|&e| e == key) {
                        pending.remove(at);
                        log::debug!("mesh {mi}: line {a}-{b} removed");
                        // a line drawn over an edge (an undone cut) goes with it
                        !has_edge || s.edit(|m| ayatsuri_core::edit::remove_edge(m, mi, a, b))
                    } else if has_edge {
                        // the faces on the edge go with it; their other sides
                        // stay as lines, as Cubism keeps them
                        let sides: Vec<(u16, u16)> = s
                            .puppet
                            .model()
                            .art_meshes
                            .get(mi)
                            .map(|m| {
                                m.indices
                                    .as_chunks::<3>()
                                    .0
                                    .iter()
                                    .filter(|t| t.contains(&a) && t.contains(&b))
                                    .flat_map(|&[x, y, z]| [(x, y), (y, z), (z, x)])
                                    .map(|(x, y)| (x.min(y), x.max(y)))
                                    .filter(|&e| e != key)
                                    .collect()
                            })
                            .unwrap_or_default();
                        log::debug!("mesh {mi}: edge {a}-{b} cut");
                        let ok = s.edit(|m| ayatsuri_core::edit::remove_edge(m, mi, a, b));
                        if ok {
                            let model = s.puppet.model();
                            for (x, y) in sides {
                                if !ayatsuri_core::edit::has_edge(model, mi, x, y)
                                    && !pending.contains(&(x, y))
                                {
                                    pending.push((x, y));
                                }
                            }
                        }
                        ok
                    } else {
                        log::debug!("mesh {mi}: {a} and {b} were not connected");
                        true
                    }
                }
                MeshOp::CutMany(mi, edges) => {
                    let pending = self.pending_edges.entry(mi).or_default();
                    let before = pending.len();
                    pending.retain(|e| !edges.contains(e));
                    let lines = before - pending.len();
                    // the faces on the cut edges go; their other sides that
                    // are not cut themselves stay as lines, as one cut does
                    let tris: Vec<[u16; 3]> = s
                        .puppet
                        .model()
                        .art_meshes
                        .get(mi)
                        .map(|m| m.indices.as_chunks::<3>().0.to_vec())
                        .unwrap_or_default();
                    let mut sides: Vec<(u16, u16)> = Vec::new();
                    let mut faces = false;
                    for &[x, y, z] in &tris {
                        let tri_edges = [(x, y), (y, z), (z, x)].map(|(p, q)| (p.min(q), p.max(q)));
                        if tri_edges.iter().any(|e| edges.contains(e)) {
                            faces = true;
                            sides.extend(tri_edges.iter().filter(|e| !edges.contains(e)));
                        }
                    }
                    let ok = !faces
                        || s.edit(|m| {
                            let mut any = false;
                            for &(a, b) in &edges {
                                any |= ayatsuri_core::edit::remove_edge(m, mi, a, b);
                            }
                            any
                        });
                    if faces && ok {
                        let model = s.puppet.model();
                        for (x, y) in sides {
                            if !ayatsuri_core::edit::has_edge(model, mi, x, y)
                                && !pending.contains(&(x, y))
                            {
                                pending.push((x, y));
                            }
                        }
                    }
                    log::debug!("mesh {mi}: cut sweep removed {} edge(s) and line(s)", edges.len());
                    ok && (faces || lines > 0)
                }
                MeshOp::EraseMany(mi, marked) => {
                    self.pending_edges.remove(&mi);
                    self.edge_first = None;
                    self.mesh_picked.clear();
                    let n = marked.len();
                    let done = s.edit(|m| ayatsuri_core::edit::delete_vertices(m, mi, &marked));
                    if done {
                        log::debug!("mesh {mi}: erase brush removed {n} point(s)");
                    } else {
                        set_notice(
                            &mut self.notice,
                            crate::i18n::tr("A mesh keeps at least three points."),
                        );
                    }
                    done
                }
                MeshOp::Del(mi, vi) => {
                    // indices shift on delete, so pending lines can't survive it
                    self.pending_edges.remove(&mi);
                    self.edge_first = None;
                    self.mesh_picked.clear();
                    let done = s.edit(|m| ayatsuri_core::edit::delete_vertex(m, mi, vi));
                    if !done {
                        set_notice(
                            &mut self.notice,
                            crate::i18n::tr("A mesh keeps at least three points."),
                        );
                    }
                    done
                }
                MeshOp::Paste(mi, points, faces) => {
                    let reference = self
                        .mesh_art
                        .as_ref()
                        .filter(|a| a.mesh == mi)
                        .map(|a| a.reference.clone());
                    let mut got = None;
                    let done = s.edit(|m| {
                        got = ayatsuri_core::edit::paste_points(
                            m,
                            mi,
                            &points,
                            &faces,
                            reference.as_ref(),
                        );
                        got.is_some()
                    });
                    if let Some(verts) = got {
                        let merged = points
                            .iter()
                            .filter(|p| matches!(p, ayatsuri_core::edit::PastedPoint::Existing(_)))
                            .count();
                        log::info!(
                            "pasted {} point(s) into {} ({merged} merged with points already there)",
                            verts.len(),
                            s.mesh_name(mi)
                        );
                        // the pasted points come out picked, ready to move
                        self.mesh_picked = verts.into_iter().collect();
                        self.mesh_picked_on = Some(mi);
                    }
                    done
                }
            };
            if applied
                && let Some((mi, ax, at, links, connect, split, before)) = mirror_add
                && let Some(art) = self.mesh_art.as_ref().filter(|a| a.mesh == mi)
            {
                let partner = |v: u16| {
                    point_edit::mirror_partner(&before, v as usize, ax, mirror_tol)
                        .map(|j| j as u16)
                };
                let n = s.puppet.model().art_meshes.get(mi).map_or(0, |m| m.vertex_count);
                let reference = art.reference.clone();
                let spot = art_uv(&art_screen(art, &to_screen), &art.indices, &art.uvs, at);
                // inside a face, the mirror splits the face it lands in too
                let face = split
                    .then(|| {
                        let g = s.puppet.mesh_geometry(mi)?;
                        let pts: Vec<Pos2> = g
                            .positions
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|q| to_screen(q[0], q[1]))
                            .collect();
                        let (c, w) = mesh_weights(&pts, g.indices, at)?;
                        let ti = g
                            .indices
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .position(|t| t.map(usize::from) == c)?;
                        w.iter().all(|&x| x >= 0.0).then_some((ti, w))
                    })
                    .flatten();
                let placed = match face {
                    Some((ti, w)) => s.edit(|m| {
                        let Some(v) = ayatsuri_core::edit::add_vertex(m, mi, ti, w) else {
                            return false;
                        };
                        if let Some((u, t)) = spot
                            && let Some(pair) = m
                                .art_meshes
                                .get_mut(mi)
                                .and_then(|am| am.uvs.get_mut(v * 2..v * 2 + 2))
                        {
                            pair.copy_from_slice(&[u, t]);
                        }
                        true
                    }),
                    None => {
                        let ap = art_screen(art, &to_screen);
                        let place = (!art.indices.is_empty())
                            .then(|| mesh_weights(&ap, &art.indices, at))
                            .flatten()
                            .or_else(|| basis_weights(&ap, at));
                        let edge = connect.and_then(|(a, b)| Some((partner(a)?, partner(b)?)));
                        place.is_some_and(|(c, w)| {
                            s.edit(|m| {
                                ayatsuri_core::edit::add_vertex_from(m, mi, &reference, c, w, edge)
                                    .is_some()
                            })
                        })
                    }
                };
                if placed {
                    s.join_last_edit();
                    for l in links {
                        if let Some(pl) = partner(l) {
                            connect_pair(&mut self.pending_edges, s, mi, n as u16, pl);
                        }
                    }
                    log::debug!("mesh {mi}: mirrored point {n} placed");
                }
            }
            if !applied {
                log::warn!("mesh edit had nothing to do");
            } else if let Some((mi, verts)) = settle
                && let Some(art) = self.mesh_art.as_ref().filter(|a| a.mesh == mi)
                && let Some(g) = s.puppet.mesh_geometry(mi)
            {
                let spots = art_spots_where_drawn(art, g.positions, &verts);
                if !spots.is_empty() {
                    s.amend(|m| {
                        let Some(am) = m.art_meshes.get_mut(mi) else { return false };
                        for &(v, (u, t)) in &spots {
                            if let Some(pair) = am.uvs.get_mut(v * 2..v * 2 + 2) {
                                pair.copy_from_slice(&[u, t]);
                            }
                        }
                        true
                    });
                }
            }
        }
    }

    /// Glue: weight-coloured points, a yellow tag per glue, and the weight brush while a glue is being edited.
    fn glue_layer(&mut self, ui: &mut Ui, cx: &Scene) {
        let Scene { space, resp, vp, .. } = *cx;
        let to_screen = |x: f32, y: f32| cx.to_screen(x, y);
        let Some(s) = &mut self.session else {
            return;
        };
        // glue: weight-coloured points, a yellow tag per glue, and the weight
        // brush while a glue is being edited. Red is mesh A's priority,
        // green is B's, as in Cubism.
        {
            let sel_meshes: Vec<usize> = match self.selected {
                Some(Sel::Mesh(mi)) => {
                    let mut v = self.multi_sel.clone();
                    if !v.contains(&mi) {
                        v.push(mi);
                    }
                    v
                }
                _ => self.multi_sel.clone(),
            };
            let shown: Vec<usize> = s
                .puppet
                .model()
                .glues
                .iter()
                .enumerate()
                .filter(|(gi, g)| {
                    self.selected_glue == Some(*gi)
                        || self.tool == Tool::Glue
                        || sel_meshes.contains(&(g.art_mesh_a as usize))
                        || sel_meshes.contains(&(g.art_mesh_b as usize))
                })
                .map(|(gi, _)| gi)
                .collect();
            let ptr = ui.ctx().input(|i| i.pointer.latest_pos());
            let shift = ui.ctx().input(|i| i.modifiers.shift);
            // unbinding shifts the glue indices, so it waits until the loop ends
            let mut delete = None;
            for gi in shown {
                let Some(g) = s.puppet.model().glues.get(gi) else { continue };
                let (ga, gb) = (g.art_mesh_a as usize, g.art_mesh_b as usize);
                let (Some(pa), Some(pb)) = (
                    s.puppet.mesh_geometry(ga).map(|x| x.positions.to_vec()),
                    s.puppet.mesh_geometry(gb).map(|x| x.positions.to_vec()),
                ) else {
                    continue;
                };
                let (pairs, _) = g.indices.as_chunks::<2>();
                let (weights, _) = g.weights.as_chunks::<2>();
                let editing = self.selected_glue == Some(gi);
                let mut centre = Vec2::ZERO;
                let mut count = 0.0f32;
                let mut pair_pos: Vec<(Pos2, Pos2)> = Vec::with_capacity(pairs.len());
                for (&[ia, ib], &[w0, w1]) in pairs.iter().zip(weights) {
                    let a = (pa.get(ia as usize * 2), pa.get(ia as usize * 2 + 1));
                    let b = (pb.get(ib as usize * 2), pb.get(ib as usize * 2 + 1));
                    let (Some(&ax), Some(&ay)) = a else { continue };
                    let (Some(&bx), Some(&by)) = b else { continue };
                    let (sa, sb) = (to_screen(ax, ay), to_screen(bx, by));
                    pair_pos.push((sa, sb));
                    centre += sa.to_vec2();
                    count += 1.0;
                    // priority: one minus the pull toward the other side
                    let (pa_, pb_) = (1.0 - w0, 1.0 - w1);
                    let t = pa_ / (pa_ + pb_).max(1e-4);
                    let col =
                        Color32::from_rgb((60.0 + 190.0 * t) as u8, (200.0 - 150.0 * t) as u8, 70);
                    if w0 + w1 < 0.98 {
                        // pulled apart by the A or B brush
                        vp.line_segment([sa, sb], Stroke::new(1.0, col));
                        vp.circle_filled(sb, if editing { 3.0 } else { 2.0 }, col);
                    }
                    vp.circle_filled(sa, if editing { 3.5 } else { 2.4 }, col);
                }
                // the yellow tag, clickable to start editing this glue
                if count > 0.0 {
                    let at = (centre / count).to_pos2() + vec2(0.0, -14.0);
                    let tag = Rect::from_center_size(at, vec2(36.0, 14.0));
                    let tresp = ui.interact(tag, egui::Id::new(("glue-tag", gi)), Sense::click());
                    vp.rect_filled(tag, 3.0, Color32::from_rgb(0xE8, 0xC6, 0x3B));
                    vp.text(
                        tag.center(),
                        Align2::CENTER_CENTER,
                        crate::i18n::tr("Glue"),
                        FontId::proportional(10.0),
                        Color32::BLACK,
                    );
                    if editing {
                        vp.rect_stroke(
                            tag,
                            3.0,
                            Stroke::new(1.5, Color32::WHITE),
                            StrokeKind::Outside,
                        );
                    }
                    if tresp.clicked() {
                        self.selected_glue = Some(gi);
                        self.tool = Tool::Glue;
                    }
                    tresp.context_menu(|ui| {
                        if ui.button(crate::i18n::tr("Delete glue")).clicked() {
                            delete = Some(gi);
                            ui.close();
                        }
                    });
                }
                // the weight brush: strength builds while dragging, lands on
                // release as one undo step
                if editing && self.tool == Tool::Glue && !space {
                    let sizing = size_brush(ui, resp, &mut self.tool_opts.brush_size, 4.0);
                    let (pen_size, pen_strength) = self.pen.brush(&self.prefs);
                    let r = self.tool_opts.brush_size.clamp(4.0, 400.0) * pen_size;
                    if let Some(p) = ptr {
                        vp.circle_stroke(
                            p,
                            r,
                            Stroke::new(1.2, Color32::from_rgb(0xE8, 0xC6, 0x3B)),
                        );
                    }
                    if !sizing
                        && (resp.dragged() || resp.drag_started())
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.001, 0.1);
                        for (pi, (sa, sb)) in pair_pos.iter().enumerate() {
                            let d = sa.distance(p).min(sb.distance(p));
                            if d <= r {
                                let falloff = 1.0 - d / r;
                                let e = self.glue_stroke.entry(pi).or_insert(0.0);
                                *e = (*e + self.glue_strength * pen_strength * falloff * dt * 3.0)
                                    .min(1.0);
                            }
                        }
                    }
                    for (pi, k) in &self.glue_stroke {
                        if let Some((sa, _)) = pair_pos.get(*pi) {
                            vp.circle_stroke(*sa, 3.0 + 4.0 * k, Stroke::new(1.0, Color32::WHITE));
                        }
                    }
                    if resp.drag_stopped() && !self.glue_stroke.is_empty() {
                        let hits: Vec<(usize, f32)> = self.glue_stroke.drain().collect();
                        let brush = match self.glue_mode {
                            1 => ayatsuri_core::edit::GlueBrush::OnlyA,
                            2 => ayatsuri_core::edit::GlueBrush::OnlyB,
                            3 => ayatsuri_core::edit::GlueBrush::Remerge,
                            _ => ayatsuri_core::edit::GlueBrush::Balance { favor_a: !shift },
                        };
                        if s.edit(|m| ayatsuri_core::edit::glue_brush(m, gi, &hits, brush)) {
                            log::debug!(
                                "glue {gi}: weight brush on {} pair(s), {brush:?}",
                                hits.len()
                            );
                        }
                    }
                }
            }
            if let Some(gi) = delete
                && s.edit(|m| ayatsuri_core::edit::unbind_glue(m, gi))
            {
                log::info!("glue {gi} deleted");
                self.selected_glue = None;
                self.glue_stroke.clear();
            }
        }
    }

    /// Rulers and guide lines, and dragging new guides off the rulers.
    fn guide_rulers(&mut self, ui: &mut Ui, cx: &Scene) {
        let Scene { view, origin, scale, mirror_x, vp, .. } = *cx;
        let Some(s) = &mut self.session else {
            return;
        };
        if self.show_guides {
            const RULER: f32 = 14.0;
            if let Some(ax) = mirror_x
                && view.min.x <= ax
                && ax <= view.max.x
            {
                // the mirror axis: dashed, in the accent, with its name at the top
                let col = theme::pal().accent;
                let mut y = view.min.y;
                while y < view.max.y {
                    vp.line_segment(
                        [pos2(ax, y), pos2(ax, (y + 6.0).min(view.max.y))],
                        Stroke::new(1.0, col),
                    );
                    y += 10.0;
                }
                // the name is a tab: drag it to move the axis
                let tab = vp.text(
                    pos2(ax + 6.0, view.min.y + 6.0),
                    Align2::LEFT_TOP,
                    crate::i18n::tr("Mirror"),
                    FontId::proportional(11.0),
                    col,
                );
                let grab = ui
                    .interact(
                        tab.expand(4.0).union(Rect::from_center_size(
                            pos2(ax, tab.center().y),
                            vec2(10.0, tab.height() + 8.0),
                        )),
                        egui::Id::new("mirror-axis-tab"),
                        Sense::drag(),
                    )
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                    .on_hover_text(crate::i18n::tr("Drag to move the mirror axis"));
                if grab.dragged()
                    && let Some(p) = grab.interact_pointer_pos()
                {
                    self.mirror_at = Some((p.x - origin.x) / scale);
                }
            }
            let rulers = !self.prefs.rulers_off;
            let top = Rect::from_min_max(view.min, pos2(view.max.x, view.min.y + RULER));
            let left = Rect::from_min_max(
                pos2(view.min.x, view.min.y + RULER),
                pos2(view.min.x + RULER, view.max.y),
            );
            let canvas_x = |x: f32| (x - origin.x) / scale;
            let canvas_y = |y: f32| (y - origin.y) / scale;
            let screen_x = |x: f32| origin.x + x * scale;
            let screen_y = |y: f32| origin.y + y * scale;
            let snapping = self.pts.drag.is_some();
            for (gi, g) in s.guides.iter().enumerate() {
                let line = if g.vertical {
                    [pos2(screen_x(g.at), view.min.y), pos2(screen_x(g.at), view.max.y)]
                } else {
                    [pos2(view.min.x, screen_y(g.at)), pos2(view.max.x, screen_y(g.at))]
                };
                let stroke = if snapping && self.pts.snapped.contains(&gi) {
                    Stroke::new(2.0, Color32::from_rgb(40, 220, 90))
                } else {
                    let [r, gg, b, a] = g.color;
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(r, gg, b, a))
                };
                vp.line_segment(line, stroke);
            }
            if rulers {
                let chrome = theme::pal().chrome;
                vp.rect_filled(top, 0.0, chrome);
                vp.rect_filled(left, 0.0, chrome);
                let step = [10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0]
                    .into_iter()
                    .find(|st| st * scale >= 60.0)
                    .unwrap_or(10000.0);
                let faint = theme::pal().text_faint;
                let mut x = (canvas_x(top.min.x) / step).floor() * step;
                while screen_x(x) <= top.max.x {
                    let sx = screen_x(x);
                    if sx >= left.max.x {
                        vp.line_segment(
                            [pos2(sx, top.max.y - 5.0), pos2(sx, top.max.y)],
                            Stroke::new(1.0, faint),
                        );
                        vp.text(
                            pos2(sx + 2.0, top.min.y + 1.0),
                            Align2::LEFT_TOP,
                            format!("{x:.0}"),
                            FontId::proportional(8.5),
                            faint,
                        );
                    }
                    x += step;
                }
                let mut y = (canvas_y(left.min.y) / step).floor() * step;
                while screen_y(y) <= left.max.y {
                    let sy = screen_y(y);
                    if sy >= left.min.y {
                        vp.line_segment(
                            [pos2(left.max.x - 5.0, sy), pos2(left.max.x, sy)],
                            Stroke::new(1.0, faint),
                        );
                    }
                    y += step;
                }
                for g in &s.guides {
                    let tip = if g.vertical {
                        pos2(screen_x(g.at), top.max.y)
                    } else {
                        pos2(left.max.x, screen_y(g.at))
                    };
                    let pts = if g.vertical {
                        vec![tip, tip + vec2(-5.0, -8.0), tip + vec2(5.0, -8.0)]
                    } else {
                        vec![tip, tip + vec2(-8.0, -5.0), tip + vec2(-8.0, 5.0)]
                    };
                    let [r, gg, b, a] = g.color;
                    vp.add(egui::Shape::convex_polygon(
                        pts,
                        Color32::from_rgba_unmultiplied(r, gg, b, a),
                        Stroke::NONE,
                    ));
                }
                let top_r =
                    ui.interact(top, egui::Id::new("guide-ruler-top"), Sense::click_and_drag());
                let left_r =
                    ui.interact(left, egui::Id::new("guide-ruler-left"), Sense::click_and_drag());
                let marker_at = |guides: &[ayatsuri_format::GuideLine],
                                 p: Pos2,
                                 on_top: bool|
                 -> Option<usize> {
                    guides.iter().position(|g| {
                        if on_top {
                            g.vertical && (screen_x(g.at) - p.x).abs() <= 5.0
                        } else {
                            !g.vertical && (screen_y(g.at) - p.y).abs() <= 5.0
                        }
                    })
                };
                for (r, on_top) in [(&top_r, true), (&left_r, false)] {
                    let at = r.interact_pointer_pos().or(r.hover_pos());
                    if r.drag_started()
                        && let Some(p) = at
                    {
                        self.guide_drag = match marker_at(&s.guides, p, on_top) {
                            Some(i) => Some(i),
                            None => {
                                log::info!("guide line added from the ruler");
                                s.guides.push(ayatsuri_format::GuideLine::new(
                                    !on_top,
                                    if on_top { canvas_y(p.y) } else { canvas_x(p.x) },
                                ));
                                Some(s.guides.len() - 1)
                            }
                        };
                    }
                    if r.secondary_clicked()
                        && let Some(p) = at
                        && let Some(i) = marker_at(&s.guides, p, on_top)
                    {
                        s.guides.remove(i);
                        s.modified = true;
                    }
                    if r.hovered() && at.is_some_and(|p| marker_at(&s.guides, p, on_top).is_some())
                    {
                        ui.ctx().set_cursor_icon(if on_top {
                            egui::CursorIcon::ResizeHorizontal
                        } else {
                            egui::CursorIcon::ResizeVertical
                        });
                    }
                }
            }
            if let Some(i) = self.guide_drag {
                let (ptr, down) =
                    ui.ctx().input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
                if let (Some(p), Some(g)) = (ptr, s.guides.get_mut(i)) {
                    g.at = if g.vertical { canvas_x(p.x) } else { canvas_y(p.y) }.round();
                    s.modified = true;
                }
                if !down {
                    if ptr.is_none_or(|p| !view.contains(p) || top.contains(p) || left.contains(p))
                        && i < s.guides.len()
                    {
                        s.guides.remove(i);
                    }
                    self.guide_drag = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ayatsuri_format::model::{
        ArtMesh, Binding, Canvas, Deformer, DeformerKind, RotationData, WarpData,
    };

    fn quad_mesh(id: &str, draw_order: f32) -> ArtMesh {
        ArtMesh {
            id: id.into(),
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
            draw_orders: vec![draw_order],
            positions: vec![-0.8, -0.8, 0.8, -0.8, 0.8, 0.8, -0.8, 0.8],
            blend_shapes: Vec::new(),
            clip_group: None,
            clip_inherit: false,
            multiply: Vec::new(),
            screen: Vec::new(),
            skin: None,
        }
    }

    fn warp_deformer(id: &str) -> Deformer {
        let mut positions = Vec::with_capacity(9 * 2);
        for r in 0..3 {
            let y = -0.5 + 0.5 * r as f32;
            for c in 0..3 {
                let x = -0.5 + 0.5 * c as f32;
                positions.extend_from_slice(&[x, y]);
            }
        }
        Deformer {
            id: id.into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            binding: Binding::default(),
            kind: DeformerKind::Warp(WarpData {
                rows: 2,
                cols: 2,
                quad: true,
                opacities: vec![1.0],
                positions,
            }),
            multiply: Vec::new(),
            screen: Vec::new(),
            blend_shapes: Vec::new(),
        }
    }

    fn rotation_deformer(id: &str) -> Deformer {
        Deformer {
            id: id.into(),
            parent_part: None,
            parent_deformer: None,
            visible: true,
            enabled: true,
            binding: Binding::default(),
            kind: DeformerKind::Rotation(RotationData {
                base_angle: 0.0,
                opacities: vec![1.0],
                angles: vec![0.0],
                origins_x: vec![0.0],
                origins_y: vec![0.0],
                scales: vec![1.0],
                reflect_x: vec![false],
                reflect_y: vec![false],
            }),
            multiply: Vec::new(),
            screen: Vec::new(),
            blend_shapes: Vec::new(),
        }
    }

    fn canvas() -> Canvas {
        Canvas {
            width: 400.0,
            height: 400.0,
            pixels_per_unit: 200.0,
            origin_x: 200.0,
            origin_y: 200.0,
        }
    }

    fn editor_with(model: Model) -> (egui::Context, EditorUi) {
        let ctx = egui::Context::default();
        let s = Session::create(&ctx, "t".into(), String::new(), model).unwrap();
        let mut ed = EditorUi::new();
        ed.gpu = false;
        ed.tool = Tool::Arrow;
        ed.session = Some(s);
        (ctx, ed)
    }

    fn screen_of(ed: &EditorUi, rect: Rect, x: f32, y: f32) -> Pos2 {
        let c = ed.session.as_ref().unwrap().puppet.model().canvas;
        let view = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 26.0));
        let (origin, scale) = view_origin_scale(view, c, ed.view_zoom, ed.view_pan);
        pos2(
            origin.x + (c.origin_x + x * c.pixels_per_unit) * scale,
            origin.y + (c.origin_y + y * c.pixels_per_unit) * scale,
        )
    }

    fn run_frame(
        ctx: &egui::Context,
        ed: &mut EditorUi,
        rect: Rect,
        time: &mut f64,
        events: Vec<egui::Event>,
    ) {
        *time += 0.016;
        let input = egui::RawInput {
            screen_rect: Some(rect),
            time: Some(*time),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ed.viewport(ui, rect);
            });
        });
        out.textures_delta.clear();
    }

    fn click_at(ctx: &egui::Context, ed: &mut EditorUi, rect: Rect, time: &mut f64, pos: Pos2) {
        run_frame(ctx, ed, rect, time, vec![egui::Event::PointerMoved(pos)]);
        run_frame(
            ctx,
            ed,
            rect,
            time,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run_frame(
            ctx,
            ed,
            rect,
            time,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }

    #[test]
    fn bezier_anchor_click_does_not_click_through_to_mesh() {
        let mut model = Model::new();
        model.canvas = canvas();
        model.art_meshes.push(quad_mesh("Body", 500.0));
        model.deformers.push(warp_deformer("Warp"));
        let (ctx, mut ed) = editor_with(model);
        ed.selected = Some(Sel::Deformer(0));
        ed.warp_bezier = true;

        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 426.0));
        let mut time = 0.0;

        // Top-left Bezier corner anchor at (-0.5, -0.5)
        let anchor = screen_of(&ed, rect, -0.5, -0.5);
        click_at(&ctx, &mut ed, rect, &mut time, anchor);
        assert_eq!(ed.selected, Some(Sel::Deformer(0)));

        // Interior point away from anchors and Bezier handles picks the mesh immediately
        let interior = screen_of(&ed, rect, 0.15, 0.15);
        click_at(&ctx, &mut ed, rect, &mut time, interior);
        assert_eq!(ed.selected, Some(Sel::Mesh(0)));
    }

    #[test]
    fn rotation_handles_block_click_through_without_setting_pts_hot() {
        let mut model = Model::new();
        model.canvas = canvas();
        model.art_meshes.push(quad_mesh("Body", 500.0));
        model.deformers.push(rotation_deformer("Rot"));
        let (ctx, mut ed) = editor_with(model);
        ed.selected = Some(Sel::Deformer(0));

        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 426.0));
        let mut time = 0.0;
        let o = screen_of(&ed, rect, 0.0, 0.0);
        let tip = o + vec2(0.0, -26.0);
        let ring = o + vec2(ROT_RING, 0.0);

        for handle in [o, tip, ring] {
            click_at(&ctx, &mut ed, rect, &mut time, handle);
            assert_eq!(ed.selected, Some(Sel::Deformer(0)));
            assert!(!ed.pts.hot);
        }

        // Clicking the underlying mesh away from origin/tip/ring picks it
        click_at(&ctx, &mut ed, rect, &mut time, o + vec2(50.0, 0.0));
        assert_eq!(ed.selected, Some(Sel::Mesh(0)));
    }

    #[test]
    fn deform_path_point_click_does_not_click_through_to_mesh() {
        let mut model = Model::new();
        model.canvas = canvas();
        model.art_meshes.push(quad_mesh("Back", 400.0));
        model.art_meshes.push(quad_mesh("Front", 600.0));
        let (ctx, mut ed) = editor_with(model);
        ed.selected = Some(Sel::Mesh(0));
        ed.edit_level = 2;
        ed.deform_paths.insert((0, 2), vec![PathPin { tri: 0, w: [1.0 / 3.0; 3] }]);

        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 426.0));
        let mut time = 0.0;
        // Triangle 0 vertices are (-0.8, -0.8), (0.8, -0.8), (0.8, 0.8)
        let pin = screen_of(&ed, rect, 0.8 / 3.0, -0.8 / 3.0);
        click_at(&ctx, &mut ed, rect, &mut time, pin);
        assert_eq!(ed.selected, Some(Sel::Mesh(0)));
    }
}
