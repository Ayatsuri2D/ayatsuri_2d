// Photoshop documents through `tinypsd` (MIT, no dependencies, no unsafe,
// bounds checked and fuzzed upstream). It hands back Photoshop's flat layer
// list, bottom to top, with the group markers still in it: a folder record
// above a group's content and a bounding divider below it. This file turns
// that list into the shared layer tree, and applies what Photoshop (and
// Clip Studio, which writes PSDs the same way) composite before the layer
// is drawn:
//   - a hidden folder hides everything in it;
//   - a folder's opacity and blend mode become an offscreen part (`Folder`);
//   - raster and vector layer masks are multiplied into the layer's alpha,
//     the way the Clip Studio importer bakes its masks;
//   - 8, 16 and 32-bit depth, raw, RLE and zip compression and RGB, grey,
//     CMYK, Lab, indexed, duotone and bitmap colour all arrive as 8-bit
//     RGBA, from a PSD or a PSB (large document);
//   - fill opacity (Photoshop's second slider, `iOpa`) multiplies into the
//     layer's opacity.
// The crate is the vendored copy in `vendor/tinypsd` (see VENDORED.md).

use crate::ImportError;
use crate::layers::{Blend, Document, Folder, Layer};
use tinypsd::{LayerMask, LoadOptions, PixelFormat, Rect, SectionDivider, VectorMask};

/// The biggest layer the reader will decode: 16384 x 16384 pixels, the
/// texture pages' ceiling anyway. Guards against a hostile file asking
/// for gigabytes.
const MAX_LAYER_PIXELS: usize = 16384 * 16384;

/// Read a .psd into a layered document, bottom layer first.
pub fn read_psd(bytes: &[u8]) -> Result<Document, ImportError> {
    // the crate is bounds checked; the guard stays so a bug in it can never
    // take the editor down with an open model
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_inner(bytes))) {
        Ok(result) => result,
        Err(_) => Err(ImportError::Export(
            "psd: the file is malformed in a way the PSD reader could not handle".into(),
        )),
    }
}

/// An open group while the layer list is walked top-down.
struct Open {
    /// Its path, outermost folder first, as the model names parts.
    path: Vec<String>,
    /// Whether it or any folder above it has its eye closed.
    hidden: bool,
}

fn read_inner(bytes: &[u8]) -> Result<Document, ImportError> {
    let options = LoadOptions {
        pixel_format: PixelFormat::Rgba8,
        load_layer_pixels: true,
        load_composite: false,
        max_pixels: MAX_LAYER_PIXELS,
    };
    let psd =
        tinypsd::load(bytes, &options).map_err(|e| ImportError::Export(format!("psd: {e}")))?;
    let (cw, ch) = (psd.width().max(0) as u32, psd.height().max(0) as u32);

    let mut layers = Vec::with_capacity(psd.layers.len());
    let mut folders = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    // sibling folders sharing a name (some writers save every folder as
    // "Unnamed Layer") are numbered so their layers do not end up in one part
    let mut seen: std::collections::HashMap<(Vec<String>, String), u32> =
        std::collections::HashMap::new();

    // Photoshop stores the list bottom-up; top-down, a folder record opens
    // its group and the bounding divider below the content closes it
    for l in psd.layers.iter().rev() {
        match l.section_divider {
            SectionDivider::OpenFolder | SectionDivider::ClosedFolder => {
                let parent: Vec<String> = stack.last().map(|o| o.path.clone()).unwrap_or_default();
                let base = clean(&l.name);
                let n = seen.entry((parent.clone(), base.clone())).or_insert(0);
                *n += 1;
                let name = if *n == 1 { base } else { format!("{base} {n}") };
                let mut path = parent;
                path.push(name);
                let hidden = !l.visible || stack.last().is_some_and(|o| o.hidden);
                folders.push(Folder {
                    path: path.clone(),
                    blend: blend_of(&l.blend_mode, &l.name, "folder"),
                    opacity: l.opacity as f32 / 255.0,
                });
                stack.push(Open { path, hidden });
            }
            SectionDivider::BoundingSectionDivider => {
                if stack.pop().is_none() {
                    log::warn!("psd: a group ends that never began; the file's layer tree is odd");
                }
            }
            SectionDivider::None | SectionDivider::Other => {
                let hidden = stack.last().is_some_and(|o| o.hidden);
                let groups = stack.last().map(|o| o.path.clone()).unwrap_or_default();
                layers.push(pixel_layer(l, groups, hidden));
            }
        }
    }
    if !stack.is_empty() {
        log::warn!("psd: {} group(s) never end; the file's layer tree is odd", stack.len());
    }
    layers.reverse();
    Ok(Document { width: cw, height: ch, layers, folders })
}

/// One pixel layer with its masks baked into the alpha.
fn pixel_layer(l: &tinypsd::Layer, groups: Vec<String>, hidden_by_folder: bool) -> Layer {
    let b = l.bounds;
    let (w, h) = (b.width().max(0) as u32, b.height().max(0) as u32);
    let mut rgba = l.image.pixels.clone();
    let want = (w as usize) * (h as usize) * 4;
    if rgba.len() != want {
        // a layer the reader left without pixels (or an odd size): empty,
        // never a slice read past its end
        rgba = vec![0; want];
    }
    if let Some(mask) = &l.mask
        && !mask.disabled
    {
        apply_raster_mask(&mut rgba, b, mask);
    }
    if let Some(mask) = &l.vector_mask
        && !mask.disabled
    {
        apply_vector_mask(&mut rgba, b, mask);
    }
    Layer {
        name: clean(&l.name),
        groups,
        x: b.left,
        y: b.top,
        width: w,
        height: h,
        rgba,
        visible: l.visible && !hidden_by_folder,
        // the Fill slider acts like a second opacity on a plain layer
        opacity: l.opacity as f32 / 255.0 * l.fill_opacity as f32 / 255.0,
        clip_to_below: l.clipping,
        blend: blend_of(&l.blend_mode, &l.name, "layer"),
    }
}

/// A layer or folder name without the NUL some writers end it with.
fn clean(name: &str) -> String {
    name.trim_end_matches('\0').to_string()
}

/// Photoshop's four-letter blend key as a mesh blend. Keys moc3 has no
/// mode for draw normal, with a warning.
fn blend_of(key: &[u8; 4], name: &str, what: &str) -> Blend {
    let known = match key {
        b"pass" => "pass through",
        b"norm" => "normal",
        b"dark" => "darken",
        b"mul " => "multiply",
        b"idiv" => "color burn",
        b"lbrn" => "linear burn",
        b"lite" => "lighten",
        b"scrn" => "screen",
        b"div " => "color dodge",
        b"lddg" => "linear dodge",
        b"over" => "overlay",
        b"sLit" => "soft light",
        b"hLit" => "hard light",
        b"vLit" => "vivid light",
        b"lLit" => "linear light",
        b"hue " => "hue",
        b"colr" => "color",
        _ => "",
    };
    crate::layers::paint_blend(known).unwrap_or_else(|| {
        log::warn!(
            "psd: {what} {name:?} blends as {:?}, which moc3 has no mode for; drawn normal",
            String::from_utf8_lossy(key)
        );
        Blend::NORMAL
    })
}

/// Multiply a raster mask into the alpha of a `bounds`-sized RGBA layer.
fn apply_raster_mask(rgba: &mut [u8], bounds: Rect, mask: &LayerMask) {
    let w = bounds.width().max(0) as usize;
    for (row, y) in rgba.chunks_mut(w * 4).zip(bounds.top..bounds.bottom) {
        for (px, x) in row.chunks_mut(4).zip(bounds.left..bounds.right) {
            let m = mask.value_at(x, y) as u32;
            if let Some(a) = px.get_mut(3) {
                *a = ((*a as u32 * m + 127) / 255) as u8;
            }
        }
    }
}

/// How many sub-scanlines each pixel row is sampled on when a vector mask
/// is rasterised: coverage comes in sixteenths vertically and exactly
/// along a row.
const SUBROWS: usize = 16;

/// Multiply a vector mask (bezier paths, even-odd) into the alpha of a
/// `bounds`-sized RGBA layer.
fn apply_vector_mask(rgba: &mut [u8], bounds: Rect, mask: &VectorMask) {
    let w = bounds.width().max(0) as usize;
    if w == 0 {
        return;
    }
    // "starts filled" paths begin from a full canvas and the shapes cut
    // holes in it: the same as the inverse of the shapes
    let invert = mask.inverted != mask.starts_filled;
    let edges = flatten(mask);
    let mut coverage = vec![0f32; w];
    let mut xs: Vec<f32> = Vec::new();
    for (row, y) in rgba.chunks_mut(w * 4).zip(bounds.top..bounds.bottom) {
        coverage.iter_mut().for_each(|c| *c = 0.0);
        for s in 0..SUBROWS {
            let sy = y as f32 + (s as f32 + 0.5) / SUBROWS as f32;
            xs.clear();
            for &((x0, y0), (x1, y1)) in &edges {
                // half-open in y so a vertex is counted once
                if (y0 <= sy) != (y1 <= sy) {
                    let t = (sy - y0) / (y1 - y0);
                    xs.push(x0 + t * (x1 - x0) - bounds.left as f32);
                }
            }
            xs.sort_by(f32::total_cmp);
            // even-odd: every other span between crossings is inside
            for &[a, b] in xs.as_chunks::<2>().0 {
                add_span(&mut coverage, a, b, 1.0 / SUBROWS as f32);
            }
        }
        for (px, c) in row.chunks_mut(4).zip(coverage.iter()) {
            let mut c = c.clamp(0.0, 1.0);
            if invert {
                c = 1.0 - c;
            }
            if let Some(a) = px.get_mut(3) {
                *a = (*a as f32 * c).round() as u8;
            }
        }
    }
}

/// Add `weight` times the covered fraction of each pixel in [a, b) (layer
/// pixel units) to `coverage`.
fn add_span(coverage: &mut [f32], a: f32, b: f32, weight: f32) {
    let n = coverage.len() as f32;
    let (a, b) = (a.clamp(0.0, n), b.clamp(0.0, n));
    if b <= a {
        return;
    }
    let (ia, ib) = (a.floor() as usize, b.ceil() as usize);
    for (i, c) in coverage.iter_mut().enumerate().take(ib).skip(ia) {
        let (l, r) = (i as f32, i as f32 + 1.0);
        let covered = b.min(r) - a.max(l);
        if covered > 0.0 {
            *c += covered * weight;
        }
    }
}

/// How many straight pieces each bezier segment is cut into.
const CURVE_STEPS: usize = 16;

/// The mask's subpaths as straight edges in document pixels, every
/// subpath closed (Photoshop fills open ones as if closed).
fn flatten(mask: &VectorMask) -> Vec<((f32, f32), (f32, f32))> {
    let mut edges = Vec::new();
    for sub in &mask.subpaths {
        let n = sub.knots.len();
        if n < 2 {
            continue;
        }
        let mut points: Vec<(f32, f32)> = Vec::with_capacity(n * CURVE_STEPS);
        for i in 0..n {
            let (Some(k0), Some(k1)) = (sub.knots.get(i), sub.knots.get((i + 1) % n)) else {
                continue;
            };
            let p0 = (k0.anchor.x, k0.anchor.y);
            let p1 = (k0.outgoing.x, k0.outgoing.y);
            let p2 = (k1.incoming.x, k1.incoming.y);
            let p3 = (k1.anchor.x, k1.anchor.y);
            for s in 0..CURVE_STEPS {
                let t = s as f32 / CURVE_STEPS as f32;
                let u = 1.0 - t;
                let x = u * u * u * p0.0
                    + 3.0 * u * u * t * p1.0
                    + 3.0 * u * t * t * p2.0
                    + t * t * t * p3.0;
                let y = u * u * u * p0.1
                    + 3.0 * u * u * t * p1.1
                    + 3.0 * u * t * t * p2.1
                    + t * t * t * p3.1;
                points.push((x, y));
            }
        }
        for i in 0..points.len() {
            let (Some(&a), Some(&b)) = (points.get(i), points.get((i + 1) % points.len())) else {
                continue;
            };
            if a != b {
                edges.push((a, b));
            }
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PSD builder for the tests: 8-bit RGB (or any depth), raw or RLE
    /// or zip channel data, with the group markers and masks Photoshop
    /// writes. Layers are given bottom to top.
    struct Psd {
        width: u32,
        height: u32,
        depth: u16,
        /// Version 2, the large document format: 8-byte lengths.
        psb: bool,
        /// The header's colour mode; 3 is RGB, 9 is Lab.
        mode: u16,
        layers: Vec<(Vec<u8>, Vec<u8>)>,
    }

    /// A test mask: its bounds (top, left, bottom, right), the default
    /// colour outside them and its values.
    type TestMask<'a> = ((i32, i32, i32, i32), u8, &'a [u8]);

    struct TestLayer<'a> {
        name: &'a str,
        bounds: (i32, i32, i32, i32),
        rgba: &'a [u8],
        opacity: u8,
        visible: bool,
        clipping: bool,
        blend: &'a [u8; 4],
        divider: Option<u32>,
        mask: Option<TestMask<'a>>,
        compression: u16,
        /// The Fill slider, written as an `iOpa` block when given.
        fill: Option<u8>,
    }

    impl Default for TestLayer<'_> {
        fn default() -> Self {
            Self {
                name: "L",
                bounds: (0, 0, 0, 0),
                rgba: &[],
                opacity: 255,
                visible: true,
                clipping: false,
                blend: b"norm",
                divider: None,
                mask: None,
                compression: 0,
                fill: None,
            }
        }
    }

    fn be32(v: u32) -> [u8; 4] {
        v.to_be_bytes()
    }

    /// A section length: 8 bytes in a PSB, 4 in a PSD.
    fn len_bytes(psb: bool, n: usize) -> Vec<u8> {
        if psb { (n as u64).to_be_bytes().to_vec() } else { be32(n as u32).to_vec() }
    }

    /// One channel's bytes at the builder's depth, encoded as asked.
    fn channel(
        depth: u16,
        psb: bool,
        compression: u16,
        values: &[u8],
        w: usize,
        h: usize,
    ) -> Vec<u8> {
        let mut raw = Vec::new();
        for &v in values {
            match depth {
                8 => raw.push(v),
                16 => raw.extend_from_slice(&(v as u16 * 257).to_be_bytes()),
                _ => unreachable!("depth"),
            }
        }
        let mut out = compression.to_be_bytes().to_vec();
        match compression {
            0 => out.extend_from_slice(&raw),
            1 => {
                // RLE: one literal run per row, with the row byte counts first
                let row = w * depth as usize / 8;
                let rows: Vec<&[u8]> = raw.chunks(row.max(1)).collect();
                assert_eq!(rows.len(), h);
                for r in &rows {
                    if psb {
                        out.extend_from_slice(&((r.len() + 1) as u32).to_be_bytes());
                    } else {
                        out.extend_from_slice(&((r.len() + 1) as u16).to_be_bytes());
                    }
                }
                for r in &rows {
                    out.push((r.len() - 1) as u8);
                    out.extend_from_slice(r);
                }
            }
            2 => out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6)),
            _ => unreachable!("compression"),
        }
        out
    }

    impl Psd {
        fn new(width: u32, height: u32) -> Self {
            Self { width, height, depth: 8, psb: false, mode: 3, layers: Vec::new() }
        }

        fn layer(mut self, l: TestLayer) -> Self {
            let (top, left, bottom, right) = l.bounds;
            let (w, h) = ((right - left).max(0) as usize, (bottom - top).max(0) as usize);
            let mut planes: Vec<(i16, Vec<u8>)> = Vec::new();
            if w * h > 0 {
                assert_eq!(l.rgba.len(), w * h * 4);
                for (id, c) in [(-1i16, 3usize), (0, 0), (1, 1), (2, 2)] {
                    let vals: Vec<u8> = l.rgba.chunks(4).map(|p| p[c]).collect();
                    planes.push((id, channel(self.depth, self.psb, l.compression, &vals, w, h)));
                }
            } else {
                for id in [-1i16, 0, 1, 2] {
                    planes.push((id, channel(self.depth, self.psb, 0, &[], 0, 0)));
                }
            }
            let mut mask_block = Vec::new();
            if let Some((mb, default, values)) = l.mask {
                let (mt, ml, mbm, mr) = mb;
                let (mw, mh) = ((mr - ml) as usize, (mbm - mt) as usize);
                assert_eq!(values.len(), mw * mh);
                planes.push((-2, channel(self.depth, self.psb, 0, values, mw, mh)));
                for v in [mt, ml, mbm, mr] {
                    mask_block.extend_from_slice(&v.to_be_bytes());
                }
                mask_block.push(default);
                mask_block.push(0); // flags
                mask_block.extend_from_slice(&[0, 0]); // padding
            }

            let mut rec = Vec::new();
            for v in [top, left, bottom, right] {
                rec.extend_from_slice(&v.to_be_bytes());
            }
            rec.extend_from_slice(&(planes.len() as u16).to_be_bytes());
            for (id, data) in &planes {
                rec.extend_from_slice(&id.to_be_bytes());
                rec.extend_from_slice(&len_bytes(self.psb, data.len()));
            }
            rec.extend_from_slice(b"8BIM");
            rec.extend_from_slice(l.blend);
            rec.push(l.opacity);
            rec.push(u8::from(l.clipping));
            rec.push(if l.visible { 0 } else { 2 });
            rec.push(0);
            // extra data: mask, blending ranges, pascal name, then blocks
            let mut extra = Vec::new();
            extra.extend_from_slice(&be32(mask_block.len() as u32));
            extra.extend_from_slice(&mask_block);
            extra.extend_from_slice(&be32(0)); // blending ranges
            let name = l.name.as_bytes();
            extra.push(name.len() as u8);
            extra.extend_from_slice(name);
            while (extra.len() - 8 - mask_block.len()) % 4 != 0 {
                extra.push(0);
            }
            if let Some(kind) = l.divider {
                extra.extend_from_slice(b"8BIMlsct");
                extra.extend_from_slice(&be32(12));
                extra.extend_from_slice(&be32(kind));
                extra.extend_from_slice(b"8BIM");
                extra.extend_from_slice(l.blend);
            }
            if let Some(fill) = l.fill {
                extra.extend_from_slice(b"8BIMiOpa");
                extra.extend_from_slice(&be32(4));
                extra.extend_from_slice(&[fill, 0, 0, 0]);
            }
            rec.extend_from_slice(&be32(extra.len() as u32));
            rec.extend_from_slice(&extra);
            let mut data = Vec::new();
            for (_, d) in &planes {
                data.extend_from_slice(d);
            }
            self.layers.push((rec, data));
            self
        }

        fn bytes(&self) -> Vec<u8> {
            let mut out = b"8BPS".to_vec();
            out.extend_from_slice(&[0, if self.psb { 2 } else { 1 }]);
            out.extend_from_slice(&[0; 6]);
            out.extend_from_slice(&[0, 3]); // channels
            out.extend_from_slice(&be32(self.height));
            out.extend_from_slice(&be32(self.width));
            out.extend_from_slice(&self.depth.to_be_bytes());
            out.extend_from_slice(&self.mode.to_be_bytes());
            out.extend_from_slice(&be32(0)); // colour mode data
            out.extend_from_slice(&be32(0)); // image resources
            // layer and mask info: records first, then every layer's data
            let mut records = Vec::new();
            let mut datas = Vec::new();
            for (rec, data) in &self.layers {
                records.extend_from_slice(rec);
                datas.extend_from_slice(data);
            }
            let mut info = (self.layers.len() as i16).to_be_bytes().to_vec();
            info.extend_from_slice(&records);
            info.extend_from_slice(&datas);
            if info.len() % 2 == 1 {
                info.push(0);
            }
            let mut lmi = len_bytes(self.psb, info.len());
            lmi.extend_from_slice(&info);
            out.extend_from_slice(&len_bytes(self.psb, lmi.len()));
            out.extend_from_slice(&lmi);
            // merged image: raw, all zero
            out.extend_from_slice(&[0, 0]);
            out.extend(std::iter::repeat_n(
                0u8,
                (self.width * self.height) as usize * 3 * self.depth as usize / 8,
            ));
            out
        }
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    fn solid(px: [u8; 4], n: usize) -> Vec<u8> {
        px.repeat(n)
    }

    #[test]
    fn layers_come_bottom_up_with_their_folders_and_flags() {
        let red = solid(RED, 4);
        let blue = solid(BLUE, 4);
        let psd = Psd::new(8, 8)
            .layer(TestLayer {
                name: "base",
                bounds: (0, 0, 2, 2),
                rgba: &red,
                ..Default::default()
            })
            .layer(TestLayer { name: "</Layer group>", divider: Some(3), ..Default::default() })
            .layer(TestLayer {
                name: "tint",
                bounds: (2, 2, 4, 4),
                rgba: &blue,
                clipping: true,
                opacity: 128,
                blend: b"mul ",
                ..Default::default()
            })
            .layer(TestLayer {
                name: "Face",
                divider: Some(1),
                blend: b"pass",
                ..Default::default()
            })
            .bytes();
        let doc = read_psd(&psd).unwrap();
        assert_eq!((doc.width, doc.height), (8, 8));
        assert_eq!(doc.layers.len(), 2);
        assert_eq!(doc.layers[0].name, "base");
        assert!(doc.layers[0].groups.is_empty());
        assert_eq!((doc.layers[0].x, doc.layers[0].y), (0, 0));
        assert_eq!(doc.layers[0].rgba, red);
        let tint = &doc.layers[1];
        assert_eq!(tint.groups, vec!["Face".to_string()]);
        assert_eq!((tint.x, tint.y, tint.width, tint.height), (2, 2, 2, 2));
        assert!(tint.clip_to_below);
        assert!((tint.opacity - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(tint.blend, crate::layers::paint_blend("multiply").unwrap());
        assert_eq!(doc.folders.len(), 1);
        assert_eq!(doc.folders[0].path, vec!["Face".to_string()]);
        assert!(!doc.folders[0].needs_layer(), "a pass-through folder draws its layers directly");
    }

    #[test]
    fn a_hidden_folder_hides_its_layers_and_a_blending_one_is_recorded() {
        let red = solid(RED, 1);
        let psd = Psd::new(4, 4)
            .layer(TestLayer { name: "</Layer group>", divider: Some(3), ..Default::default() })
            .layer(TestLayer { name: "</Layer group>", divider: Some(3), ..Default::default() })
            .layer(TestLayer {
                name: "deep",
                bounds: (0, 0, 1, 1),
                rgba: &red,
                ..Default::default()
            })
            .layer(TestLayer {
                name: "Inner",
                divider: Some(2),
                blend: b"pass",
                ..Default::default()
            })
            .layer(TestLayer {
                name: "shown",
                bounds: (1, 1, 2, 2),
                rgba: &red,
                ..Default::default()
            })
            .layer(TestLayer {
                name: "Outer",
                divider: Some(1),
                visible: false,
                opacity: 200,
                blend: b"scrn",
                ..Default::default()
            })
            .layer(TestLayer {
                name: "top",
                bounds: (2, 2, 3, 3),
                rgba: &red,
                ..Default::default()
            })
            .bytes();
        let doc = read_psd(&psd).unwrap();
        let by_name = |n: &str| doc.layers.iter().find(|l| l.name == n).unwrap();
        assert!(!by_name("deep").visible, "hidden through two folders");
        assert_eq!(by_name("deep").groups, vec!["Outer".to_string(), "Inner".to_string()]);
        assert!(!by_name("shown").visible, "its own eye is open but the folder's is closed");
        assert!(by_name("top").visible);
        let outer = doc.folders.iter().find(|f| f.path == vec!["Outer".to_string()]).unwrap();
        assert!(outer.needs_layer());
        assert_eq!(outer.blend, crate::layers::paint_blend("screen").unwrap());
        assert!((outer.opacity - 200.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn a_raster_mask_is_baked_into_the_alpha() {
        let red = solid(RED, 16);
        // a 4x4 red layer with a 2x2 mask over its top-left, black outside
        let mask_values = [255, 0, 0, 255];
        let psd = Psd::new(4, 4)
            .layer(TestLayer {
                name: "masked",
                bounds: (0, 0, 4, 4),
                rgba: &red,
                mask: Some(((0, 0, 2, 2), 0, &mask_values)),
                ..Default::default()
            })
            .bytes();
        let doc = read_psd(&psd).unwrap();
        let l = &doc.layers[0];
        let alpha: Vec<u8> = l.rgba.chunks(4).map(|p| p[3]).collect();
        let mut want = vec![0u8; 16];
        want[0] = 255;
        want[5] = 255;
        assert_eq!(alpha, want);
        assert_eq!(&l.rgba[..3], &[255, 0, 0], "colour stays, only alpha changes");
    }

    #[test]
    fn sixteen_bit_rle_and_zip_layers_decode_like_eight_bit_raw() {
        let px: Vec<u8> = (0..16u8).flat_map(|i| [i * 16, 255 - i * 16, 7, 200]).collect();
        for (depth, compression) in [(8, 1), (16, 0), (16, 1), (8, 2), (16, 2)] {
            let mut psd = Psd::new(4, 4);
            psd.depth = depth;
            let bytes = psd
                .layer(TestLayer {
                    name: "pix",
                    bounds: (0, 0, 4, 4),
                    rgba: &px,
                    compression,
                    ..Default::default()
                })
                .bytes();
            let doc = read_psd(&bytes)
                .unwrap_or_else(|e| panic!("depth {depth} compression {compression}: {e}"));
            assert_eq!(doc.layers[0].rgba, px, "depth {depth} compression {compression}");
        }
    }

    #[test]
    fn a_vector_mask_fills_its_shape() {
        // a square path over the left half of a 4x2 layer; built straight
        // from the types since the test writer has no path records
        let knot = |x: f32, y: f32| tinypsd::Knot {
            incoming: tinypsd::Point { x, y },
            anchor: tinypsd::Point { x, y },
            outgoing: tinypsd::Point { x, y },
            linked: false,
        };
        let mask = VectorMask {
            subpaths: vec![tinypsd::Subpath {
                closed: true,
                knots: vec![knot(0.0, 0.0), knot(2.0, 0.0), knot(2.0, 2.0), knot(0.0, 2.0)],
            }],
            inverted: false,
            linked: true,
            disabled: false,
            starts_filled: false,
            density: None,
            feather: None,
        };
        let bounds = Rect { top: 0, left: 0, bottom: 2, right: 4 };
        let mut rgba = solid(RED, 8);
        apply_vector_mask(&mut rgba, bounds, &mask);
        let alpha: Vec<u8> = rgba.chunks(4).map(|p| p[3]).collect();
        assert_eq!(alpha, vec![255, 255, 0, 0, 255, 255, 0, 0]);

        let mut inv = solid(RED, 8);
        apply_vector_mask(&mut inv, bounds, &VectorMask { inverted: true, ..mask.clone() });
        let alpha: Vec<u8> = inv.chunks(4).map(|p| p[3]).collect();
        assert_eq!(alpha, vec![0, 0, 255, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn a_psb_reads_like_a_psd_raw_and_rle() {
        let px: Vec<u8> = (0..16u8).flat_map(|i| [i * 16, 255 - i * 16, 7, 200]).collect();
        for compression in [0, 1] {
            let mut psb = Psd::new(4, 4);
            psb.psb = true;
            let bytes = psb
                .layer(TestLayer { name: "</Layer group>", divider: Some(3), ..Default::default() })
                .layer(TestLayer {
                    name: "pix",
                    bounds: (0, 0, 4, 4),
                    rgba: &px,
                    compression,
                    opacity: 100,
                    ..Default::default()
                })
                .layer(TestLayer { name: "G", divider: Some(1), ..Default::default() })
                .bytes();
            let doc = read_psd(&bytes).unwrap_or_else(|e| panic!("compression {compression}: {e}"));
            assert_eq!(doc.layers.len(), 1);
            assert_eq!(doc.layers[0].rgba, px, "compression {compression}");
            assert_eq!(doc.layers[0].groups, vec!["G".to_string()]);
            assert!((doc.layers[0].opacity - 100.0 / 255.0).abs() < 1e-6);
        }
    }

    #[test]
    fn lab_colour_arrives_as_srgb() {
        // L a b planes ride in the R G B slots of the builder: white, black
        // and a strong red (L 54, a +81, b +70 in Photoshop's 8-bit coding)
        let lab = [255u8, 128, 128, 255, 0, 128, 128, 255, 138, 209, 198, 255];
        let mut psd = Psd::new(3, 1);
        psd.mode = 9;
        let bytes = psd
            .layer(TestLayer {
                name: "lab",
                bounds: (0, 0, 1, 3),
                rgba: &lab,
                ..Default::default()
            })
            .bytes();
        let doc = read_psd(&bytes).unwrap();
        let px = &doc.layers[0].rgba;
        assert!(px[0] >= 250 && px[1] >= 250 && px[2] >= 250, "white: {:?}", &px[..4]);
        assert!(px[4] <= 5 && px[5] <= 5 && px[6] <= 5, "black: {:?}", &px[4..8]);
        assert!(px[8] >= 220 && px[9] <= 40 && px[10] <= 40, "red: {:?}", &px[8..12]);
    }

    #[test]
    fn fill_opacity_multiplies_into_the_layer_opacity() {
        let red = solid(RED, 1);
        let bytes = Psd::new(1, 1)
            .layer(TestLayer {
                name: "half fill",
                bounds: (0, 0, 1, 1),
                rgba: &red,
                opacity: 255,
                fill: Some(128),
                ..Default::default()
            })
            .bytes();
        let doc = read_psd(&bytes).unwrap();
        assert!((doc.layers[0].opacity - 128.0 / 255.0).abs() < 1e-6, "{}", doc.layers[0].opacity);
    }

    #[test]
    fn unknown_blends_draw_normal_and_junk_is_refused() {
        let red = solid(RED, 1);
        let psd = Psd::new(1, 1)
            .layer(TestLayer {
                name: "diff",
                bounds: (0, 0, 1, 1),
                rgba: &red,
                blend: b"diff",
                ..Default::default()
            })
            .bytes();
        let doc = read_psd(&psd).unwrap();
        assert_eq!(doc.layers[0].blend, Blend::NORMAL);
        assert!(read_psd(b"not a psd at all").is_err());
    }
}
