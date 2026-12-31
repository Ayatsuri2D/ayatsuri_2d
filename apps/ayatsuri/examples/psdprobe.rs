// what tinypsd reports per layer, to debug the importer's filters
#![forbid(unsafe_code)]

use ayatsuri_import::tinypsd;

fn main() -> Result<(), String> {
    let path = std::env::args().nth(1).ok_or("usage: psdprobe <file.psd>")?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let options = tinypsd::LoadOptions { load_composite: false, ..Default::default() };
    let psd = tinypsd::load(&bytes, &options).map_err(|e| e.to_string())?;
    println!(
        "canvas {}x{}, {} bit, {:?}",
        psd.width(),
        psd.height(),
        psd.header.depth,
        psd.header.color_mode
    );
    for l in &psd.layers {
        let px = &l.image.pixels;
        let alpha_nonzero = px.chunks(4).filter(|p| p.get(3).copied().unwrap_or(0) > 0).count();
        println!(
            "{:20} {:?} vis {} op {} tlbr {},{},{},{} blend {} alpha>0 px {} clip {} mask {} vmask {}",
            l.name,
            l.section_divider,
            l.visible,
            l.opacity,
            l.bounds.top,
            l.bounds.left,
            l.bounds.bottom,
            l.bounds.right,
            l.blend_mode_str(),
            alpha_nonzero,
            l.clipping,
            l.mask
                .as_ref()
                .map(|m| format!("{}x{}", m.bounds.width(), m.bounds.height()))
                .unwrap_or_default(),
            l.vector_mask.as_ref().map(|m| m.subpaths.len()).unwrap_or(0)
        );
    }
    Ok(())
}
