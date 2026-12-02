//! The relic reward assistant inside LinuxFrame: a reader thread follows EE.log, and while the
//! fissure reward choice is open the app shows an extra window (a transparent, click-through
//! strip above the game, under its cards). No window exists the rest of the time.

use crate::{
    farm::Tables,
    history::Price,
    locale::Language,
    reward_screen::{self, Event},
    rewards::{self, Card},
};
use eframe::egui::{self, pos2, vec2, Context, Rect, TextureHandle, ViewportBuilder, ViewportId};
use image::RgbImage;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// How long the strip stays without a close signal (the game gives 15 s to choose).
const SHOWN_FOR: Duration = Duration::from_secs(20);
const STRIP_TITLE: &str = "LinuxFrame recompensas";
/// How long to keep reading after the reward screen opens.
const READ_FOR: Duration = Duration::from_secs(6);

/// How often the title is checked during a fissure mission.
const POLL: Duration = Duration::from_millis(250);

/// Reads the cards while they animate in: each new reading replaces the last, and two equal
/// readings end it.
fn read_cards(game: &reward_screen::Game, ocr: &mut reward_screen::Ocr, candidates: &[reward_screen::Candidate], found: &Mutex<Option<Found>>, ctx: &Context, note: &dyn Fn(String)) {
    let start = Instant::now();
    let screen = crate::diag::now_ms() as u64;
    let mut first = true;
    let mut last: Option<Vec<String>> = None;
    let mut stable = 0;
    let mut reads = 0;
    // Diagnostics: what the player saw with the strip on top, half a second after it got cards.
    let mut shot_at: Option<Instant> = None;
    let finish = |reads: u32, last: &Option<Vec<String>>, complete: bool, shot_at: Option<Instant>| {
        crate::diag::event("leitura-fim", serde_json::json!({
            "tela": screen, "ms": start.elapsed().as_millis() as u64, "leituras": reads, "completa": complete, "nomes": last }));
        // The screenshot with the strip is still due: take it before leaving.
        if let Some(at) = shot_at {
            std::thread::sleep(Duration::from_millis(500).saturating_sub(at.elapsed()));
            if let Ok(image) = game.grab_screen() {
                crate::diag::capture(&format!("{screen}-com-faixa"), image);
            }
        }
    };
    while start.elapsed() < READ_FOR {
        if shot_at.is_some_and(|at| at.elapsed() >= Duration::from_millis(500)) {
            shot_at = None;
            if let Ok(image) = game.grab_screen() {
                crate::diag::capture(&format!("{screen}-com-faixa"), image);
            }
        }
        let started = Instant::now();
        match game.capture() {
            Err(error) => note(format!("captura falhou: {error}")),
            Ok(capture) => {
                let readings = reward_screen::read_rewards(&capture.image, ocr, candidates);
                let names: Vec<String> = readings.iter().map(|reading| reading.reward.clone()).collect();
                note(format!("leitura em {} ms: {names:?}", started.elapsed().as_millis()));
                reads += 1;
                crate::diag::event("leitura", serde_json::json!({ "tela": screen, "ms": started.elapsed().as_millis() as u64, "desde_inicio": start.elapsed().as_millis() as u64,
                    "nomes": names, "centros": readings.iter().map(|reading| reading.center.round()).collect::<Vec<_>>(),
                    "janela": [capture.x, capture.y, capture.image.width(), capture.image.height()] }));
                // Only once a card is recognized: blank readings are not the reward screen (or not
                // yet), and their made-up card spacing would size the strip at random.
                if names.iter().any(|name| !name.is_empty()) {
                    // Stable over three reads and complete: done. Unrecognized cards keep being
                    // read until time runs out.
                    stable = if last.as_ref() == Some(&names) { stable + 1 } else { 0 };
                    if stable >= 2 && names.iter().all(|name| !name.is_empty()) {
                        finish(reads, &Some(names), true, shot_at);
                        return;
                    }
                    let window = [capture.x, capture.y, capture.image.width() as i32, capture.image.height() as i32];
                    *lock(found) = Some(Found { readings, window, at: Instant::now() });
                    ctx.request_repaint();
                    if first {
                        // Latency from the screen showing up to the strip having its cards.
                        note(format!("faixa pronta {} ms após detectar a tela", start.elapsed().as_millis()));
                        crate::diag::event("faixa-pronta", serde_json::json!({ "tela": screen, "ms": start.elapsed().as_millis() as u64 }));
                        if crate::diag::on() {
                            crate::diag::capture(&format!("{screen}-tela"), capture.image.clone());
                            shot_at = Some(Instant::now());
                        }
                        first = false;
                    }
                    last = Some(names);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    finish(reads, &last, false, shot_at);
}

/// What the reader found: names in the game's order and the game window (x, y, width, height).
#[derive(Clone, PartialEq)]
struct Found {
    readings: Vec<reward_screen::Reading>,
    window: [i32; 4],
    at: Instant,
}

/// What the strip needs from the app.
pub struct Data<'a> {
    pub stock: &'a HashMap<String, u64>,
    pub loaded: bool,
    pub covered: &'a dyn Fn(&str) -> bool,
    pub prices: &'a HashMap<String, Price>,
    pub tables: Option<&'a Tables>,
    pub lang: Language,
}

/// Whether the assistant is following EE.log, for the settings page.
pub static WATCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub struct Assistant {
    found: Arc<Mutex<Option<Found>>>,
    started: bool,
    /// Whether the strip window was made unmanaged (once, when it first appears).
    floated: bool,
    shown: Option<(Found, Vec<Card>)>,
    /// The reading last written to the diagnostics, by when it was found.
    logged: Option<Instant>,
    /// Calibration: a screenshot of the reward screen, read once and drawn in the main window.
    backdrop: Option<(RgbImage, Option<TextureHandle>)>,
}

impl Assistant {
    pub fn new(backdrop: Option<RgbImage>) -> Self {
        Self { found: Arc::default(), started: false, floated: false, shown: None, logged: None, backdrop: backdrop.map(|image| (image, None)) }
    }

    pub fn calibrating(&self) -> bool {
        self.backdrop.is_some()
    }

    fn start(&mut self, ctx: &Context, tables: &Tables) {
        self.started = true;
        let candidates = rewards::screen_names(tables);
        if let Some((image, _)) = &self.backdrop {
            let readings = reward_screen::Ocr::new().map(|mut ocr| reward_screen::read_rewards(image, &mut ocr, &candidates)).unwrap_or_default();
            *lock(&self.found) = Some(Found { readings, window: [0, 0, image.width() as i32, image.height() as i32], at: Instant::now() });
            return;
        }
        let (events, received) = std::sync::mpsc::channel();
        let notes = crate::history::default_path().and_then(|path| Some(path.parent()?.join("recompensas-log.txt")));
        let log_notes = notes.clone();
        let _ = std::thread::Builder::new().name("ee-log".into()).spawn(move || {
            // The log only exists once the game ran under Proton: keep looking until it does.
            let log = loop {
                match reward_screen::ee_log() {
                    Some(log) => break log,
                    None => std::thread::sleep(Duration::from_secs(15)),
                }
            };
            WATCHING.store(true, std::sync::atomic::Ordering::Relaxed);
            reward_screen::follow(&log, log_notes, |event| {
                let _ = events.send(event);
            })
        });
        let (found, ctx) = (self.found.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("leitor-de-recompensas".into()).spawn(move || {
            // Tesseract takes tens of MB: it is loaded when a fissure starts and let go after it.
            let mut ocr: Option<reward_screen::Ocr> = None;
            let debug = std::env::var_os("LINUXFRAME_OCR_DEBUG").is_some();
            let note = |text: String| {
                use std::io::Write;
                if debug {
                    eprintln!("{text}");
                }
                if let Some(Ok(mut file)) = notes.as_deref().map(|path| std::fs::OpenOptions::new().create(true).append(true).open(path)) {
                    let _ = writeln!(file, "LinuxFrame: {text}");
                }
                crate::diag::event("assistente", serde_json::json!({ "msg": text }));
            };
            let clear = || {
                *lock(&found) = None;
                ctx.request_repaint();
            };
            // EE.log arrives in 4 KB chunks, seconds late, so it only says when a fissure mission
            // is on; during it the screen's title is checked a few times a second and the cards
            // are read as soon as it shows.
            let (mut fissure, mut game, mut open, mut title_seen, mut misses) = (false, None, false, false, 0);
            loop {
                let mut log_open = false;
                match received.recv_timeout(if fissure || open { POLL } else { Duration::from_secs(3600) }) {
                    Ok(event) => {
                        note(format!("{event:?}"));
                        match event {
                            Event::Fissure => (fissure, game) = (true, None),
                            Event::Left => {
                                fissure = false;
                                if !open {
                                    ocr = None;
                                }
                            }
                            Event::Open => log_open = true,
                            // The game also writes "Relic timer closed" as the choice opens,
                            // and the log arrives late: while the title shows, it decides.
                            Event::Close if title_seen => {}
                            Event::Close => {
                                (open, title_seen) = (false, false);
                                clear();
                                continue;
                            }
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
                if !(fissure || open || log_open) {
                    continue;
                }
                if game.is_none() {
                    game = reward_screen::Game::find().map_err(|error| note(format!("janela do jogo: {error}"))).ok();
                }
                let Some(window) = &game else { continue };
                if ocr.is_none() {
                    ocr = reward_screen::Ocr::new().map_err(|error| note(format!("Tesseract: {error}"))).ok();
                }
                let Some(ocr) = ocr.as_mut() else { continue };
                let title = match window.reward_title(ocr) {
                    Ok(title) => title,
                    Err(error) => {
                        note(format!("título: {error}"));
                        game = None;
                        continue;
                    }
                };
                if title || (log_open && !open) {
                    misses = 0;
                    title_seen |= title;
                    if !open {
                        open = true;
                        note(format!("tela de recompensas ({})", if title { "título" } else { "EE.log" }));
                        // The strip window must be unmanaged to show over the focused game; check
                        // it each time, in case the window manager took it back.
                        match reward_screen::float_above(STRIP_TITLE) {
                            Ok(changed) => note(format!("faixa acima do jogo{}", if changed { " (refeita)" } else { "" })),
                            Err(error) => note(format!("faixa: {error}")),
                        }
                        read_cards(window, ocr, &candidates, &found, &ctx, &note);
                    }
                } else if open && title_seen {
                    // Two misses in a row: the choice is over.
                    misses += 1;
                    if misses >= 2 {
                        (open, title_seen) = (false, false);
                        note("título sumiu".into());
                        clear();
                    }
                }
            }
        });
    }

    /// Updates the cards for what the reader found; returns whether there is something to show.
    fn refresh(&mut self, ctx: &Context, data: &Data) -> bool {
        if !self.started {
            match data.tables {
                Some(tables) => self.start(ctx, tables),
                None => return false,
            }
        }
        let found = lock(&self.found).clone().filter(|found| self.backdrop.is_some() || found.at.elapsed() < SHOWN_FOR);
        if found.as_ref() != self.shown.as_ref().map(|(found, ..)| found) {
            self.shown = found.map(|found| {
                let context = rewards::Context { stock: data.stock, loaded: data.loaded, covered: data.covered, prices: data.prices, tables: data.tables, lang: data.lang };
                let cards: Vec<Card> = found.readings.iter().map(|reading| rewards::card(&reading.reward, &context)).collect();
                (found, cards)
            });
        }
        if let Some((found, ..)) = &self.shown {
            // Keep drawing while the window settles above the game, then once more to remove
            // the strip when its time ends.
            if found.at.elapsed() < Duration::from_secs(2) {
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                ctx.request_repaint_after(SHOWN_FOR.saturating_sub(found.at.elapsed()));
            }
        }
        self.shown.is_some()
    }

    /// Live: the strip window exists from the start, unmanaged and off screen; while the reward
    /// choice is open it moves under the game's cards and draws them. Nothing is created or
    /// changed in the window manager at that moment, so it shows at once, even over the focused
    /// fullscreen game.
    pub fn show(&mut self, ctx: &Context, data: &Data) {
        if self.backdrop.is_some() {
            return;
        }
        let showing = self.refresh(ctx, data);
        if !self.started {
            return;
        }
        if !self.floated {
            self.floated = true;
            let ctx = ctx.clone();
            let _ = std::thread::Builder::new().name("faixa-acima".into()).spawn(move || {
                // egui ignores with_taskbar(false) on X11, so a managed strip shows in the taskbar
                // (and stays there with the app in the tray). It has been seen managed again some
                // time after starting, so keep checking, not only once.
                let mut first = true;
                loop {
                    let changed = match reward_screen::float_above(STRIP_TITLE) {
                        Ok(changed) => {
                            if changed && !first {
                                crate::diag::event("assistente", serde_json::json!({ "msg": "faixa refeita fora da tela de recompensas" }));
                            }
                            // Remapping the window drops what was drawn in it: draw it again.
                            if changed {
                                ctx.request_repaint();
                            }
                            changed
                        }
                        Err(error) => {
                            eprintln!("faixa: {error}");
                            false
                        }
                    };
                    first = false;
                    // Right after a change the window manager may still take it back (and list it
                    // in the taskbar): look again soon.
                    std::thread::sleep(if changed { Duration::from_millis(300) } else { Duration::from_secs(5) });
                }
            });
        }
        let native = ctx.native_pixels_per_point().unwrap_or(1.);
        let content = self.shown.as_ref().filter(|_| showing).map(|(found, cards)| {
            let [x, y, width, height] = found.window;
            let k = scale(found, height as f32) / native;
            let centers: Vec<f32> = found.readings.iter().map(|reading| reading.center / native).collect();
            let top = y as f32 / native + reward_screen::STRIP_TOP * height as f32 / native - 26. * k;
            (pos2(x as f32 / native, top), vec2(width as f32 / native, (rewards::CARD_HEIGHT + 30.) * k), centers, k, cards)
        });
        let (position, size) = content.as_ref().map_or((pos2(-10_000., -10_000.), vec2(16., 16.)), |(position, size, ..)| (*position, *size));
        // Diagnostics: where the strip and its cards went, once per reading shown.
        if let (Some((position, size, centers, k, cards)), Some((found, _))) = (&content, &self.shown) {
            if self.logged != Some(found.at) {
                self.logged = Some(found.at);
                crate::diag::event("faixa-desenhada", serde_json::json!({
                    "atraso_ms": found.at.elapsed().as_millis() as u64, "pos": [position.x, position.y], "tamanho": [size.x, size.y], "escala": k, "ppp": native,
                    "centros_tela": centers.iter().map(|center| (position.x + center).round()).collect::<Vec<_>>(),
                    "cartas": cards.iter().map(|card| serde_json::json!({ "nome": card.name, "conhecida": card.known, "platina": card.platinum, "ducados": card.ducats, "tem": card.owned })).collect::<Vec<_>>() }));
            }
        }
        let builder = ViewportBuilder::default().with_title(STRIP_TITLE).with_app_id("local.LinuxFrame")
            .with_decorations(false).with_transparent(true).with_always_on_top().with_mouse_passthrough(true)
            .with_taskbar(false).with_active(false).with_resizable(false)
            // Made unmanaged right after it first appears (see float_above).
            .with_window_type(egui::X11WindowType::Normal)
            .with_position(position).with_inner_size(size);
        let lang = data.lang;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("recompensas"), builder, |ctx, _| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                if let Some((_, _, centers, k, cards)) = &content {
                    let left = ui.max_rect().left();
                    let centers: Vec<f32> = centers.iter().map(|center| left + center).collect();
                    rewards::strip(ui, cards, &centers, lang, *k);
                }
            });
        });
    }

    /// Calibration: draws the screenshot with the strip where the live window would be.
    pub fn show_calibration(&mut self, ui: &mut egui::Ui, data: &Data) {
        let ctx = ui.ctx().clone();
        let showing = self.refresh(&ctx, data);
        let Some((image, texture)) = &mut self.backdrop else { return };
        let full = ui.max_rect();
        let texture = texture.get_or_insert_with(|| {
            let pixels = egui::ColorImage::from_rgb([image.width() as usize, image.height() as usize], image.as_raw());
            ctx.load_texture("backdrop", pixels, egui::TextureOptions::LINEAR)
        });
        ui.painter().image(texture.id(), full, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), egui::Color32::WHITE);
        if let (true, Some((found, cards))) = (showing, &self.shown) {
            // The screenshot is drawn scaled to the window.
            let ratio = full.width() / image.width() as f32;
            let k = scale(found, image.height() as f32) * ratio;
            let centers: Vec<f32> = found.readings.iter().map(|reading| full.left() + reading.center * ratio).collect();
            let rect = Rect::from_min_size(pos2(full.left(), full.top() + full.height() * reward_screen::STRIP_TOP - 26. * k), vec2(full.width(), (rewards::CARD_HEIGHT + 30.) * k));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| rewards::strip(ui, cards, &centers, data.lang, k));
        }
    }
}

/// Strip scale in pixels per strip unit: the spacing of the game's cards, or the usual card width
/// when only one card was read.
fn scale(found: &Found, height: f32) -> f32 {
    let spacing = found.readings.windows(2).map(|pair| pair[1].center - pair[0].center).fold(f32::MAX, f32::min);
    let usual = reward_screen::CARD * height;
    // A misread card can sit anywhere: keep the strip near the game's real card size.
    let spacing = if spacing < f32::MAX && spacing > 0. { spacing.clamp(usual * 0.8, usual * 1.2) } else { usual };
    spacing / (rewards::CARD_WIDTH + rewards::GAP)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
