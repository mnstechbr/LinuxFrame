//! Combo reminder for the Warframes whose abilities combine keys (Dante's verses, Lavos' elements):
//! a small click-through card over the game, following the number keys as they are pressed.
//!
//! Which Warframe: the one EE.log shows on the player's own avatar in the orbiter or the Arsenal.
//! Keys: XInput2 raw events, which the X server sends while the game (an X client under XWayland)
//! has the focus, with no delay.

use crate::{design, locale::Language};
use eframe::egui::{self, pos2, vec2, Color32, Context, Rect, Stroke, ViewportBuilder, ViewportId};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TITLE: &str = "LinuxFrame combos";
/// How long Lavos holds a key to imbue its element (a shorter press is a cast).
const HOLD: Duration = Duration::from_millis(300);
/// X keycodes of the number row 1–4 (evdev + 8), the same on every keyboard layout.
#[cfg(unix)]
const KEYS: [u8; 4] = [10, 11, 12, 13];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Keys in order (Dante: two verses, then the Final Verse).
    Sequence,
    /// Keys held, in any order (Lavos: two elements in the vial).
    Hold,
    /// A reminder of what each key does; the game's state (form, arrow) is not tracked since the
    /// app cannot know where it starts.
    Info,
}

pub struct Frame {
    /// Folder of the Warframe under /Lotus/Powersuits/ (EE.log and inventory paths).
    pub folder: &'static str,
    name: &'static str,
    kind: Kind,
    rows: &'static [(&'static str, &'static str, &'static str)],
}

pub const FRAMES: &[Frame] = &[
    Frame { folder: "Pagemaster", name: "DANTE", kind: Kind::Sequence, rows: &[
        ("334", "overguard e vida", "overguard and health"),
        ("224", "explode o dano contínuo", "bursts damage over time"),
        ("324", "Noctua nos aliados", "Noctua on allies"),
        ("234", "inimigos vulneráveis", "enemies vulnerable"),
    ] },
    Frame { folder: "Alchemist", name: "LAVOS", kind: Kind::Hold, rows: &[
        ("24", "Blast · derruba", "Blast · knockdown"),
        ("13", "Corrosive · tira armadura", "Corrosive · strips armor"),
        ("14", "Gas · nuvem tóxica", "Gas · toxic cloud"),
        ("23", "Magnetic · drena escudo", "Magnetic · drains shields"),
        ("34", "Radiation · confunde", "Radiation · confuses"),
        ("12", "Viral · mais dano na vida", "Viral · more health damage"),
    ] },
    Frame { folder: "YinYang", name: "EQUINOX", kind: Kind::Info, rows: &[
        ("1", "troca Dia / Noite", "switches Day / Night"),
        ("2", "Noite dorme · Dia enfurece", "Night sleep · Day rage"),
        ("3", "Noite protege · Dia fortalece", "Night shields · Day empowers"),
        ("4", "Noite cura · Dia mutila", "Night heals · Day maims"),
    ] },
    Frame { folder: "Ranger", name: "IVARA", kind: Kind::Info, rows: &[
        ("1", "toque atira · segurar troca", "tap shoots · hold cycles"),
        ("1", "Nuvem · Corda · Ruído · Sono", "Cloak · Dashwire · Noise · Sleep"),
        ("3", "Espreita: invisível, rouba", "Prowl: invisible, steals"),
    ] },
    Frame { folder: "Wisp", name: "WISP", kind: Kind::Info, rows: &[
        ("1", "segurar troca o reservatório", "hold cycles the reservoir"),
        ("1", "Vida · Pressa · Choque", "Vitality · Haste · Shock"),
        ("3", "Breach Surge: cega e cria cópias", "Breach Surge: blinds, spawns copies"),
    ] },
];

#[cfg(test)]
fn frame_of(path: &str) -> Option<&'static Frame> {
    let folder = path.strip_prefix("/Lotus/Powersuits/")?.split('/').next()?;
    FRAMES.iter().find(|frame| frame.folder == folder)
}

/// EE.log: the game dressed the player's own avatar in the orbiter or the Arsenal (squadmates in a
/// mission are `TennoAvatar…`, the end-of-mission diorama `TennoDioramaAvatar…`). `Some(None)` is a
/// Warframe without combos. Passive loads are no sign: the game loads them once per run, and for
/// squadmates and skins too.
pub fn loaded_in_log(line: &str) -> Option<Option<&'static Frame>> {
    let (avatar, controller) = line.split(" Game [Info]: ").nth(1)?.split_once(" - changing anim controller to ")?;
    if !["TennoShipAvatar", "TennoShipDisplayAvatar", "TennoAvatarArsenal"].iter().any(|own| avatar.strip_prefix(own).is_some_and(|id| id.bytes().all(|b| b.is_ascii_digit()))) {
        return None;
    }
    Some(FRAMES.iter().find(|frame| controller.starts_with(frame.folder)))
}

/// The player's Warframe last seen in EE.log in this run of the game (`None` before one loads or after the
/// game closes), so the card never shows in the launcher, the login screen or another Warframe.
static SEEN_IN_LOG: Mutex<Option<&'static Frame>> = Mutex::new(None);

pub fn seen_in_log(frame: Option<&'static Frame>) {
    *lock(&SEEN_IN_LOG) = frame;
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
    Larger,
}

impl Size {
    pub const ALL: [Self; 4] = [Self::Small, Self::Medium, Self::Large, Self::Larger];

    fn scale(self) -> f32 {
        match self {
            Self::Small => 0.8,
            Self::Medium => 1.,
            Self::Large => 1.25,
            Self::Larger => 1.5,
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Small => lang.text("Pequeno", "Small"),
            Self::Medium => lang.text("Médio (padrão)", "Medium (default)"),
            Self::Large => lang.text("Grande", "Large"),
            Self::Larger => lang.text("Muito grande", "Larger"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Place {
    TopLeft,
    Left,
    BottomLeft,
    TopRight,
    #[default]
    Right,
    BottomRight,
}

impl Place {
    pub const ALL: [Self; 6] = [Self::TopLeft, Self::Left, Self::BottomLeft, Self::TopRight, Self::Right, Self::BottomRight];

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Self::TopLeft => lang.text("Esquerda, em cima", "Left, top"),
            Self::Left => lang.text("Esquerda, no meio", "Left, middle"),
            Self::BottomLeft => lang.text("Esquerda, embaixo", "Left, bottom"),
            Self::TopRight => lang.text("Direita, em cima", "Right, top"),
            Self::Right => lang.text("Direita, no meio (padrão)", "Right, middle (default)"),
            Self::BottomRight => lang.text("Direita, embaixo", "Right, bottom"),
        }
    }

    /// Top-left corner of a card of `size` in a game window of `width` × `height`.
    fn corner(self, width: f32, height: f32, size: egui::Vec2, margin: f32) -> egui::Pos2 {
        let left = matches!(self, Self::TopLeft | Self::Left | Self::BottomLeft);
        let x = if left { margin } else { width - margin - size.x };
        // Clear of the game's own corners: squad and mission info on top, abilities at the bottom.
        let y = match self {
            Self::TopLeft | Self::TopRight => height * 0.2,
            Self::Left | Self::Right => height * 0.59,
            Self::BottomLeft | Self::BottomRight => height * 0.78 - size.y,
        };
        pos2(x, y)
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub enabled: bool,
    pub size: Size,
    pub place: Place,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { enabled: true, size: Size::default(), place: Place::default() }
    }
}

/// Keys pressed so far toward a combo of the current Warframe.
#[derive(Default)]
struct Keys {
    kind: Option<Kind>,
    pressed: Vec<u8>,
    down: [Option<Instant>; 4],
}

impl Keys {
    fn press(&mut self, key: u8) {
        self.down[usize::from(key - 1)] = Some(Instant::now());
        if self.kind == Some(Kind::Sequence) {
            match key {
                // The Final Verse spends both pages.
                4 => self.pressed.clear(),
                2 | 3 => {
                    self.pressed.push(key);
                    // A third verse replaces the oldest page.
                    if self.pressed.len() > 2 {
                        self.pressed.remove(0);
                    }
                }
                _ => {}
            }
        }
    }

    fn release(&mut self, key: u8) {
        let Some(at) = self.down[usize::from(key - 1)].take() else { return };
        if self.kind != Some(Kind::Hold) {
            return;
        }
        if at.elapsed() < HOLD {
            // A cast carries the vial's elements away.
            self.pressed.clear();
        } else if !self.pressed.contains(&key) {
            self.pressed.push(key);
            if self.pressed.len() > 2 {
                self.pressed.remove(0);
            }
        }
    }
}

/// Where the game window is while it has the focus (root x, y, width, height).
type Focus = Option<[i32; 4]>;

pub struct Combos {
    pub prefs: Prefs,
    keys: Arc<Mutex<Keys>>,
    focus: Arc<Mutex<Focus>>,
    started: bool,
    test: Option<&'static Frame>,
    /// Card on screen last frame, for the diagnostics log.
    logged: Option<&'static str>,
}

impl Combos {
    pub fn new(prefs: Prefs) -> Self {
        // Test hook: LINUXFRAME_COMBOS=Pagemaster shows that card over the whole screen.
        let test = std::env::var("LINUXFRAME_COMBOS").ok().and_then(|folder| FRAMES.iter().find(|frame| frame.folder == folder));
        Self { prefs, keys: Arc::default(), focus: Arc::default(), started: false, test, logged: None }
    }

    fn start(&mut self, ctx: &Context) {
        self.started = true;
        let (keys, repaint) = (self.keys.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("teclas-combos".into()).spawn(move || {
            if let Err(error) = follow_keys(&keys, &repaint) {
                crate::diag::event("combos", serde_json::json!({ "msg": format!("teclado: {error}") }));
            }
        });
        let (focus, repaint, test) = (self.focus.clone(), ctx.clone(), self.test.is_some());
        let _ = std::thread::Builder::new().name("foco-do-jogo".into()).spawn(move || {
            if let Err(error) = follow_focus(&focus, &repaint, test) {
                crate::diag::event("combos", serde_json::json!({ "msg": format!("foco: {error}") }));
            }
        });
        let repaint = ctx.clone();
        let _ = std::thread::Builder::new().name("combos-acima".into()).spawn(move || loop {
            // Unmanaged, like the reward strip: above the focused game and out of the taskbar.
            let changed = matches!(crate::reward_screen::float_above(TITLE), Ok(true));
            if changed {
                repaint.request_repaint();
            }
            // Right after a change the window manager may still take it back: look again soon.
            std::thread::sleep(if changed { Duration::from_millis(300) } else { Duration::from_secs(5) });
        });
    }

    pub fn show(&mut self, ctx: &Context, lang: Language) {
        if !self.prefs.enabled {
            return;
        }
        let frame = self.test.or(*lock(&SEEN_IN_LOG));
        // Nothing to do until a Warframe with combos shows up.
        if frame.is_none() && !self.started {
            return;
        }
        if !self.started {
            self.start(ctx);
        }
        let kind = frame.map(|frame| frame.kind);
        let pressed = {
            let mut keys = lock(&self.keys);
            if keys.kind != kind {
                *keys = Keys { kind, ..Keys::default() };
            }
            keys.pressed.clone()
        };
        let native = ctx.native_pixels_per_point().unwrap_or(1.);
        let shown = frame.zip(*lock(&self.focus)).map(|(frame, [x, y, width, height])| {
            let k = self.prefs.size.scale() * height as f32 / 1080. / native;
            let size = card_size(ctx, frame, lang, k);
            let corner = self.prefs.place.corner(width as f32 / native, height as f32 / native, size, 20. * k);
            (frame, pos2(x as f32 / native, y as f32 / native) + corner.to_vec2(), size, k)
        });
        let on_screen = shown.map(|(frame, ..)| frame.folder);
        if on_screen != self.logged {
            crate::diag::event("combos", serde_json::json!({ "card": on_screen }));
            self.logged = on_screen;
        }
        let (position, size) = shown.map_or((pos2(-10_000., -10_000.), vec2(16., 16.)), |(_, position, size, _)| (position, size));
        let builder = ViewportBuilder::default().with_title(TITLE).with_app_id("local.LinuxFrame")
            .with_decorations(false).with_transparent(true).with_always_on_top().with_mouse_passthrough(true)
            .with_taskbar(false).with_active(false).with_resizable(false)
            .with_window_type(egui::X11WindowType::Normal)
            .with_position(position).with_inner_size(size);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("combos"), builder, |ctx, _| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                if let Some((frame, _, _, k)) = shown {
                    card(ui.painter(), ui.max_rect().min, frame, &pressed, lang, k);
                }
            });
        });
    }
}

/// Card layout at scale 1 (a 1080p game, medium size).
const PAD: f32 = 8.;
const ROW: f32 = 19.;
const CAP: f32 = 15.;
const TOP: f32 = 24.;
const EFFECT_X: f32 = 66.;

fn effect(frame: &Frame, row: usize, lang: Language) -> &'static str {
    let (_, pt, en) = frame.rows[row];
    lang.text(pt, en)
}

fn card_size(ctx: &Context, frame: &Frame, lang: Language, k: f32) -> egui::Vec2 {
    let widest = ctx.fonts_mut(|fonts| (0..frame.rows.len())
        .map(|row| fonts.layout_no_wrap(effect(frame, row, lang).to_owned(), design::pixel(12. * k), Color32::WHITE).size().x)
        .fold(0., f32::max));
    vec2(EFFECT_X * k + widest + PAD * k, (TOP + frame.rows.len() as f32 * ROW + 6.) * k).ceil()
}

fn card(painter: &egui::Painter, origin: egui::Pos2, frame: &Frame, pressed: &[u8], lang: Language, k: f32) {
    let dim = Color32::from_rgb(120, 104, 135);
    let rect = Rect::from_min_size(origin, painter.clip_rect().size());
    painter.rect_filled(rect, 6. * k, Color32::from_rgba_unmultiplied(17, 10, 33, 150));
    painter.rect_stroke(rect, 6. * k, Stroke::new(1_f32, Color32::from_rgba_unmultiplied(81, 55, 110, 160)), egui::StrokeKind::Inside);
    painter.text(origin + vec2(PAD, 6.) * k, egui::Align2::LEFT_TOP, format!("{} {}", frame.name, if frame.kind == Kind::Info { lang.text("TECLAS", "KEYS") } else { "COMBOS" }), design::pixel(12. * k), design::TEAL);
    for (index, (keys, ..)) in frame.rows.iter().enumerate() {
        let keys: Vec<u8> = keys.bytes().map(|byte| byte - b'0').collect();
        let matches = match frame.kind {
            Kind::Sequence => keys.starts_with(pressed),
            Kind::Hold => pressed.iter().all(|key| keys.contains(key)),
            Kind::Info => true,
        };
        let faded = !pressed.is_empty() && !matches;
        let top = origin.y + (TOP + index as f32 * ROW) * k;
        let mut x = origin.x + PAD * k;
        for (position, key) in keys.iter().enumerate() {
            if frame.kind == Kind::Hold && position > 0 {
                painter.text(pos2(x + 3. * k, top + CAP * k / 2.), egui::Align2::CENTER_CENTER, "+", design::pixel(11. * k), design::SOFT);
                x += 8. * k;
            }
            let done = matches && match frame.kind {
                Kind::Sequence => position < pressed.len(),
                Kind::Hold => pressed.contains(key),
                Kind::Info => false,
            };
            let next = matches && !pressed.is_empty() && !done && frame.kind != Kind::Info && (frame.kind == Kind::Hold || position == pressed.len());
            let cap = Rect::from_min_size(pos2(x, top), vec2(CAP, CAP) * k);
            let fill = if done { Color32::from_rgba_unmultiplied(82, 45, 115, 230) } else { Color32::from_rgba_unmultiplied(40, 25, 64, 200) };
            painter.rect_filled(cap, 3. * k, fill);
            painter.rect_stroke(cap, 3. * k, Stroke::new(1_f32, if next { design::AMBER } else { design::LINE }), egui::StrokeKind::Inside);
            let color = if faded { dim } else if next { design::AMBER } else if done { design::TEAL } else { design::INK };
            painter.text(cap.center(), egui::Align2::CENTER_CENTER, key.to_string(), design::pixel(12. * k), color);
            x += (CAP + 3.) * k;
        }
        painter.text(pos2(origin.x + EFFECT_X * k, top + CAP * k / 2.), egui::Align2::LEFT_CENTER, effect(frame, index, lang),
            design::pixel(12. * k), if faded { dim } else { design::MUTED });
    }
}

/// Number keys 1–4, polled (no hook needed, and the game never sees the app).
#[cfg(windows)]
fn follow_keys(keys: &Mutex<Keys>, ctx: &Context) -> Result<(), Box<dyn std::error::Error>> {
    let mut down = [false; 4];
    loop {
        let mut changed = false;
        for (index, was) in down.iter_mut().enumerate() {
            let key = index as u8 + 1;
            let now = crate::win::digit_down(key);
            if now != *was {
                *was = now;
                if now { lock(keys).press(key) } else { lock(keys).release(key) }
                changed = true;
            }
        }
        if changed {
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(windows)]
fn follow_focus(focus: &Mutex<Focus>, ctx: &Context, test: bool) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let found = if test { Some([0, 0, 1920, 1080]) } else { crate::win::focused_game() };
        if std::mem::replace(&mut *lock(focus), found) != found {
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

/// Number keys 1–4 from XInput2 raw events (no autorepeat), for as long as the app runs.
#[cfg(unix)]
fn follow_keys(keys: &Mutex<Keys>, ctx: &Context) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::{connection::Connection, protocol::{xinput::{self, ConnectionExt}, Event}};
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    connection.xinput_xi_query_version(2, 2)?.reply()?;
    let mask = xinput::XIEventMask::RAW_KEY_PRESS | xinput::XIEventMask::RAW_KEY_RELEASE;
    connection.xinput_xi_select_events(root, &[xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![mask] }])?.check()?;
    let key = |code: u32| KEYS.iter().position(|&known| u32::from(known) == code).map(|index| index as u8 + 1);
    loop {
        let changed = match connection.wait_for_event()? {
            Event::XinputRawKeyPress(event) => key(event.detail).map(|key| lock(keys).press(key)).is_some(),
            Event::XinputRawKeyRelease(event) => key(event.detail).map(|key| lock(keys).release(key)).is_some(),
            _ => false,
        };
        if changed {
            ctx.request_repaint();
        }
    }
}

/// The game window while it has the focus; checked a few times a second.
#[cfg(unix)]
fn follow_focus(focus: &Mutex<Focus>, ctx: &Context, test: bool) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::{connection::Connection, protocol::xproto::{AtomEnum, ConnectionExt}};
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let active = connection.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
    loop {
        let found = if test {
            let screen = &connection.setup().roots[screen];
            Some([0, 0, i32::from(screen.width_in_pixels), i32::from(screen.height_in_pixels)])
        } else {
            let window = connection.get_property(false, root, active, AtomEnum::WINDOW, 0, 1)?.reply()?.value32().and_then(|mut ids| ids.next()).unwrap_or(0);
            let class = connection.get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)?.reply()
                .map(|reply| String::from_utf8_lossy(&reply.value).to_lowercase()).unwrap_or_default();
            if window != 0 && (class.contains("warframe") || class.contains("steam_app_230410")) {
                let geometry = connection.get_geometry(window)?.reply()?;
                let origin = connection.translate_coordinates(window, root, 0, 0)?.reply()?;
                Some([i32::from(origin.dst_x), i32::from(origin.dst_y), i32::from(geometry.width), i32::from(geometry.height)])
            } else {
                None
            }
        };
        let changed = std::mem::replace(&mut *lock(focus), found) != found;
        if changed {
            ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dante_pages_and_lavos_vial() {
        let mut keys = Keys { kind: Some(Kind::Sequence), ..Keys::default() };
        for key in [3, 2, 2] {
            keys.press(key);
            keys.release(key);
        }
        assert_eq!(keys.pressed, [2, 2]);
        keys.press(4);
        assert!(keys.pressed.is_empty());

        let mut keys = Keys { kind: Some(Kind::Hold), ..Keys::default() };
        keys.down[1] = Some(Instant::now() - HOLD);
        keys.release(2);
        keys.down[3] = Some(Instant::now() - HOLD);
        keys.release(4);
        assert_eq!(keys.pressed, [2, 4]);
        keys.press(1);
        keys.release(1);
        assert!(keys.pressed.is_empty());
    }

    #[test]
    fn finds_warframes_in_paths_and_log() {
        assert_eq!(frame_of("/Lotus/Powersuits/Alchemist/LavosPrime").map(|frame| frame.name), Some("LAVOS"));
        assert!(frame_of("/Lotus/Powersuits/Rhino/Rhino").is_none());
        assert_eq!(frame_of("/Lotus/Powersuits/YinYang/EquinoxPrime").map(|frame| frame.name), Some("EQUINOX"));
        // EE.log of 2026-12-09: Dante in the orbiter, squadmates' Rhino and Gyre in the mission.
        let own = |line: &str| loaded_in_log(line).map(|frame| frame.map(|frame| frame.name));
        assert_eq!(own("26.606 Game [Info]: TennoShipDisplayAvatar13 - changing anim controller to PagemasterAnimController"), Some(Some("DANTE")));
        assert_eq!(own("233.988 Game [Info]: TennoAvatarArsenal44 - changing anim controller to PagemasterAnimController"), Some(Some("DANTE")));
        assert_eq!(own("235.589 Game [Info]: TennoShipAvatar24 - changing anim controller to AlchemistAnimController"), Some(Some("LAVOS")));
        assert_eq!(own("12.0 Game [Info]: TennoShipAvatar3 - changing anim controller to RangerAnimController"), Some(Some("IVARA")));
        assert_eq!(own("235.589 Game [Info]: TennoShipAvatar24 - changing anim controller to RhinoAnimController"), Some(None));
        assert_eq!(own("80.327 Game [Info]: TennoAvatar1931 - changing anim controller to GyreAnimController"), None, "a squadmate");
        assert_eq!(own("442.353 Game [Info]: TennoDioramaAvatar57 - changing anim controller to RhinoAnimController"), None);
        assert_eq!(own("77.743 Sys [Info]: Spot-loading /Lotus/Powersuits/Rhino/RhinoPassive.lua during batch loading!"), None);
    }
}
