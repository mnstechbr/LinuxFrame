//! Where the baked-in text of a WARFRAME Wiki mod card sits. Pure image code, shared by the
//! app and by `examples/audit_cards.rs`, which runs it over every card.

/// Text area of a card that follows the regular or set-mod layout.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// Highest row of the card's own text, as a fraction of the height.
    pub top: f32,
    /// Colour behind the text, just above the type bar.
    pub fill: [u8; 3],
    /// Colour of the card's own text, which depends on its rarity.
    pub ink: [u8; 3],
    /// Drain number in the top-right badge.
    pub badge: Option<Number>,
}

/// Drain number on the badge: its box (`[left, right, top, bottom]`, fractions of the card),
/// the plate behind it and the colour of its digits.
#[derive(Clone, Copy, Debug)]
pub struct Number {
    pub area: [f32; 4],
    pub plate: [u8; 3],
    pub ink: [u8; 3],
}

/// Glyphs in the badge that could be drain digits, left to right, as fractions of the card
/// (`[left, right, top, bottom]`), and the plate colour behind them.
#[derive(Clone, Copy, Debug)]
pub struct Badge {
    glyphs: [[f32; 4]; 8],
    count: usize,
    pub plate: [u8; 3],
}

impl Badge {
    /// Box of the number: the most neighbouring glyphs (up to three) that look like one
    /// number, same height and side by side, ending against the polarity icon (~85% of the
    /// width on every template). The Wiki image may show an older drain than the game data.
    pub fn number(&self) -> Option<[f32; 4]> {
        (1..=3).rev().find_map(|digits| self.digits(digits))
    }

    fn digits(&self, digits: usize) -> Option<[f32; 4]> {
        self.glyphs[..self.count].windows(digits).find_map(|glyphs| {
            let first = glyphs[0];
            let mut union = first;
            for (index, glyph) in glyphs.iter().enumerate() {
                if index > 0 && glyph[0] - glyphs[index - 1][1] > 0.03 {
                    return None;
                }
                if (glyph[2] - first[2]).abs() > 0.008 || (glyph[3] - first[3]).abs() > 0.008 {
                    return None;
                }
                union = [union[0].min(glyph[0]), union[1].max(glyph[1]), union[2].min(glyph[2]), union[3].max(glyph[3])];
            }
            (0.82..0.89).contains(&union[1]).then_some(union)
        })
    }
}

/// Bottom of the text area: the type bar starts right below.
pub const TEXT_BOTTOM: f32 = 0.80;

/// `None` for layouts the app does not repaint (Parazon, Railjack, odd sizes).
pub fn detect(image: &image::RgbaImage) -> Option<Layout> {
    let (width, height) = image.dimensions();
    let ratio = width as f32 / height as f32;
    // 250×364 regular cards and 252×382 set cards; Parazon is 212×310 but teal.
    if !(0.655..=0.69).contains(&ratio) || height < 120 {
        return None;
    }
    let (mut sum, mut count) = ([0u64; 3], 0u64);
    for pixel in image.pixels().filter(|pixel| pixel.0[3] > 200) {
        for (total, value) in sum.iter_mut().zip(pixel.0) {
            *total += u64::from(value);
        }
        count += 1;
    }
    let [r, g, b] = sum.map(|total| total / count.max(1));
    if g > r + 30 && b > r + 30 {
        return None;
    }
    let ink = ink(image);
    let top = ink.map_or(TEXT_BOTTOM, |ink| text_top(image, ink));
    Some(Layout { top, fill: fill(image), ink: ink.unwrap_or([253, 235, 189]), badge: number(image) })
}

/// The badge's number with the average colour of its brightest pixels.
fn number(image: &image::RgbaImage) -> Option<Number> {
    let badge = badge(image)?;
    let area = badge.number()?;
    let (w, h) = (image.width() as f32, image.height() as f32);
    let (mut sum, mut count) = ([0u32; 3], 0u32);
    for y in (area[2] * h) as u32..(area[3] * h) as u32 {
        for x in (area[0] * w) as u32..(area[1] * w) as u32 {
            let pixel = image.get_pixel(x, y).0;
            if luminance(pixel) > 180 {
                for (total, value) in sum.iter_mut().zip(pixel) {
                    *total += u32::from(value);
                }
                count += 1;
            }
        }
    }
    (count > 0).then(|| Number { area, plate: badge.plate, ink: sum.map(|total| (total / count) as u8) })
}

/// Finds the glyphs on the badge's dark plate: light shapes a digit tall, left to right. The
/// plate's light outline is one long connected line, so it is never taken for a glyph.
fn badge(image: &image::RgbaImage) -> Option<Badge> {
    let (width, height) = image.dimensions();
    let (w, h) = (width as f32, height as f32);
    let (x0, x1) = ((w * 0.70) as u32, ((w * 0.95) as u32).min(width));
    let (y0, y1) = ((h * 0.03) as u32, ((h * 0.15) as u32).min(height));
    let light = |x: u32, y: u32| luminance(image.get_pixel(x, y).0) > 150;
    let (cols, rows) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut seen = vec![false; cols * rows];
    let mut found = Vec::new();
    for start in 0..cols * rows {
        let (sx, sy) = (x0 + (start % cols) as u32, y0 + (start / cols) as u32);
        if seen[start] || !light(sx, sy) {
            continue;
        }
        seen[start] = true;
        let (mut stack, mut bounds) = (vec![(sx, sy)], (sx, sx, sy, sy));
        while let Some((x, y)) = stack.pop() {
            bounds = (bounds.0.min(x), bounds.1.max(x), bounds.2.min(y), bounds.3.max(y));
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if (x0..x1).contains(&nx) && (y0..y1).contains(&ny) {
                    let index = (ny - y0) as usize * cols + (nx - x0) as usize;
                    if !seen[index] && light(nx, ny) {
                        seen[index] = true;
                        stack.push((nx, ny));
                    }
                }
            }
        }
        let (l, r, t, b) = bounds;
        let tall = (b - t + 1) as f32 / h;
        // Left of ~76% is the plate's tip or the art beside it.
        if (0.025..=0.05).contains(&tall) && ((r - l + 1) as f32) < w * 0.05 && l as f32 >= w * 0.76 {
            found.push(bounds);
        }
    }
    found.sort_by_key(|bounds| bounds.0);
    found.truncate(8);
    let &(left, _, top, bottom) = found.first()?;
    let right = found.iter().map(|bounds| bounds.1).max()?;
    let mut dark = Vec::new();
    for y in top..=bottom {
        for x in left..=right {
            let pixel = image.get_pixel(x, y).0;
            if luminance(pixel) <= 150 {
                dark.push([pixel[0], pixel[1], pixel[2]]);
            }
        }
    }
    dark.sort_by_key(|pixel| luminance([pixel[0], pixel[1], pixel[2], 255]));
    // Digits sit on a dark plate; bright art with light specks is not a badge.
    // Around a glyph the plate mixes with its antialiased edge; its darker quarter is the plate.
    let plate = *dark.get(dark.len() / 4)?;
    if luminance([plate[0], plate[1], plate[2], 255]) > 110 {
        return None;
    }
    let mut glyphs = [[0.; 4]; 8];
    for (glyph, &(l, r, t, b)) in glyphs.iter_mut().zip(&found) {
        *glyph = [l as f32 / w, (r + 1) as f32 / w, t as f32 / h, (b + 1) as f32 / h];
    }
    Some(Badge { glyphs, count: found.len(), plate })
}

/// Average dark colour of the row just above the type bar.
fn fill(image: &image::RgbaImage) -> [u8; 3] {
    let (width, height) = image.dimensions();
    let row = (height as f32 * (TEXT_BOTTOM - 0.01)) as u32;
    let (mut sum, mut count) = ([0u32; 3], 0u32);
    for x in width / 8..width * 7 / 8 {
        let [r, g, b, _] = image.get_pixel(x, row).0;
        if r.max(g).max(b) < 120 {
            for (total, value) in sum.iter_mut().zip([r, g, b]) {
                *total += u32::from(value);
            }
            count += 1;
        }
    }
    sum.map(|total| (total / count.max(1)) as u8)
}

fn luminance([r, g, b, _]: [u8; 4]) -> u16 {
    (u16::from(r) * 30 + u16::from(g) * 59 + u16::from(b) * 11) / 100
}

/// Light pixels of a row and the row's background level. A pixel counts when it is much
/// lighter than the background; the text colour itself varies by rarity.
fn light_pixels(image: &image::RgbaImage, y: u32) -> (Vec<u32>, u16) {
    let width = image.width();
    let xs = width * 8 / 100..width * 92 / 100;
    let mut levels: Vec<u16> = xs.clone().map(|x| luminance(image.get_pixel(x, y).0)).collect();
    levels.sort_unstable();
    // 30th percentile: the background even when glyphs fill much of the row.
    let background = levels[levels.len() * 3 / 10];
    let pixels = xs.filter(|&x| {
        let pixel = image.get_pixel(x, y).0;
        let level = luminance(pixel);
        pixel[3] > 200 && level > 120 && level > background + 70
    }).collect();
    (pixels, background)
}

fn centred(pixels: &[u32], width: u32) -> bool {
    let (Some(left), Some(right)) = (pixels.first(), pixels.last()) else { return false };
    let width = width as f32;
    pixels.len() >= 3 && ((left + right) as f32 / 2. - width / 2.).abs() <= width * 0.05
}

fn ink_pixels(image: &image::RgbaImage, y: u32, ink: [u8; 3], tolerance: u8) -> (Vec<u32>, u16) {
    let (pixels, background) = light_pixels(image, y);
    let pixels = pixels.into_iter().filter(|&x| {
        let pixel = image.get_pixel(x, y).0;
        (0..3).all(|channel| pixel[channel].abs_diff(ink[channel]) <= tolerance)
    }).collect();
    (pixels, background)
}

/// The template darkens the art behind its text; art above the text keeps its brightness.
const DARK_BACKGROUND: u16 = 75;

/// A text row: dark background and centred pixels of the card's text colour (or, while
/// that colour is still unknown, any centred light pixels).
fn text_row(image: &image::RgbaImage, y: u32, ink: Option<[u8; 3]>) -> bool {
    let (pixels, background) = match ink {
        Some(ink) => ink_pixels(image, y, ink, 45),
        None => light_pixels(image, y),
    };
    background <= DARK_BACKGROUND && centred(&pixels, image.width())
}

/// Colour of the bottom text line, which always sits right above the type bar.
fn ink(image: &image::RgbaImage) -> Option<[u8; 3]> {
    let h = image.height() as f32;
    let (mut sum, mut count, mut seen) = ([0u32; 3], 0u32, 0);
    for y in (((h * 0.55) as u32)..((h * TEXT_BOTTOM) as u32)).rev() {
        if !text_row(image, y, None) {
            if seen > 0 {
                seen += 1;
                if seen > 4 { break }
            }
            continue;
        }
        seen = seen.max(1);
        for x in light_pixels(image, y).0 {
            let pixel = image.get_pixel(x, y).0;
            // Glyph cores only, not their anti-aliased edges.
            if luminance(pixel) > 150 {
                for (total, value) in sum.iter_mut().zip(pixel) {
                    *total += u32::from(value);
                }
                count += 1;
            }
        }
    }
    (count >= 10).then(|| sum.map(|total| (total / count) as u8))
}

/// Walks up from the type bar through rows of the card's text colour, allowing line gaps.
fn text_top(image: &image::RgbaImage, ink: [u8; 3]) -> f32 {
    let h = image.height() as f32;
    let mut top = None;
    let mut gap = 0;
    for y in (((h * 0.12) as u32)..((h * TEXT_BOTTOM) as u32)).rev() {
        if text_row(image, y, Some(ink)) {
            top = Some(y);
            gap = 0;
        } else if top.is_some() || y < (h * 0.62) as u32 {
            gap += 1;
            if gap > (h * 0.03) as u32 {
                break;
            }
        }
    }
    top.map_or(TEXT_BOTTOM, |y| y as f32 / h)
}

/// Rows above this fraction keep the Wiki card (frame top, drain and polarity badges);
/// set cards have a taller ornament.
pub fn art_cut(ratio: f32) -> f32 {
    if ratio < 0.675 { 0.14 } else { 0.10 }
}

/// Inner edges of the frame, as fractions of the width.
pub const WINDOW: (f32, f32) = (0.045, 0.955);

/// Build-time only (examples/pack_guides.rs): finds where the clean art sits in a card.
#[allow(dead_code)]
pub mod fit {
    use super::art_cut;

    /// Where the official clean art (square, from the Public Export) sits inside a Wiki card:
    /// left, top and side, as fractions of the card's width, height and width.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Placement {
        pub left: f32,
        pub top: f32,
        pub size: f32,
    }

    fn gray(image: &image::RgbaImage, width: u32) -> image::GrayImage {
        let height = (image.height() as f32 * width as f32 / image.width() as f32).round() as u32;
        image::imageops::grayscale(&image::imageops::resize(image, width, height, image::imageops::FilterType::Triangle))
    }

    /// Mean difference between the card and the art placed at `placement`, over the art band
    /// just below the cut (above any text).
    fn mismatch(card: &image::GrayImage, art: &image::GrayImage, placement: Placement, ratio: f32) -> f32 {
        let (w, h) = (card.width() as f32, card.height() as f32);
        let side = placement.size * w;
        let (mut total, mut count) = (0u32, 0u32);
        let rows = (((art_cut(ratio) + 0.02) * h) as u32)..((0.32 * h) as u32);
        for y in rows.step_by(2) {
            for x in ((0.2 * w) as u32..(0.8 * w) as u32).step_by(2) {
                let u = (x as f32 - placement.left * w) / side;
                let v = (y as f32 - placement.top * h) / side;
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    return f32::MAX;
                }
                let sample = art.get_pixel((u * art.width() as f32) as u32, (v * art.height() as f32) as u32).0[0];
                total += u32::from(card.get_pixel(x, y).0[0].abs_diff(sample));
                count += 1;
            }
        }
        total as f32 / count.max(1) as f32
    }

    /// Finds where the clean art was placed in the Wiki card: a coarse search on small copies,
    /// then a fine one around the best guess. Returns the placement and its mean difference.
    pub fn align(card: &image::RgbaImage, art: &image::RgbaImage) -> Option<(Placement, f32)> {
        let ratio = card.width() as f32 / card.height() as f32;
        let search = |card: &image::GrayImage, art: &image::GrayImage, around: Option<Placement>, step: f32| {
            let mut best: Option<(Placement, f32)> = None;
            let (sizes, lefts, tops) = match around {
                None => ((0.85, 1.12), (-0.10, 0.12), (-0.12, 0.12)),
                Some(p) => ((p.size - 0.02, p.size + 0.02), (p.left - 0.012, p.left + 0.012), (p.top - 0.012, p.top + 0.012)),
            };
            let range = |(from, to): (f32, f32), step: f32| (0..=((to - from) / step).round() as u32).map(move |i| from + i as f32 * step);
            for size in range(sizes, step * 2.) {
                for left in range(lefts, step) {
                    for top in range(tops, step) {
                        let placement = Placement { left, top, size };
                        let error = mismatch(card, art, placement, ratio);
                        if best.is_none_or(|(_, smallest)| error < smallest) {
                            best = Some((placement, error));
                        }
                    }
                }
            }
            best
        };
        let (coarse, _) = search(&gray(card, 100), &gray(art, 64), None, 0.01)?;
        search(&gray(card, card.width()), &gray(art, art.width()), Some(coarse), 0.002)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(card: &mut image::RgbaImage, y: u32, from: u32, to: u32, color: [u8; 4]) {
        for x in from..to {
            card.put_pixel(x, y, image::Rgba(color));
        }
    }

    #[test]
    fn finds_centred_text_and_ignores_bright_art() {
        let brown = image::Rgba([48, 35, 23, 255]);
        let mut card = image::RgbaImage::from_pixel(250, 364, brown);
        // Bright art that touches the text block but sits off-centre.
        for y in 60..230 {
            line(&mut card, y, 20, 90, [250, 250, 255, 255]);
        }
        for y in [236, 244, 252, 260, 268] {
            line(&mut card, y, 70, 180, [253, 235, 189, 255]);
        }
        let layout = detect(&card).unwrap();
        assert!((layout.top - 236. / 364.).abs() < 0.01, "{}", layout.top);
        assert_eq!(layout.fill, [48, 35, 23]);
        assert_eq!(layout.ink, [253, 235, 189]);
        // A centred line of another colour above the text is art, not text.
        line(&mut card, 230, 100, 150, [255, 255, 255, 255]);
        assert!((detect(&card).unwrap().top - 236. / 364.).abs() < 0.01);
    }

    #[test]
    fn stops_where_the_art_is_no_longer_darkened() {
        let mut card = image::RgbaImage::from_pixel(250, 364, image::Rgba([40, 28, 20, 255]));
        // Bright art above y = 200, with centred light streaks of the same colour as the text.
        for y in 40..200 {
            line(&mut card, y, 20, 230, [150, 140, 130, 255]);
            if y % 6 == 0 {
                line(&mut card, y, 90, 160, [253, 235, 189, 255]);
            }
        }
        for y in [204, 212, 220, 228] {
            line(&mut card, y, 80, 170, [253, 235, 189, 255]);
        }
        assert!((detect(&card).unwrap().top - 204. / 364.).abs() < 0.01);
    }

    #[test]
    fn salmon_text_of_common_cards_is_found() {
        let mut card = image::RgbaImage::from_pixel(250, 364, image::Rgba([40, 28, 20, 255]));
        for y in [230, 231, 232, 240, 241, 250, 251, 260, 261] {
            line(&mut card, y, 80, 170, [216, 160, 128, 255]);
        }
        let layout = detect(&card).unwrap();
        assert!((layout.top - 230. / 364.).abs() < 0.01, "{}", layout.top);
        assert_eq!(layout.ink, [216, 160, 128]);
    }

    #[test]
    fn finds_where_the_art_was_placed() {
        // A gradient art with a feature, pasted into a card at a known place.
        let art = image::RgbaImage::from_fn(256, 256, |x, y| {
            let spot = (x as i32 - 90).pow(2) + (y as i32 - 70).pow(2) < 900;
            image::Rgba(if spot { [250, 250, 250, 255] } else { [(x / 2) as u8, (y / 2) as u8, 90, 255] })
        });
        let mut card = image::RgbaImage::from_pixel(250, 364, image::Rgba([30, 20, 10, 255]));
        let placed = image::imageops::resize(&art, 244, 244, image::imageops::FilterType::Triangle);
        image::imageops::overlay(&mut card, &placed, 3, 10);
        let (found, error) = fit::align(&card, &art).unwrap();
        assert!((found.size - 244. / 250.).abs() < 0.01, "{found:?}");
        assert!((found.left - 3. / 250.).abs() < 0.006 && (found.top - 10. / 364.).abs() < 0.006, "{found:?}");
        assert!(error < 10., "{error}");
    }

    #[test]
    fn finds_the_drain_digits_beside_the_badge_border() {
        let mut card = image::RgbaImage::from_pixel(250, 364, image::Rgba([48, 35, 23, 255]));
        // Dark plate with a light border, then a digit "9" ending at the template edge (~0.858).
        for x in 185..245 {
            card.put_pixel(x, 16, image::Rgba([220, 220, 220, 255]));
            card.put_pixel(x, 42, image::Rgba([220, 220, 220, 255]));
            for y in 17..42 {
                card.put_pixel(x, y, image::Rgba([20, 18, 16, 255]));
            }
        }
        for y in 23..37 {
            for x in [206, 207, 212, 213] {
                card.put_pixel(x, y, image::Rgba([235, 225, 205, 255]));
            }
        }
        for x in 206..214 {
            card.put_pixel(x, 23, image::Rgba([235, 225, 205, 255]));
        }
        let badge = badge(&card).unwrap();
        let [left, right, top, bottom] = badge.number().unwrap();
        assert!((top - 23. / 364.).abs() < 0.004 && (bottom - 37. / 364.).abs() < 0.004, "{badge:?}");
        assert!((left - 206. / 250.).abs() < 0.005 && (right - 214. / 250.).abs() < 0.005, "{badge:?}");
        assert_eq!(badge.plate, [20, 18, 16]);
        // Bright art instead of a plate: no badge.
        assert!(badge_on_bright_art().is_none());
    }

    fn badge_on_bright_art() -> Option<Badge> {
        badge(&image::RgbaImage::from_pixel(250, 364, image::Rgba([200, 190, 170, 255])))
    }

    #[test]
    fn accepts_regular_and_set_cards_only() {
        let brown = image::Rgba([48, 35, 23, 255]);
        assert!(detect(&image::RgbaImage::from_pixel(252, 382, brown)).is_some());
        assert!(detect(&image::RgbaImage::from_pixel(212, 310, image::Rgba([20, 160, 170, 255]))).is_none());
        assert!(detect(&image::RgbaImage::new(300, 300)).is_none());
        assert_eq!(detect(&image::RgbaImage::from_pixel(250, 364, brown)).unwrap().top, TEXT_BOTTOM);
    }
}
