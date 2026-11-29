//! Draws every Wiki mod card the way the app shows it in Portuguese (without the text itself)
//! so the whole set can be checked by eye:
//! - green mark: the game's clean art rebuilt over the card;
//! - red line: no usable clean art, the detected English text is covered from that line down;
//! - orange mark: a layout the app leaves as the Wiki shows it.
//! Uso: audit_cards <guide-sources.json> <diretório das fontes> <diretório de saída>
#[path = "../src/card_layout.rs"]
#[allow(dead_code)]
mod card_layout;
#[path = "../src/guide_sources.rs"]
#[allow(dead_code)]
mod guide_sources;

use std::{collections::BTreeMap, env, error::Error, fs, path::Path};

const CELL: (u32, u32) = (150, 218);
const COLUMNS: u32 = 10;
const PER_SHEET: usize = 80;

fn texture_file(location: &str) -> String {
    location.split('!').next().unwrap_or(location).trim_matches('/').replace('/', "__")
}

/// Blends `color` with `alpha` (0–255) over the pixel.
fn blend(pixel: &mut image::Rgba<u8>, color: [u8; 3], alpha: f32) {
    for channel in 0..3 {
        let base = f32::from(pixel.0[channel]);
        pixel.0[channel] = (base + (f32::from(color[channel]) - base) * alpha / 255.) as u8;
    }
}

/// Alpha at `y` of a list of `(y, alpha)` stops, as the app's vertex gradients interpolate.
fn ramp(stops: &[(f32, f32)], y: f32) -> Option<f32> {
    stops.windows(2).find(|pair| y >= pair[0].0 && y <= pair[1].0).map(|pair| {
        let t = if pair[1].0 > pair[0].0 { (y - pair[0].0) / (pair[1].0 - pair[0].0) } else { 0. };
        pair[0].1 + (pair[1].1 - pair[0].1) * t
    })
}

/// Same geometry as `card_text` in src/main.rs, in card pixels.
fn compose(card: &mut image::RgbaImage, art: &image::RgbaImage, [left, top, size]: [f32; 3], fill: [u8; 3]) {
    let (w, h) = (card.width() as f32, card.height() as f32);
    let cut = h * card_layout::art_cut(w / h);
    let seam = h * 0.035;
    let bottom = h * card_layout::TEXT_BOTTOM;
    let side = size * w;
    let (ax, ay) = (left * w, top * h);
    let art_bottom = (ay + side).min(bottom);
    let end = if ay + side < bottom { 0. } else { 255. };
    let art_stops = [(cut, 0.), (cut + seam, 255.), (art_bottom - h * 0.05, 255.), (art_bottom, end)];
    let shade = [(h * 0.60, 0.), (h * 0.70, 200.), (bottom, 230.)];
    let x_range = (w * card_layout::WINDOW.0) as u32..(w * card_layout::WINDOW.1) as u32;
    for y in (cut as u32)..(bottom as u32) {
        let fy = y as f32 + 0.5;
        for x in x_range.clone() {
            let fx = x as f32 + 0.5;
            let pixel = card.get_pixel_mut(x, y);
            if fy >= cut + seam {
                blend(pixel, fill, 255.);
            }
            let (u, v) = ((fx - ax) / side, (fy - ay) / side);
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                if let Some(alpha) = ramp(&art_stops, fy) {
                    let sample = art.get_pixel((u * art.width() as f32) as u32, (v * art.height() as f32) as u32).0;
                    blend(pixel, [sample[0], sample[1], sample[2]], alpha);
                }
            }
            if let Some(alpha) = ramp(&shade, fy) {
                blend(pixel, fill, alpha);
            }
        }
    }
}

fn mark(cell: &mut image::RgbaImage, color: [u8; 4], y: Option<f32>) {
    let row = y.map_or(0, |y| ((y * CELL.1 as f32) as u32).min(CELL.1 - 1));
    for x in 0..CELL.0 {
        for dy in 0..if y.is_some() { 1 } else { 4 } {
            cell.put_pixel(x, row + dy, image::Rgba(color));
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [sources, inputs, output] = args.as_slice() else {
        return Err("Uso: audit_cards <guide-sources.json> <fontes> <saída>".into());
    };
    let (inputs, output) = (Path::new(inputs), Path::new(output));
    fs::create_dir_all(output)?;
    let data: guide_sources::Sources = serde_json::from_slice(&fs::read(sources)?)?;
    // One cell per distinct card image.
    let cards: BTreeMap<_, _> = data.mods.values().filter_map(|card| Some((card.art.clone()?, card))).collect();
    let mut rows = vec!["file,result,badge".to_owned()];
    let mut cells = Vec::new();
    let mut badges = Vec::new();
    for (file, card) in &cards {
        let Ok(decoded) = image::open(inputs.join("wiki-cards").join(file)) else {
            rows.push(format!("{file},missing"));
            continue;
        };
        let mut image = decoded.thumbnail(512, 512).to_rgba8();
        let layout = card_layout::detect(&image);
        let clean = card.texture.as_deref().zip(card.placement)
            .and_then(|(location, placement)| Some((image::open(inputs.join("export-art").join(texture_file(location))).ok()?.to_rgba8(), placement)));
        let result = match (&layout, &clean) {
            (Some(layout), Some((art, placement))) => {
                compose(&mut image, art, *placement, layout.fill);
                "clean-art"
            }
            (Some(_), None) => "detected-text",
            (None, _) => "original",
        };
        let badge = layout.and_then(|layout| layout.badge).map(|number| number.area);
        rows.push(format!("{file},{result},{}", badge.map_or("none".to_owned(), |[l, r, t, b]| format!("{l:.3}-{r:.3}x{t:.3}-{b:.3}"))));
        // Badge crop, magnified, with the detected digit box (the area the app repaints).
        let (w, h) = (image.width() as f32, image.height() as f32);
        let (x0, y0) = ((w * 0.66) as u32, 0);
        let mut crop = image::imageops::crop_imm(&image, x0, y0, image.width() - x0, (h * 0.16) as u32).to_image();
        if let Some([left, right, top, bottom]) = badge {
            let (l, r) = ((left * w) as u32 - x0, ((right * w) as u32 - x0).min(crop.width() - 1));
            let (t, bt) = ((top * h) as u32, ((bottom * h) as u32).min(crop.height() - 1));
            for x in l..=r { crop.put_pixel(x, t, image::Rgba([255, 0, 255, 255])); crop.put_pixel(x, bt, image::Rgba([255, 0, 255, 255])); }
            for y in t..=bt { crop.put_pixel(l, y, image::Rgba([255, 0, 255, 255])); crop.put_pixel(r, y, image::Rgba([255, 0, 255, 255])); }
        } else if layout.is_some() {
            for x in 0..crop.width() { crop.put_pixel(x, 0, image::Rgba([255, 0, 0, 255])); }
        }
        badges.push(image::imageops::resize(&crop, 150, 75, image::imageops::FilterType::Triangle));
        let mut cell = image::imageops::resize(&image, CELL.0, CELL.1, image::imageops::FilterType::Triangle);
        match result {
            "clean-art" => mark(&mut cell, [40, 220, 90, 255], None),
            "detected-text" => mark(&mut cell, [255, 0, 0, 255], layout.map(|layout| layout.top - 0.015)),
            _ => mark(&mut cell, [255, 170, 0, 255], None),
        }
        cells.push(cell);
    }
    for (index, chunk) in cells.chunks(PER_SHEET).enumerate() {
        let lines = (chunk.len() as u32).div_ceil(COLUMNS);
        let mut sheet = image::RgbaImage::from_pixel(COLUMNS * (CELL.0 + 4), lines * (CELL.1 + 4), image::Rgba([40, 30, 60, 255]));
        for (at, cell) in chunk.iter().enumerate() {
            let at = at as u32;
            image::imageops::overlay(&mut sheet, cell, i64::from((at % COLUMNS) * (CELL.0 + 4)), i64::from((at / COLUMNS) * (CELL.1 + 4)));
        }
        sheet.save(output.join(format!("sheet-{index:02}.png")))?;
    }
    for (index, chunk) in badges.chunks(120).enumerate() {
        let lines = (chunk.len() as u32).div_ceil(COLUMNS);
        let mut sheet = image::RgbaImage::from_pixel(COLUMNS * 154, lines * 79, image::Rgba([40, 30, 60, 255]));
        for (at, cell) in chunk.iter().enumerate() {
            let at = at as u32;
            image::imageops::overlay(&mut sheet, cell, i64::from((at % COLUMNS) * 154), i64::from((at / COLUMNS) * 79));
        }
        sheet.save(output.join(format!("badges-{index:02}.png")))?;
    }
    fs::write(output.join("cards.csv"), rows.join("\n") + "\n")?;
    println!("{} cartas, {} folhas", cells.len(), cells.len().div_ceil(PER_SHEET));
    Ok(())
}
