//! The system tray icon (StatusNotifierItem, as KDE and most panels show it). Closing the window
//! hides it there, so the reward assistant keeps following the game; the tray reopens the window
//! or quits for good.

use crate::locale::Language;
use eframe::egui::Context;
use ksni::blocking::TrayMethods;
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};

/// What the tray asked the window to do.
pub const NONE: u8 = 0;
pub const SHOW: u8 = 1;
pub const QUIT: u8 = 2;

struct Icon {
    request: Arc<AtomicU8>,
    ctx: Context,
    pixmap: Vec<ksni::Icon>,
    lang: Language,
}

impl Icon {
    fn ask(&self, what: u8) {
        self.request.store(what, Ordering::Relaxed);
        self.ctx.request_repaint();
    }
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        "linuxframe".into()
    }

    fn title(&self) -> String {
        "LinuxFrame".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.pixmap.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.ask(SHOW);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        vec![
            StandardItem { label: self.lang.text("Abrir o LinuxFrame", "Open LinuxFrame").into(), activate: Box::new(|this: &mut Self| this.ask(SHOW)), ..Default::default() }.into(),
            ksni::MenuItem::Separator,
            StandardItem { label: self.lang.text("Fechar de vez", "Quit").into(), icon_name: "application-exit".into(), activate: Box::new(|this: &mut Self| this.ask(QUIT)), ..Default::default() }.into(),
        ]
    }
}

/// Puts the icon in the tray; `None` when the desktop has no tray, and closing then quits.
pub fn start(ctx: &Context, emblem: &[u8], lang: Language) -> Option<Arc<AtomicU8>> {
    let image = image::load_from_memory(emblem).ok()?.resize(64, 64, image::imageops::FilterType::Nearest).to_rgba8();
    // StatusNotifierItem wants ARGB in network byte order.
    let data = image.pixels().flat_map(|pixel| [pixel[3], pixel[0], pixel[1], pixel[2]]).collect();
    let request = Arc::new(AtomicU8::new(NONE));
    let icon = Icon { request: request.clone(), ctx: ctx.clone(), pixmap: vec![ksni::Icon { width: 64, height: 64, data }], lang };
    // The handle only matters for updates; the service lives as long as the process.
    std::mem::forget(icon.spawn().ok()?);
    Some(request)
}
