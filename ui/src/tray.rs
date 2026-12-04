//! The system tray icon (StatusNotifierItem on Linux, the notification area on Windows). Closing the window
//! hides it there, so the reward assistant keeps following the game; the tray reopens the window
//! or quits for good.

use crate::locale::Language;
use eframe::egui::Context;
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};

/// What the tray asked the window to do.
pub const NONE: u8 = 0;
pub const SHOW: u8 = 1;
pub const QUIT: u8 = 2;

#[cfg(unix)]
struct Icon {
    request: Arc<AtomicU8>,
    ctx: Context,
    pixmap: Vec<ksni::Icon>,
    lang: Language,
}

#[cfg(unix)]
impl Icon {
    fn ask(&self, what: u8) {
        self.request.store(what, Ordering::Relaxed);
        self.ctx.request_repaint();
    }
}

#[cfg(unix)]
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
#[cfg(unix)]
pub fn start(ctx: &Context, emblem: &[u8], lang: Language) -> Option<Arc<AtomicU8>> {
    let image = image::load_from_memory(emblem).ok()?.resize(64, 64, image::imageops::FilterType::Nearest).to_rgba8();
    // StatusNotifierItem wants ARGB in network byte order.
    let data = image.pixels().flat_map(|pixel| [pixel[3], pixel[0], pixel[1], pixel[2]]).collect();
    let request = Arc::new(AtomicU8::new(NONE));
    let icon = Icon { request: request.clone(), ctx: ctx.clone(), pixmap: vec![ksni::Icon { width: 64, height: 64, data }], lang };
    // The handle only matters for updates; the service lives as long as the process.
    std::mem::forget(ksni::blocking::TrayMethods::spawn(icon).ok()?);
    Some(request)
}

/// The notification-area icon on Windows; built on the window's thread, whose message loop drives it.
#[cfg(windows)]
pub fn start(ctx: &Context, emblem: &[u8], lang: Language) -> Option<Arc<AtomicU8>> {
    use tray_icon::{menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem}, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let image = image::load_from_memory(emblem).ok()?.resize(32, 32, image::imageops::FilterType::Triangle).to_rgba8();
    let icon = tray_icon::Icon::from_rgba(image.to_vec(), image.width(), image.height()).ok()?;
    let (open, quit) = (MenuItem::new(lang.text("Abrir o LinuxFrame", "Open LinuxFrame"), true, None), MenuItem::new(lang.text("Fechar de vez", "Quit"), true, None));
    let menu = Menu::with_items(&[&open, &PredefinedMenuItem::separator(), &quit]).ok()?;
    let tray = TrayIconBuilder::new().with_icon(icon).with_tooltip("LinuxFrame").with_menu(Box::new(menu)).build().ok()?;
    // The icon lives as long as the process.
    std::mem::forget(tray);
    let request = Arc::new(AtomicU8::new(NONE));
    let ask = { let (request, ctx) = (request.clone(), ctx.clone()); move |what: u8| { request.store(what, Ordering::Relaxed); ctx.request_repaint(); } };
    let ask_menu = ask.clone();
    let (open, quit) = (open.id().clone(), quit.id().clone());
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == open { ask_menu(SHOW) } else if event.id == quit { ask_menu(QUIT) }
    }));
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            ask(SHOW);
        }
    }));
    Some(request)
}
