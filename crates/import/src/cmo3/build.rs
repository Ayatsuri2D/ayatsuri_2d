// From the extract to a model: one padded layer per art mesh goes through
// the layer importer (which packs the art and cuts the quads), then each
// mesh takes its real points, triangles, uvs and keyforms, the deformers
// and parameters come in with theirs, and physics follows physics3's
// shape. At the end the model is evaluated at rest and every mesh is
// checked against where the project says it sits.
//
// Ayatsuri's top level is model units ((px - origin) / pixels per unit)
// and a rotation's offsets are in those units too, so pixels divide by
// pixels per unit there; under a warp the 0..1 grid space is shared.

use ayatsuri_format::model::{
    Binding, BindingAxis, BlendShape, Deformer, DeformerKind, Glue, Model, Parameter, PhysicsGroup,
    PhysicsInput, PhysicsOutput, PhysicsRange, PhysicsRig, RotationData, WarpData, WeightLimit,
};

use super::extract::{self, Extract, Form};
use crate::ImportError;
use crate::layers::{self, Document, Imported, Layer};

fn err(msg: impl Into<String>) -> ImportError {
    ImportError::Export(format!("cmo3: {}", msg.into()))
}

/// Transparent room around each layer, so a mesh's margin reads empty
/// texture, never a neighbour's.
const PAD: u32 = 32;

/// Which space a form's points are in, from its parent.
#[derive(Clone, Copy)]
enum Space {
    Root,
    Warp,
    Rotation,
    /// A rotation that itself sits inside a warp.
    RotationInWarp,
}

/// What comes back from a project.
pub struct Cmo3 {
    pub imported: Imported,
    /// Display names, parallel to the model's parameters.
    pub param_names: Vec<String>,
    /// Parameter folders in palette order: name and member indices.
    pub param_groups: Vec<(String, Vec<u32>)>,
    /// Deformer names, parallel to the model's deformers.
    pub deformer_names: Vec<String>,
    /// Meshes within a pixel of the project at rest, and meshes checked.
    pub within: (usize, usize),
    /// The meshes that landed elsewhere, worst first: pixels off and id.
    pub off: Vec<(f32, String)>,
    /// What the project says that the model has no place for.
    pub keep: ayatsuri_format::CubismKeep,
    /// The meshes, parts and deformers with the palette's eye off, as
    /// indices into the model.
    pub hidden: [Vec<u32>; 3],
    /// Parameter pairs shown as one 2D pad: the indices of X and Y.
    pub combined: Vec<(u32, u32)>,
}

/// A binding and where each keyform goes in Ayatsuri's order (the first
/// parameter changes fastest, as in Cubism).
fn binding_of(
    bindings: &[extract::Binding],
    forms: &[Form],
    params: &[String],
) -> Result<(Binding, Vec<usize>), String> {
    let mut axes = Vec::new();
    let mut curves = Vec::new();
    for b in bindings {
        let p = params
            .iter()
            .position(|q| *q == b.param)
            .ok_or(format!("unknown parameter {}", b.param))?;
        axes.push(BindingAxis { parameter: p as u32, keys: b.keys.clone() });
        // a curve needs three keys to bend through
        if let Some(kind) = b.curve
            && b.keys.len() >= 3
        {
            curves.push(ayatsuri_format::model::AxisCurve { parameter: p as u32, kind });
        }
    }
    let lens: Vec<usize> = axes.iter().map(|a| a.keys.len().max(1)).collect();
    let slots = forms
        .iter()
        .map(|f| {
            let mut idx = 0;
            let mut stride = 1;
            for (i, c) in f.coords.iter().enumerate() {
                idx += c * stride;
                stride *= lens.get(i).copied().unwrap_or(1);
            }
            idx
        })
        .collect();
    Ok((Binding { axes, curves }, slots))
}

/// An object's blend shapes from its shape keys: one per parameter, in the
/// order the file names them, keys rising. `fill` adds one key's form to
/// the shape. A key at 0.0 is the base and holds no keyform, so it is left
/// out, as is a parameter the model does not have.
fn shapes_of(
    keys: &[(String, f32, Form)],
    limits: &[(String, String, f32, f32)],
    param_ids: &[String],
    mut fill: impl FnMut(&mut BlendShape, &Form) -> Result<(), String>,
) -> Result<Vec<BlendShape>, String> {
    let mut order: Vec<&str> = Vec::new();
    for (p, _, _) in keys {
        if !order.contains(&p.as_str()) {
            order.push(p);
        }
    }
    let mut out = Vec::new();
    for p in order {
        let Some(at) = param_ids.iter().position(|x| x == p) else { continue };
        let mut ks: Vec<(f32, &Form)> =
            keys.iter().filter(|(q, k, _)| q == p && *k != 0.0).map(|(_, k, f)| (*k, f)).collect();
        ks.sort_by(|a, b| a.0.total_cmp(&b.0));
        ks.dedup_by(|a, b| a.0 == b.0);
        if ks.is_empty() {
            continue;
        }
        let mut shape = BlendShape { parameter: at as u32, ..Default::default() };
        for (k, f) in ks {
            shape.keys.push(k);
            shape.opacities.push(f.opacity);
            shape.multiply.extend(f.multiply);
            shape.screen.extend(f.screen);
            fill(&mut shape, f)?;
        }
        if shape.multiply.iter().all(|&v| v == 1.0) {
            shape.multiply.clear();
        }
        if shape.screen.iter().all(|&v| v == 0.0) {
            shape.screen.clear();
        }
        // weight limits: the file's flat graph points, one graph per
        // limiting parameter, values rising
        for (_, by, _, _) in limits.iter().filter(|l| l.0 == p) {
            let Some(by_at) = param_ids.iter().position(|x| x == by) else { continue };
            if shape.limits.iter().any(|l| l.parameter as usize == by_at) {
                continue;
            }
            let mut pts: Vec<(f32, f32)> =
                limits.iter().filter(|l| l.0 == p && &l.1 == by).map(|l| (l.2, l.3)).collect();
            pts.sort_by(|a, b| a.0.total_cmp(&b.0));
            pts.dedup_by(|a, b| a.0 == b.0);
            shape.limits.push(WeightLimit {
                parameter: by_at as u32,
                keys: pts.iter().map(|p| p.0).collect(),
                weights: pts.iter().map(|p| p.1).collect(),
            });
        }
        out.push(shape);
    }
    Ok(out)
}

/// An object's multiply and screen colour pools from its forms (three
/// floats a keyform, `n` keyforms); empty when every form is neutral.
fn colors_of(forms: &[extract::Form], slots: &[usize], n: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut mul, mut scr) = (vec![1.0; n * 3], vec![0.0; n * 3]);
    for (f, &s) in forms.iter().zip(slots) {
        if let Some(m) = mul.get_mut(s * 3..s * 3 + 3) {
            m.copy_from_slice(&f.multiply);
        }
        if let Some(c) = scr.get_mut(s * 3..s * 3 + 3) {
            c.copy_from_slice(&f.screen);
        }
    }
    if mul.iter().all(|&v| v == 1.0) {
        mul.clear();
    }
    if scr.iter().all(|&v| v == 0.0) {
        scr.clear();
    }
    (mul, scr)
}

pub fn build(ex: Extract, name: &str) -> Result<Cmo3, ImportError> {
    let (cw, ch) = ex.canvas;

    // 1. one padded layer per art mesh, named by its unique id, so the
    //    importer packs the art and cuts the parts
    let mut layers_in = Vec::with_capacity(ex.meshes.len());
    for m in &ex.meshes {
        let img =
            image::load_from_memory(&m.png).map_err(|e| err(format!("{}: {e}", m.id)))?.to_rgba8();
        let (rx, ry) = (
            m.rect.first().copied().unwrap_or(0) as f32,
            m.rect.get(1).copied().unwrap_or(0) as f32,
        );
        let (rw, rh) = (img.width() as f32, img.height() as f32);
        // a Cubism mesh may reach well past its art: pad each side by how
        // far this mesh goes beyond the layer, plus the margin
        let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = (rx, ry, rx + rw, ry + rh);
        for p in m.points.as_chunks::<2>().0 {
            lo_x = lo_x.min(p[0]);
            lo_y = lo_y.min(p[1]);
            hi_x = hi_x.max(p[0]);
            hi_y = hi_y.max(p[1]);
        }
        let side = |reach: f32| reach.clamp(0.0, 16384.0).ceil() as u32 + PAD;
        let (left, top) = (side(rx - lo_x), side(ry - lo_y));
        let (right, bottom) = (side(hi_x - (rx + rw)), side(hi_y - (ry + rh)));
        let (w, h) = (img.width() + left + right, img.height() + top + bottom);
        if (w as u64) * (h as u64) > 64 << 20 {
            return Err(err(format!("{}: layer too large", m.id)));
        }
        let mut padded = image::RgbaImage::new(w, h);
        image::imageops::replace(&mut padded, &img, left as i64, top as i64);
        // an all but invisible pixel in each corner keeps the trim from
        // cutting the padding away
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            padded.put_pixel(x, y, image::Rgba([0, 0, 0, 1]));
        }
        layers_in.push(Layer {
            name: m.id.clone(),
            groups: m.parts.clone(),
            x: rx as i32 - left as i32,
            y: ry as i32 - top as i32,
            width: w,
            height: h,
            rgba: padded.into_raw(),
            visible: true,
            opacity: 1.0,
            clip_to_below: false,
            blend: crate::layers::Blend::NORMAL,
        });
    }
    let document = Document { width: cw, height: ch, layers: layers_in, folders: Vec::new() };
    let imported = layers::build_atlas(&document)?;
    let mut model: Model = imported.model;
    // the part a palette path names: the importer made one part per
    // distinct path, named by its last segment, parents first
    let mut part_paths: Vec<Vec<String>> = (0..model.parts.len())
        .map(|i| {
            let mut path = Vec::new();
            let mut at = Some(i);
            while let Some(p) = at.filter(|_| path.len() < 64) {
                path.push(imported.part_names.get(p).cloned().unwrap_or_default());
                at = model.parts.get(p).and_then(|x| x.parent_part).map(|x| x as usize);
            }
            path.reverse();
            path
        })
        .collect();
    // the folders no mesh sits in come along too, parents first, and every
    // folder takes the project's ID
    let mut folders: Vec<&super::extract::PartInfo> = ex.parts.iter().collect();
    folders.sort_by_key(|f| f.path.len());
    for super::extract::PartInfo { path, id, .. } in folders {
        let at = match part_paths.iter().position(|p| p == path) {
            Some(i) => i,
            None => {
                let parent = path
                    .split_last()
                    .and_then(|(_, up)| part_paths.iter().position(|p| p == up))
                    .map(|i| i as u32);
                model.parts.push(ayatsuri_format::model::Part {
                    id: String::new(),
                    parent_part: parent,
                    visible: true,
                    enabled: true,
                    binding: Binding::default(),
                    draw_orders: vec![500.0],
                    offscreen: None,
                    blend_shapes: Vec::new(),
                });
                part_paths.push(path.clone());
                model.parts.len() - 1
            }
        };
        if let Some(part) = model.parts.get_mut(at) {
            part.id = id.clone();
        }
    }
    // an ID the project left empty or gave twice is made up afresh
    let mut seen = std::collections::HashSet::new();
    for i in 0..model.parts.len() {
        let id = model.parts.get(i).map(|p| p.id.clone()).unwrap_or_default();
        if id.is_empty() || !seen.insert(id) {
            let mut n = i + 1;
            let fresh = loop {
                let c = format!("Part{n}");
                if !model.parts.iter().any(|p| p.id == c) {
                    break c;
                }
                n += 1;
            };
            seen.insert(fresh.clone());
            if let Some(p) = model.parts.get_mut(i) {
                p.id = fresh;
            }
        }
    }
    let part_names: Vec<String> = part_paths
        .iter()
        .map(|p| p.last().map(|k| super::extract::part_name(k).to_string()).unwrap_or_default())
        .collect();
    let part_index = |path: &[String]| -> Option<u32> {
        if path.is_empty() {
            return None;
        }
        part_paths.iter().position(|p| p == path).map(|i| i as u32)
    };
    let c = model.canvas;
    let ppu = c.pixels_per_unit.max(1e-6);
    let to = |space: Space, x: f32, y: f32| match space {
        Space::Root => ((x - c.origin_x) / ppu, (y - c.origin_y) / ppu),
        Space::Warp => (x, y),
        Space::Rotation | Space::RotationInWarp => (x / ppu, y / ppu),
    };
    let convert = |space: Space, pts: &[f32]| -> Vec<f32> {
        pts.as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| {
                let (x, y) = to(space, p[0], p[1]);
                [x, y]
            })
            .collect()
    };

    // 2. parameters and their folders
    let param_ids: Vec<String> = ex.params.iter().map(|p| p.id.clone()).collect();
    let mut param_names = Vec::with_capacity(ex.params.len());
    let mut folders: Vec<(i64, String, Vec<u32>)> = Vec::new();
    for (i, p) in ex.params.iter().enumerate() {
        model.parameters.push(Parameter {
            id: p.id.clone(),
            min: p.min,
            max: p.max,
            default: p.default,
            repeat: p.repeat,
            decimals: p.decimals,
            blend_shape: p.blend_shape,
        });
        param_names.push(p.name.clone());
        if p.folder.is_empty() {
            continue;
        }
        match folders.iter_mut().find(|f| f.1 == p.folder) {
            Some(f) => f.2.push(i as u32),
            None => folders.push((p.folder_rank, p.folder.clone(), vec![i as u32])),
        }
    }
    folders.sort_by_key(|f| f.0);
    let param_groups: Vec<(String, Vec<u32>)> =
        folders.into_iter().map(|(_, n, v)| (n, v)).collect();

    // 3. deformers, parents first, each keyform in its parent's space
    let uuids: Vec<&str> = ex.deformers.iter().map(|d| d.uuid.as_str()).collect();
    let mut kinds: Vec<Space> = Vec::with_capacity(ex.deformers.len());
    let parent_of = |parent: Option<&str>, kinds: &[Space]| -> (Option<u32>, Space) {
        match parent.and_then(|u| uuids.iter().position(|x| *x == u)) {
            Some(i) => (Some(i as u32), kinds.get(i).copied().unwrap_or(Space::Root)),
            None => (None, Space::Root),
        }
    };
    for d in &ex.deformers {
        let (parent, space) = parent_of(d.parent.as_deref(), &kinds);
        if parent.is_some_and(|p| p as usize >= kinds.len()) {
            return Err(err(format!("{}: parent after child", d.id)));
        }
        let (binding, slots) = binding_of(&d.bindings, &d.forms, &param_ids).map_err(err)?;
        let n = slots.iter().max().map_or(1, |m| m + 1);
        if n > 1 << 16 {
            return Err(err(format!("{}: too many keyforms", d.id)));
        }
        let mut opacities = vec![1.0; n];
        for (f, &s) in d.forms.iter().zip(&slots) {
            if let Some(o) = opacities.get_mut(s) {
                *o = f.opacity;
            }
        }
        let kind = match d.kind {
            extract::DeformerKind::Warp { cols, rows, quad } => {
                let per = ((rows + 1) * (cols + 1) * 2) as usize;
                let mut positions = vec![0.0; per * n];
                for (f, &s) in d.forms.iter().zip(&slots) {
                    let pts = convert(space, &f.positions);
                    if pts.len() != per {
                        return Err(err(format!(
                            "{}: keyform has {} values, grid wants {per}",
                            d.id,
                            pts.len()
                        )));
                    }
                    if let Some(dst) = positions.get_mut(s * per..(s + 1) * per) {
                        dst.copy_from_slice(&pts);
                    }
                }
                kinds.push(Space::Warp);
                DeformerKind::Warp(WarpData { rows, cols, quad, opacities, positions })
            }
            extract::DeformerKind::Rotation { base_angle } => {
                let mut r = RotationData {
                    base_angle,
                    opacities,
                    angles: vec![0.0; n],
                    origins_x: vec![0.0; n],
                    origins_y: vec![0.0; n],
                    scales: vec![1.0; n],
                    reflect_x: vec![false; n],
                    reflect_y: vec![false; n],
                };
                for (f, &s) in d.forms.iter().zip(&slots) {
                    let (ox, oy) = to(space, f.origin[0], f.origin[1]);
                    let set = |v: &mut Vec<f32>, x: f32| {
                        if let Some(slot) = v.get_mut(s) {
                            *slot = x;
                        }
                    };
                    set(&mut r.angles, f.angle);
                    set(&mut r.origins_x, ox);
                    set(&mut r.origins_y, oy);
                    set(&mut r.scales, f.scale);
                    if let Some(slot) = r.reflect_x.get_mut(s) {
                        *slot = f.reflect[0];
                    }
                    if let Some(slot) = r.reflect_y.get_mut(s) {
                        *slot = f.reflect[1];
                    }
                }
                kinds.push(match space {
                    Space::Warp => Space::RotationInWarp,
                    _ => Space::Rotation,
                });
                DeformerKind::Rotation(r)
            }
        };
        let blend_shapes = match &kind {
            DeformerKind::Warp(wd) => {
                let per = ((wd.rows + 1) * (wd.cols + 1) * 2) as usize;
                shapes_of(&d.shapes, &d.limits, &param_ids, |s, f| {
                    let pts = convert(space, &f.positions);
                    if pts.len() != per {
                        return Err(format!(
                            "{}: a blend shape key has {} values",
                            d.id,
                            pts.len()
                        ));
                    }
                    s.positions.extend(pts);
                    Ok(())
                })
            }
            _ => shapes_of(&d.shapes, &d.limits, &param_ids, |s, f| {
                let (ox, oy) = to(space, f.origin[0], f.origin[1]);
                s.angles.push(f.angle);
                s.origins_x.push(ox);
                s.origins_y.push(oy);
                s.scales.push(f.scale);
                Ok(())
            }),
        }
        .map_err(err)?;
        model.deformers.push(Deformer {
            id: d.id.clone(),
            parent_part: part_index(&d.parts),
            parent_deformer: parent,
            visible: true,
            enabled: true,
            binding,
            kind,
            multiply: colors_of(&d.forms, &slots, n).0,
            screen: colors_of(&d.forms, &slots, n).1,
            blend_shapes,
        });
    }

    // 4. meshes: uvs from the layer the importer packed, then every keyform
    let index_of = |id: &str| imported.mesh_names.iter().position(|n| n == id);
    let mut names = imported.mesh_names.clone();
    for m in &ex.meshes {
        let k = index_of(&m.id).ok_or_else(|| err(format!("{}: lost in import", m.id)))?;
        let (parent, space) = parent_of(m.deformer.as_deref(), &kinds);
        let (binding, slots) = binding_of(&m.bindings, &m.forms, &param_ids).map_err(err)?;
        let am = model.art_meshes.get_mut(k).ok_or_else(|| err("mesh index"))?;
        am.flags = m.flags;
        am.blend = m.blend;
        // the importer's quad maps model units to atlas uvs; read each
        // point's uv off it at the mesh's resting canvas position
        let q = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(0.0);
        let (p0, p2) = (
            (q(&am.positions, 0), q(&am.positions, 1)),
            (q(&am.positions, 4), q(&am.positions, 5)),
        );
        let (t0, t2) = ((q(&am.uvs, 0), q(&am.uvs, 1)), (q(&am.uvs, 4), q(&am.uvs, 5)));
        let (dx, dy) = (
            (p2.0 - p0.0).abs().max(1e-6).copysign(p2.0 - p0.0),
            (p2.1 - p0.1).abs().max(1e-6).copysign(p2.1 - p0.1),
        );
        let mut uvs = Vec::with_capacity(m.points.len());
        for p in m.points.as_chunks::<2>().0 {
            let (x, y) = to(Space::Root, p[0], p[1]);
            uvs.push(t0.0 + (x - p0.0) / dx * (t2.0 - t0.0));
            uvs.push(t0.1 + (y - p0.1) / dy * (t2.1 - t0.1));
        }
        let per = m.points.len();
        if per == 0 || per / 2 > u16::MAX as usize {
            return Err(err(format!("{}: {} points", m.id, per / 2)));
        }
        let n = slots.iter().max().map_or(1, |s| s + 1);
        if n > 1 << 16 {
            return Err(err(format!("{}: too many keyforms", m.id)));
        }
        let mut positions = vec![0.0; per * n];
        let mut opacities = vec![1.0; n];
        let mut draw_orders = vec![500.0; n];
        for (f, &s) in m.forms.iter().zip(&slots) {
            let pts = convert(space, &f.positions);
            if pts.len() != per {
                return Err(err(format!(
                    "{}: keyform has {} values, mesh has {per}",
                    m.id,
                    pts.len()
                )));
            }
            if let Some(dst) = positions.get_mut(s * per..(s + 1) * per) {
                dst.copy_from_slice(&pts);
            }
            if let Some(o) = opacities.get_mut(s) {
                *o = f.opacity;
            }
            if let Some(o) = draw_orders.get_mut(s) {
                *o = f.draw_order;
            }
        }
        if m.forms.is_empty() {
            positions = convert(space, &m.points);
        }
        let count = per / 2;
        if m.triangles.iter().any(|&t| t as usize >= count) {
            return Err(err(format!("{}: a triangle points past its {count} points", m.id)));
        }
        am.vertex_count = count as u32;
        am.positions = positions;
        am.uvs = uvs;
        am.indices = m.triangles.clone();
        am.binding = binding;
        am.opacities = opacities;
        am.draw_orders = draw_orders;
        let n_kf = am.opacities.len();
        (am.multiply, am.screen) = colors_of(&m.forms, &slots, n_kf);
        am.blend_shapes = shapes_of(&m.shapes, &m.limits, &param_ids, |s, f| {
            let pts = convert(space, &f.positions);
            if pts.len() != per {
                return Err(format!("{}: a blend shape key has {} values", m.id, pts.len()));
            }
            s.positions.extend(pts);
            Ok(())
        })
        .map_err(err)?;
        am.parent_deformer = parent;
        am.id = m.id.clone();
        // Cubism's eye toggle is a view setting; hidden meshes still export
        am.visible = true;
        am.masks = m
            .clip
            .iter()
            .filter_map(|&i| ex.meshes.get(i))
            .filter_map(|other| index_of(&other.id))
            .map(|i| i as u32)
            .collect();
        if let Some(slot) = names.get_mut(k) {
            *slot = m.name.clone();
        }
    }

    // glue, on the meshes as the model orders them; a pair naming a point
    // the mesh does not have is left out
    for g in &ex.glues {
        let (Some(ma), Some(mb)) = (ex.meshes.get(g.a), ex.meshes.get(g.b)) else { continue };
        let (Some(a), Some(b)) = (index_of(&ma.id), index_of(&mb.id)) else { continue };
        let count = |i: usize| model.art_meshes.get(i).map_or(0, |m| m.vertex_count);
        let (na, nb) = (count(a), count(b));
        let mut weights = Vec::new();
        let mut indices = Vec::new();
        let (pts, _) = g.points.as_chunks::<2>();
        let (ws, _) = g.weights.as_chunks::<2>();
        for (&[ia, ib], w) in pts.iter().zip(ws) {
            if u32::from(ia) < na && u32::from(ib) < nb {
                indices.extend([ia, ib]);
                weights.extend(w);
            }
        }
        // an unkeyed glue holds at full strength
        let forms: Vec<Form> = Vec::new();
        let (binding, _) = binding_of(&g.bindings, &forms, &param_ids).map_err(err)?;
        let lens: Vec<usize> = binding.axes.iter().map(|x| x.keys.len().max(1)).collect();
        let mut intensities = vec![1.0f32; lens.iter().product::<usize>().max(1)];
        for (coords, v) in &g.intensities {
            let mut at = 0;
            let mut stride = 1;
            for (i, c) in coords.iter().enumerate() {
                at += c * stride;
                stride *= lens.get(i).copied().unwrap_or(1);
            }
            if let Some(slot) = intensities.get_mut(at) {
                *slot = *v;
            }
        }
        model.glues.push(Glue {
            id: g.id.clone(),
            art_mesh_a: a as u32,
            art_mesh_b: b as u32,
            binding,
            intensities,
            weights,
            indices,
            blend_shapes: Vec::new(),
        });
    }

    // draw order: Cubism sorts every mesh together, by draw order and then
    // by the Parts palette; the extract is in palette order bottom first,
    // which is the mesh order here, so the runtime's sort breaks ties the
    // same way

    // 5. physics, group for group; Cubism Editor keeps no gravity or wind
    //    in the project, so physics3's defaults apply
    let range = |r: [f32; 3]| PhysicsRange { min: r[0], default: r[1], max: r[2] };
    let groups: Vec<PhysicsGroup> = ex
        .physics
        .iter()
        .map(|g| PhysicsGroup {
            id: g.id.clone(),
            name: g.name.clone(),
            inputs: g
                .inputs
                .iter()
                .map(|i| PhysicsInput {
                    param: i.param.clone(),
                    weight: i.weight,
                    kind: i.kind,
                    reflect: i.reflect,
                })
                .collect(),
            outputs: g
                .outputs
                .iter()
                .map(|o| PhysicsOutput {
                    param: o.param.clone(),
                    vertex: o.vertex,
                    scale: o.scale,
                    weight: o.weight,
                    kind: o.kind,
                    reflect: o.reflect,
                })
                .collect(),
            nodes: g.nodes.clone(),
            norm_position: range(g.position),
            norm_angle: range(g.angle),
        })
        .collect();
    if !groups.is_empty() {
        model.physics = Some(PhysicsRig {
            fps: ex.physics_fps,
            gravity_x: 0.0,
            gravity_y: -1.0,
            wind_x: 0.0,
            wind_y: 0.0,
            groups,
        });
    }

    // 6. the check: at default parameter values every mesh lands where the
    //    project says it rests
    let mut puppet = ayatsuri_core::Puppet::new(model.clone());
    puppet.update();
    let drawn: std::collections::HashMap<usize, Vec<f32>> =
        puppet.drawables().map(|d| (d.mesh, d.positions.to_vec())).collect();
    let mut within = 0usize;
    let mut checked = 0usize;
    let mut worst: Vec<(f32, String)> = Vec::new();
    for m in &ex.meshes {
        let Some(k) = index_of(&m.id) else { continue };
        let Some(got) = drawn.get(&k) else { continue };
        let want = convert(Space::Root, &m.points);
        let e = got.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max) * ppu;
        checked += 1;
        if e <= 1.0 {
            within += 1;
        } else {
            worst.push((e, m.id.clone()));
        }
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    if !worst.is_empty() {
        let shown: Vec<String> =
            worst.iter().take(5).map(|(e, id)| format!("{id} {e:.1}px")).collect();
        log::warn!(
            "cmo3 {name}: {}/{checked} meshes off their rest by over a pixel: {}",
            worst.len(),
            shown.join(", ")
        );
    }

    fn at<'a>(id: &str, mut ids: impl Iterator<Item = &'a String>) -> Option<u32> {
        ids.position(|i| i == id).map(|i| i as u32)
    }
    let mut keep = ayatsuri_format::CubismKeep::default();
    let mut hidden: [Vec<u32>; 3] = Default::default();
    for m in &ex.meshes {
        if m.locked {
            keep.locked_meshes.push(m.id.clone());
        }
        if !m.visible {
            hidden[0].extend(at(&m.id, model.art_meshes.iter().map(|x| &x.id)));
        }
    }
    for f in &ex.parts {
        let Some(i) = part_paths.iter().position(|p| *p == f.path) else { continue };
        if f.locked
            && let Some(p) = model.parts.get(i)
        {
            keep.locked_parts.push(p.id.clone());
        }
        if !f.visible {
            hidden[1].push(i as u32);
        }
    }
    for g in &ex.glues {
        if let Some(i) = part_paths.iter().position(|p| *p == g.parts)
            && let Some(p) = model.parts.get(i)
        {
            keep.glue_parts.push((g.id.clone(), p.id.clone()));
        }
    }
    for d in &ex.deformers {
        if d.locked {
            keep.locked_deformers.push(d.id.clone());
        }
        if !d.visible {
            hidden[2].extend(at(&d.id, model.deformers.iter().map(|x| &x.id)));
        }
    }
    for list in &mut hidden {
        list.sort_unstable();
    }
    let mut combined = Vec::new();
    for (i, p) in ex.params.iter().enumerate() {
        if !p.description.is_empty() {
            keep.param_notes.push((p.id.clone(), p.description.clone()));
        }
        // the pad's Y is the parameter after its X
        if p.combined
            && let Some(y) = ex.params.get(i + 1)
            && let Some(xi) = at(&p.id, model.parameters.iter().map(|q| &q.id))
            && let Some(yi) = at(&y.id, model.parameters.iter().map(|q| &q.id))
        {
            combined.push((xi, yi));
        }
    }

    Ok(Cmo3 {
        keep,
        hidden,
        combined,
        imported: Imported {
            model,
            textures: imported.textures,
            part_names,
            mesh_names: names,
            skipped: imported.skipped,
            scaled: imported.scaled,
            hidden: Vec::new(),
        },
        param_names,
        param_groups,
        deformer_names: ex.deformers.iter().map(|d| d.name.clone()).collect(),
        within: (within, checked),
        off: worst,
    })
}
