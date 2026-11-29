use crate::catalog::{Presence, Section};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, FontFamily, FontId, Mesh, Painter, Pos2, Rect, TextureHandle, TextureOptions,
    Shape, Stroke, StrokeKind, Vec2,
};

pub const BG: Color32 = Color32::from_rgba_premultiplied(2, 2, 5, 38);
pub const RAIL: Color32 = Color32::from_rgba_premultiplied(17, 10, 33, 182);
pub const LINE: Color32 = Color32::from_rgb(81, 55, 110);
pub const INK: Color32 = Color32::from_rgb(249, 237, 229);
pub const MUTED: Color32 = Color32::from_rgb(192, 172, 206);
pub const SOFT: Color32 = Color32::from_rgb(166, 138, 185);
pub const TEAL: Color32 = Color32::from_rgb(228, 187, 255);
pub const BLUE: Color32 = Color32::from_rgb(244, 189, 149);
pub const AMBER: Color32 = Color32::from_rgb(255, 201, 135);

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn pixel(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("pixel".into()))
}

pub const EMBLEM: &[u8] = include_bytes!("../assets/armor.png");

pub fn window_icon() -> Result<egui::IconData, image::ImageError> {
    let rgba = image::load_from_memory(EMBLEM)?
        .resize(128, 128, image::imageops::FilterType::Nearest)
        .into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(egui::IconData { rgba: rgba.into_raw(), width, height })
}

pub struct ThemeArt {
    scene: TextureHandle,
    emblem: TextureHandle,
}

pub fn texture(ctx: &egui::Context, key: &str, png: &[u8]) -> Result<TextureHandle, image::ImageError> {
    let image = image::load_from_memory(png)?.to_rgba8();
    let sizes = [image.width() as usize, image.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(sizes, image.as_raw());
    Ok(ctx.load_texture(key, image, TextureOptions::NEAREST))
}

impl ThemeArt {
    pub fn load(ctx: &egui::Context) -> Result<Self, image::ImageError> {
        Ok(Self {
            scene: texture(ctx, "theme_scene", include_bytes!("../assets/scene.png"))?,
            emblem: texture(ctx, "theme_emblem", EMBLEM)?,
        })
    }

    pub fn wallpaper(&self, ctx: &egui::Context) {
        let rect = ctx.content_rect();
        let ratio = self.scene.size_vec2().x / self.scene.size_vec2().y;
        let viewport_ratio = rect.width() / rect.height();
        let visible = if viewport_ratio > ratio {
            vec2(1., ratio / viewport_ratio)
        } else {
            vec2(viewport_ratio / ratio, 1.)
        };
        let uv = Rect::from_center_size(pos2(0.5, 0.5), visible);
        let painter = ctx.layer_painter(egui::LayerId::background());
        // The window surface is transparent (for the reward assistant); this keeps it opaque.
        painter.rect_filled(rect, 0, Color32::from_rgb(10, 6, 18));
        painter.image(self.scene.id(), rect, uv, Color32::WHITE);
        gradient(&painter, rect, [
            Color32::from_rgba_unmultiplied(16, 9, 30, 19),
            Color32::from_rgba_unmultiplied(16, 9, 30, 19),
            Color32::from_rgba_unmultiplied(22, 12, 37, 55),
            Color32::from_rgba_unmultiplied(22, 12, 37, 65),
        ]);
    }

    pub fn emblem(&self, painter: &Painter, rect: Rect) {
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        painter.image(self.emblem.id(), rect, uv, Color32::WHITE);
    }
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("pixelify".into(),
        egui::FontData::from_static(include_bytes!("../assets/pixelify.ttf")).into());
    let mut display = vec!["pixelify".into()];
    display.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(FontFamily::Name("pixel".into()), display);
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = RAIL;
    style.visuals.extreme_bg_color = Color32::from_rgb(31, 19, 51);
    style.visuals.override_text_color = Some(INK);
    style.visuals.selection.bg_fill = Color32::from_rgb(82, 45, 115);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, TEAL);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(40, 25, 64);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(62, 36, 87);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, TEAL);
    style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(91, 51, 126);
    style.spacing.item_spacing = vec2(9.0, 9.0);
    style.spacing.button_padding = vec2(10.0, 6.0);
    ctx.set_style(style);
}

pub fn gradient(painter: &Painter, rect: Rect, stops: [Color32; 4]) {
    let mut mesh = Mesh::default();
    for (point, color) in [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()]
        .into_iter().zip(stops)
    {
        mesh.colored_vertex(point, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

pub fn panel(p: &Painter, rect: Rect, fill: Color32, stroke: Color32, radius: u8) {
    p.rect(rect, CornerRadius::same(radius), fill, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
}

pub fn presence_color(status: Presence) -> Color32 {
    match status {
        Presence::Owned(_) => TEAL,
        Presence::Missing => MUTED,
        Presence::Unknown => AMBER,
    }
}

pub fn presence_icon(p: &Painter, at: Pos2, status: Presence, color: Color32) {
    let stroke = Stroke::new(1.2_f32, color);
    p.circle_stroke(at, 5.5, stroke);
    match status {
        Presence::Owned(_) => p.add(Shape::line([
            at + vec2(-2.5, 0.2), at + vec2(-0.5, 2.05), at + vec2(3.2, -2.0),
        ].to_vec(), stroke)),
        Presence::Missing => p.line_segment([at + vec2(-2.3, 0.0), at + vec2(2.3, 0.0)], stroke),
        Presence::Unknown => p.circle_filled(at, 1.55, color),
    };
}

/// A polyline in the icons' pixel style (unit coordinates scaled by `radius`); smooth when large.
fn pixel_line(p: &Painter, at: Pos2, radius: f32, color: Color32, points: &[(f32, f32)]) {
    let point = |x: f32, y: f32| at + vec2(x * radius, y * radius);
    if radius > 14. {
        p.add(Shape::line(points.iter().map(|&(x, y)| point(x, y)).collect(), Stroke::new((radius * 0.105).max(1.1), color)));
        return;
    }
    let unit = 1.45_f32;
    let origin = pos2(at.x.round(), at.y.round());
    for edge in points.windows(2) {
        let grid = |v: (f32, f32)| ((v.0 * radius / unit).round() as i32, (v.1 * radius / unit).round() as i32);
        let (x0, y0) = grid(edge[0]);
        let (x1, y1) = grid(edge[1]);
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for index in 0..=steps {
            let fraction = index as f32 / steps as f32;
            let x = (x0 as f32 + fraction * (x1 - x0) as f32).round();
            let y = (y0 as f32 + fraction * (y1 - y0) as f32).round();
            let cell = Rect::from_center_size(origin + vec2(x, y) * unit, Vec2::splat(unit + 0.2));
            p.rect_filled(cell, 0., color);
        }
    }
}

/// Points on a circle arc (unit coordinates), from `start` to `end` degrees, 0° pointing right.
fn arc(cx: f32, cy: f32, r: f32, start: f32, end: f32) -> Vec<(f32, f32)> {
    (0..=14).map(|step| {
        let angle = (start + (end - start) * step as f32 / 14.).to_radians();
        (cx + r * angle.cos(), cy + r * angle.sin())
    }).collect()
}

/// Fills a polygon (unit coordinates, even-odd rule) on the icons' pixel grid.
pub fn pixel_fill(p: &Painter, at: Pos2, radius: f32, color: Color32, polygon: &[(f32, f32)]) {
    let unit = 1.45_f32;
    let origin = pos2(at.x.round(), at.y.round());
    let cells = (radius / unit).ceil() as i32 + 1;
    for gy in -cells..=cells {
        for gx in -cells..=cells {
            let (x, y) = (gx as f32 * unit / radius, gy as f32 * unit / radius);
            let mut inside = false;
            for (index, &(x0, y0)) in polygon.iter().enumerate() {
                let (x1, y1) = polygon[(index + 1) % polygon.len()];
                if (y0 > y) != (y1 > y) && x < x0 + (y - y0) / (y1 - y0) * (x1 - x0) {
                    inside = !inside;
                }
            }
            if inside {
                p.rect_filled(Rect::from_center_size(origin + vec2(gx as f32, gy as f32) * unit, Vec2::splat(unit + 0.2)), 0., color);
            }
        }
    }
}

/// Icon of a mod category: the game's mod-screen icons redrawn as pixel silhouettes, in the
/// section icons' style. `back` is the button colour, used to cut details out of a silhouette.
pub fn mod_glyph(p: &Painter, at: Pos2, radius: f32, category: crate::mod_filter::Category, color: Color32, back: Color32) {
    use crate::mod_filter::Category;
    let line = |points: &[(f32, f32)]| pixel_line(p, at, radius, color, points);
    let cut = |points: &[(f32, f32)]| pixel_line(p, at, radius, back, points);
    let fill = |points: &[(f32, f32)]| pixel_fill(p, at, radius, color, points);
    let ring = |cx: f32, cy: f32, outer: f32, inner: f32, start: f32, end: f32| {
        let mut shape = arc(cx, cy, outer, start, end);
        shape.extend(arc(cx, cy, inner, end, start));
        fill(&shape);
    };
    match category {
        Category::All => {
            let loop_points: Vec<(f32, f32)> = (0..=36).map(|step| {
                let t = step as f32 / 36. * std::f32::consts::TAU;
                let d = 1. + t.sin().powi(2);
                (0.92 * t.cos() / d, 1.3 * t.sin() * t.cos() / d)
            }).collect();
            line(&loop_points);
        }
        Category::Warframe => {
            // Helmet in profile: crest sweeping up and back, face down to a point.
            fill(&[(-0.9, -0.28), (-0.1, -0.2), (0.32, -0.88), (0.86, -0.6), (0.78, 0.12), (0.2, 0.86), (-0.08, 0.5), (-0.9, -0.28)]);
            cut(&[(0.3, -0.72), (0.18, 0.28)]);
            cut(&[(-0.62, -0.18), (-0.1, 0.08)]);
        }
        Category::Aura => {
            ring(0., 0.25, 0.92, 0.72, 165., 375.);
            ring(0., 0.25, 0.55, 0.36, 170., 370.);
            fill(&[(-0.48, 0.9), (0., 0.3), (0.48, 0.9)]);
        }
        Category::Exilus => {
            fill(&[(-0.5, 0.9), (0., 0.22), (0.5, 0.9)]);
            for (x, top, bottom) in [(0., -0.95, -0.1), (-0.3, -0.75, 0.15), (0.3, -0.75, 0.15), (-0.58, -0.4, 0.55), (0.58, -0.4, 0.55), (-0.85, -0.05, 0.9), (0.85, -0.05, 0.9)] {
                line(&[(x, top), (x, bottom)]);
            }
        }
        Category::Primary => {
            // Rifle, diagonal, stock at the bottom left, grip and magazine below.
            fill(&[(-0.92, 0.62), (0.5, -0.82), (0.66, -0.95), (0.92, -0.7), (0.78, -0.55), (-0.62, 0.92)]);
            line(&[(-0.05, 0.25), (0.05, 0.62)]);
            line(&[(0.18, -0.1), (0.38, 0.2)]);
        }
        Category::Secondary => {
            // Pistol, barrel up and to the right, grip down.
            fill(&[(-0.4, -0.05), (0.42, -0.9), (0.85, -0.5), (0.12, 0.2), (-0.05, 0.9), (-0.6, 0.7), (-0.4, -0.05)]);
            cut(&arc(0.05, 0.2, 0.14, 0., 360.));
        }
        Category::Melee => {
            // Crescent blade with a sword across it.
            let mut crescent = arc(0.0, 0.0, 0.9, -150., 150.);
            crescent.extend(arc(-0.28, 0.0, 0.7, 140., -140.));
            fill(&crescent);
            line(&[(-0.85, -0.82), (0.6, 0.9)]);
            line(&[(-0.68, -0.3), (-0.3, -0.68)]);
        }
        Category::Stance => {
            // Gusts of wind with a curl.
            fill(&[(-0.92, 0.78), (-0.2, 0.35), (0.45, -0.1), (0.9, -0.82), (0.62, -0.08), (-0.1, 0.55)]);
            fill(&[(-0.62, 0.95), (0.15, 0.68), (0.8, 0.22), (0.25, 0.8)]);
            line(&[(-0.18, -0.05), (-0.12, -0.6), (0.3, -0.82), (0.5, -0.5)]);
        }
        Category::Parazon => {
            // Chevrons between two brackets.
            fill(&[(-0.4, -0.78), (-0.92, 0.), (-0.4, 0.78), (-0.25, 0.55), (-0.62, 0.), (-0.25, -0.55)]);
            fill(&[(0.4, -0.78), (0.92, 0.), (0.4, 0.78), (0.25, 0.55), (0.62, 0.), (0.25, -0.55)]);
            fill(&[(-0.4, 0.12), (0., -0.5), (0.4, 0.12), (0., -0.2)]);
            fill(&[(-0.4, 0.58), (0., -0.04), (0.4, 0.58), (0., 0.26)]);
        }
        Category::ArchMelee => {
            // Two raised hands above a long blade.
            fill(&[(-0.9, 0.42), (-0.78, -0.6), (-0.42, -0.42), (-0.2, 0.42)]);
            fill(&[(0.9, 0.42), (0.78, -0.6), (0.42, -0.42), (0.2, 0.42)]);
            line(&[(0., -0.9), (0., -0.1)]);
            line(&[(-0.85, 0.72), (0.92, 0.72)]);
            line(&[(0.58, 0.52), (0.58, 0.92)]);
        }
        Category::ArchGun => {
            // Figure bracing a heavy gun.
            fill(&[(-0.9, 0.42), (0.3, -0.78), (0.75, -0.35), (-0.45, 0.88)]);
            line(&[(0.3, -0.78), (0.6, -0.95)]);
            fill(&arc(-0.5, -0.55, 0.24, 0., 360.));
            line(&[(-0.4, -0.3), (-0.1, 0.1)]);
        }
        Category::Archwing => {
            // Flying figure with straight wings.
            fill(&arc(0., -0.7, 0.2, 0., 360.));
            fill(&[(0., -0.45), (0.25, 0.1), (0., 0.92), (-0.25, 0.1)]);
            line(&[(-0.88, -0.25), (0.88, -0.25)]);
            fill(&[(-0.95, -0.55), (-0.7, -0.55), (-0.7, 0.05), (-0.95, 0.05)]);
            fill(&[(0.95, -0.55), (0.7, -0.55), (0.7, 0.05), (0.95, 0.05)]);
        }
        Category::Necramech => {
            // Mech frame: blades at the corners around a core.
            for (sx, sy) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
                fill(&[(0.92 * sx, 0.92 * sy), (0.3 * sx, 0.55 * sy), (0.55 * sx, 0.3 * sy)]);
            }
            fill(&[(-0.92, -0.4), (-0.62, -0.4), (-0.62, 0.4), (-0.92, 0.4)]);
            fill(&[(0.92, -0.4), (0.62, -0.4), (0.62, 0.4), (0.92, 0.4)]);
            ring(0., 0., 0.34, 0.16, 0., 360.);
        }
        Category::Companion => {
            // Fox-like beast head with pointed ears.
            fill(&[(-0.95, -0.55), (-0.35, -0.22), (0., -0.42), (0.35, -0.22), (0.95, -0.55), (0.5, 0.22), (0., 0.82), (-0.5, 0.22)]);
            cut(&[(-0.35, 0.02), (-0.2, 0.08)]);
            cut(&[(0.35, 0.02), (0.2, 0.08)]);
        }
        Category::Railjack => {
            // Ship from above: swept wings and a central spine.
            fill(&[(0., -0.95), (0.25, -0.05), (0.95, 0.3), (0.3, 0.42), (0., 0.92), (-0.3, 0.42), (-0.95, 0.3), (-0.25, -0.05)]);
            cut(&[(0., -0.4), (0., 0.45)]);
        }
        Category::KDrive => {
            fill(&[(-0.95, -0.2), (-0.72, 0.18), (0.72, 0.18), (0.95, -0.2), (0.7, -0.02), (-0.7, -0.02)]);
            fill(&arc(-0.45, 0.55, 0.2, 0., 360.));
            fill(&arc(0.45, 0.55, 0.2, 0., 360.));
        }
        Category::Riven => {
            // Shield-shaped shard with an inner facet.
            line(&[(0., -0.92), (0.65, -0.25), (0.42, 0.38), (0., 0.92), (-0.42, 0.38), (-0.65, -0.25), (0., -0.92)]);
            fill(&[(0., -0.45), (0.28, 0.05), (0., 0.55), (-0.28, 0.05)]);
        }
        Category::Other => {
            // Open book.
            fill(&[(-0.08, -0.5), (-0.9, -0.82), (-0.9, 0.58), (-0.08, 0.9)]);
            fill(&[(0.08, -0.5), (0.9, -0.82), (0.9, 0.58), (0.08, 0.9)]);
            cut(&[(-0.65, -0.35), (-0.3, -0.22)]);
            cut(&[(-0.65, 0.05), (-0.3, 0.18)]);
            cut(&[(0.65, -0.35), (0.3, -0.22)]);
            cut(&[(0.65, 0.05), (0.3, 0.18)]);
        }
        Category::Duplicates => {
            // Two stacked cards.
            fill(&[(-0.78, -0.88), (0.2, -0.88), (0.2, -0.45), (-0.3, -0.45), (-0.3, 0.5), (-0.78, 0.5)]);
            fill(&[(-0.18, -0.32), (0.78, -0.32), (0.78, 0.92), (-0.18, 0.92)]);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Currency {
    Credits,
    Platinum,
    Endo,
    Ducats,
}

/// Pixel icons for the balances in the top bar, in each currency's own colour.
pub fn currency_glyph(p: &Painter, at: Pos2, radius: f32, currency: Currency) {
    let fill = |color: Color32, points: &[(f32, f32)]| pixel_fill(p, at, radius, color, points);
    let line = |color: Color32, points: &[(f32, f32)]| pixel_line(p, at, radius, color, points);
    match currency {
        Currency::Credits => {
            // Stacked silver-blue chips.
            let blue = Color32::from_rgb(150, 196, 230);
            fill(blue, &[(-0.9, -0.2), (0.3, -0.9), (0.9, -0.5), (-0.3, 0.2)]);
            fill(blue, &[(-0.9, 0.35), (0.3, -0.35), (0.9, 0.05), (-0.3, 0.75)]);
        }
        Currency::Platinum => {
            // Faceted crystal.
            let silver = Color32::from_rgb(214, 222, 236);
            fill(silver, &[(0., -0.95), (0.8, -0.25), (0.45, 0.9), (-0.45, 0.9), (-0.8, -0.25)]);
            line(Color32::from_rgb(120, 132, 156), &[(-0.8, -0.25), (0., 0.05), (0.8, -0.25)]);
            line(Color32::from_rgb(120, 132, 156), &[(0., 0.05), (0., 0.9)]);
        }
        Currency::Endo => {
            // Gold ring around a silver core.
            p.circle_stroke(at, radius * 0.8, Stroke::new(radius * 0.28, Color32::from_rgb(214, 170, 72)));
            p.circle_filled(at, radius * 0.35, Color32::from_rgb(208, 214, 226));
        }
        Currency::Ducats => {
            let gold = Color32::from_rgb(232, 188, 80);
            fill(gold, &[(0., -0.95), (0.85, -0.45), (0.85, 0.45), (0., 0.95), (-0.85, 0.45), (-0.85, -0.45)]);
            line(Color32::from_rgb(150, 110, 34), &[(0., -0.45), (0.4, 0.), (0., 0.45), (-0.4, 0.), (0., -0.45)]);
        }
    }
}

pub fn glyph(p: &Painter, at: Pos2, radius: f32, section: Section, color: Color32) {
    let point = |x: f32, y: f32| at + vec2(x * radius, y * radius);
    let stroke = Stroke::new((radius * 0.105).max(1.1), color);
    let line = |points: &[(f32, f32)]| pixel_line(p, at, radius, color, points);
    match section {
        Section::All => {
            for (x, y) in [(-0.42, -0.42), (0.42, -0.42), (-0.42, 0.42), (0.42, 0.42)] {
                p.rect_stroke(Rect::from_center_size(point(x, y), vec2(radius, radius) * 0.57), 1, stroke, StrokeKind::Inside);
            }
        }
        Section::Frames => {
            line(&[(-0.77, -0.52), (-0.57, 0.25), (0.0, 0.83), (0.57, 0.25), (0.77, -0.52), (0.32, -0.31), (0., -0.76), (-0.32, -0.31), (-0.77, -0.52)]);
            line(&[(-0.48, 0.1), (-0.15, 0.2)]);
            line(&[(0.48, 0.1), (0.15, 0.2)]);
        }
        Section::Primary | Section::Secondary => {
            line(&[(-0.8, 0.36), (-0.31, -0.23), (0.78, -0.23), (0.78, -0.04), (0.19, -0.04), (-0.02, 0.41), (-0.33, 0.4), (-0.16, 0.03), (-0.65, 0.4), (-0.8, 0.36)]);
            if section == Section::Primary {
                line(&[(0.19, -0.23), (0.35, -0.47), (0.59, -0.47)]);
            }
        }
        Section::Melee => {
            line(&[(-0.67, 0.67), (0.60, -0.60), (0.78, -0.78), (0.30, -0.67), (-0.29, 0.08)]);
            line(&[(-0.54, -0.02), (-0.10, 0.42)]);
        }
        Section::Companions => {
            p.circle_stroke(at, radius * 0.48, stroke);
            line(&[(-0.76, 0.0), (-0.68, -0.63), (-0.26, -0.76)]);
            line(&[(0.76, 0.0), (0.68, -0.63), (0.26, -0.76)]);
            p.circle_filled(at, radius * 0.17, color);
        }
        Section::Archwing => {
            line(&[(0.0, 0.59), (-0.19, 0.23), (-0.84, -0.56), (-0.34, -0.40), (0., -0.04), (0.34, -0.40), (0.84, -0.56), (0.19, 0.23), (0.0, 0.59)]);
        }
        Section::Vehicles => {
            line(&[(-0.79,0.27),(-0.46,-0.45),(0.25,-0.45),(0.79,0.27),(-0.79,0.27)]);
            p.circle_stroke(point(-0.50,0.49), radius * 0.19, stroke);
            p.circle_stroke(point(0.50,0.49), radius * 0.19, stroke);
        }
        Section::Amps => {
            line(&[(-0.79,0.0),(-0.38,0.),(-0.10,-0.65),(0.17,0.62),(0.43,0.),(0.79,0.)]);
        }
        Section::Relics => {
            line(&[(0., -0.85), (0.68, -0.42), (0.65, 0.43), (0., 0.85), (-0.65, 0.43), (-0.68, -0.42), (0., -0.85)]);
            p.circle_stroke(at, radius * 0.33, stroke);
        }
        Section::Mods => {
            line(&[(-0.55,-0.73), (0.55,-0.73), (0.55,0.55), (0.30,0.76), (-0.55,0.76),(-0.55,-0.73)]);
            line(&[(-0.20,0.27),(0.23,0.27),(-0.10,-0.21),(0.23,-0.21)]);
        }
        Section::Arcanes => {
            line(&[(0., -0.91),(0.65,0.),(0.,0.91),(-0.65,0.),(0.,-0.91)]);
            line(&[(-0.65,0.),(0.65,0.)]);
            p.circle_filled(at, radius * 0.18, color);
        }
        Section::Blueprints => {
            line(&[(-0.65,-0.67),(0.40,-0.67),(0.65,-0.41),(0.65,0.66),(-0.65,0.66),(-0.65,-0.67)]);
            line(&[(-0.35,-0.22),(0.32,-0.22)]);
            line(&[(-0.35,0.16),(0.22,0.16)]);
        }
        Section::Resources => {
            line(&[(-0.74,-0.35),(0.,-0.78),(0.74,-0.35),(0.74,0.48),(0.,0.85),(-0.74,0.48),(-0.74,-0.35),(0.,0.04),(0.74,-0.35)]);
            line(&[(0.,0.04),(0.,0.85)]);
        }
        Section::Gear => {
            for step in 0..8 {
                let a = step as f32 * std::f32::consts::FRAC_PI_4;
                line(&[(a.cos()*0.65,a.sin()*0.65),(a.cos()*0.90,a.sin()*0.90)]);
            }
            p.circle_stroke(at, radius * 0.57, stroke);
            p.circle_stroke(at, radius * 0.23, stroke);
        }
        Section::Cosmetics => {
            line(&[(0.,-0.85),(0.18,-0.18),(0.86,0.),(0.18,0.18),(0.,0.85),(-0.18,0.18),(-0.86,0.),(-0.18,-0.18),(0.,-0.85)]);
        }
        Section::Railjack => {
            line(&[(0.,-0.89),(0.82,0.61),(0.20,0.41),(0.,0.76),(-0.20,0.41),(-0.82,0.61),(0.,-0.89)]);
            line(&[(-0.32,0.36),(0.,-0.18),(0.32,0.36)]);
        }
        Section::Other => {
            p.circle_stroke(at, radius * 0.66, stroke);
            for x in [-0.34, 0.0, 0.34] {
                p.circle_filled(point(x, 0.0), radius * 0.095, color);
            }
        }
    }
}
