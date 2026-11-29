use crate::catalog::valid_image;
use eframe::egui::{pos2, Color32, ColorImage, Context, Painter, Rect, TextureFilter, TextureHandle, TextureOptions};

/// The colour behind the text of a wiki mod card that follows the regular layout.
#[derive(Clone, Copy)]
pub struct CardText {
    /// Highest row of the card's own (English) text, as a fraction of the height.
    pub top: f32,
    pub fill: Color32,
    pub muted_fill: Color32,
    /// Colour of the card's own text, which depends on its rarity.
    pub ink: Color32,
    /// Drain number on the badge, when it was found.
    pub number: Option<crate::card_layout::Number>,
}
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

/// Public Export paths keep their separators and the `!hash` suffix.
const EXPORT_PATH: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'!').remove(b'.').remove(b'_').remove(b'-');
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Condvar, Mutex},
    thread,
    time::Duration,
};

const CDN: &str = "https://cdn.warframestat.us/img";
const CACHE_LIMIT: usize = 220;
const MAX_REQUESTS: usize = 96;

/// Requests no worker has taken yet, with the frame that last drew them.
type Queue = Arc<(Mutex<HashMap<String, u64>>, Condvar)>;

struct Decoded {
    color: ColorImage,
    muted: ColorImage,
    card: Option<CardText>,
}

struct Texture {
    color: TextureHandle,
    muted: TextureHandle,
    card: Option<CardText>,
    used: u64,
}

pub struct Art {
    queue: Queue,
    receive: mpsc::Receiver<(String, Option<Decoded>)>,
    pending: HashSet<String>,
    unavailable: HashSet<String>,
    loaded: HashMap<String, Texture>,
    clock: u64,
}

impl Art {
    pub fn new(ctx: &Context, cache: PathBuf) -> Self {
        let queue: Queue = Arc::default();
        let (results, receive) = mpsc::channel();
        for _ in 0..8 {
            let queue = queue.clone();
            let results = results.clone();
            let ctx = ctx.clone();
            let cache = cache.clone();
            thread::spawn(move || {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(7))).build().into();
                loop {
                    let Some(name) = next_request(&queue) else { break };
                    let image = get(&agent, &cache, &name);
                    if results.send((name, image)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { queue, receive, pending: HashSet::new(), unavailable: HashSet::new(), loaded: HashMap::new(), clock: 0 }
    }

    pub fn poll(&mut self, ctx: &Context) {
        self.clock += 1;
        // Cards scrolled out of view give way to the ones on screen.
        if let Ok(mut waiting) = self.queue.0.lock() {
            let clock = self.clock;
            waiting.retain(|name, frame| {
                let shown = *frame + 2 >= clock;
                if !shown {
                    self.pending.remove(name);
                }
                shown
            });
        }
        while let Ok((name, result)) = self.receive.try_recv() {
            self.pending.remove(&name);
            if let Some(result) = result {
                // Mipmaps keep large art sharp when it is drawn at card size.
                let options = TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear));
                let color = ctx.load_texture(&name, result.color, options);
                let muted = ctx.load_texture(format!("{name}-muted"), result.muted, options);
                self.loaded.insert(name, Texture { color, muted, card: result.card, used: self.clock });
            } else {
                self.unavailable.insert(name);
            }
        }
        while self.loaded.len() > CACHE_LIMIT {
            if let Some((oldest, _)) = self.loaded.iter().min_by_key(|(_, texture)| texture.used) {
                let name = oldest.clone();
                self.loaded.remove(&name);
            }
        }
    }

    /// Asks the workers for an image, or marks a waiting request as still on screen.
    fn request(&mut self, key: &str) {
        let (lock, ready) = &*self.queue;
        let Ok(mut waiting) = lock.lock() else { return };
        if let Some(frame) = waiting.get_mut(key) {
            *frame = self.clock;
        } else if self.pending.len() < MAX_REQUESTS && !self.unavailable.contains(key) && self.pending.insert(key.to_owned()) {
            waiting.insert(key.to_owned(), self.clock);
            ready.notify_one();
        }
    }

    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn draw(&mut self, painter: &Painter, name: Option<&str>, rect: Rect, muted: bool) -> bool {
        let Some(name) = name.filter(|name| valid_image(name)) else { return false };
        self.draw_key(painter, name, rect, muted, None).is_some()
    }

    pub fn draw_wiki_file(&mut self, painter: &Painter, file: &str, rect: Rect, muted: bool) -> bool {
        self.draw_key(painter, &format!("wiki-file:{file}"), rect, muted, None).is_some()
    }

    /// Text layout of a loaded wiki mod card that follows the standard 250×364 template.
    pub fn card_text(&self, file: &str) -> Option<CardText> {
        self.loaded.get(&format!("wiki-file:{file}"))?.card
    }

    /// Texture of a clean art from the Public Export (`textureLocation`), loading it if needed.
    pub fn export_texture(&mut self, location: &str, muted: bool) -> Option<eframe::egui::TextureId> {
        let key = format!("export:{location}");
        if let Some(texture) = self.loaded.get_mut(&key) {
            texture.used = self.clock;
            return Some(if muted { texture.muted.id() } else { texture.color.id() });
        }
        self.request(&key);
        None
    }

    /// Draws the whole wiki file fitted to `rect` and returns where it landed.
    pub fn draw_wiki_fitted(&mut self, painter: &Painter, file: &str, rect: Rect, muted: bool) -> Option<Rect> {
        self.draw_key(painter, &format!("wiki-file:{file}"), rect, muted, None)
    }

    pub fn draw_wiki_page(&mut self, painter: &Painter, page: &str, rect: Rect) -> bool {
        self.draw_key(painter, &format!("wiki-page:{page}"), rect, false, None).is_some()
    }

    pub fn wiki_unavailable(&self, page: &str, file: Option<&str>) -> bool {
        let key = match file {
            Some(file) => format!("wiki-file:{file}"),
            None => format!("wiki-page:{page}"),
        };
        self.unavailable.contains(&key)
    }

    pub fn draw_mod_art(&mut self, painter: &Painter, file: &str, rect: Rect, muted: bool) -> bool {
        // Stay above the card's name so no baked-in English text shows.
        let uv = Rect::from_min_max(pos2(0.08, 0.06), pos2(0.92, 0.38));
        self.draw_key(painter, &format!("wiki-file:{file}"), rect, muted, Some(uv)).is_some()
    }

    fn draw_key(&mut self, painter: &Painter, key: &str, rect: Rect, muted: bool, crop: Option<Rect>) -> Option<Rect> {
        if let Some(texture) = self.loaded.get_mut(key) {
            texture.used = self.clock;
            let handle = if muted { &texture.muted } else { &texture.color };
            let (destination, uv) = if let Some(mut uv) = crop {
                let size = uv.size() * handle.size_vec2();
                let zoom = (rect.width() / size.x).max(rect.height() / size.y);
                let visible = rect.size() / zoom / handle.size_vec2();
                uv = Rect::from_center_size(uv.center(), visible);
                (rect, uv)
            } else {
                let natural = handle.size_vec2();
                let size = natural * (rect.width() / natural.x).min(rect.height() / natural.y);
                (
                    Rect::from_center_size(rect.center(), size),
                    Rect::from_min_max(eframe::egui::Pos2::ZERO, pos2(1.0, 1.0)),
                )
            };
            painter.image(handle.id(), destination, uv, Color32::WHITE);
            return Some(destination);
        }
        self.request(key);
        None
    }
}

/// List of the files this app downloaded into the image folder, one name per line.
pub const DOWNLOADED: &str = ".linuxframe-baixados";

const WIKI_IMAGES: &str = "https://wiki.warframe.com/images/";

fn cached_path(cache: &Path, name: &str) -> PathBuf {
    if valid_image(name) {
        return cache.join(name);
    }
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    cache.join(format!("wiki-{:016x}.image", hasher.finish()))
}

#[derive(Deserialize)]
struct WikiResult {
    query: WikiQuery,
}

#[derive(Deserialize)]
struct WikiQuery {
    pages: Vec<WikiPage>,
}

#[derive(Deserialize)]
struct WikiPage {
    thumbnail: Option<WikiThumbnail>,
}

#[derive(Deserialize)]
struct WikiThumbnail {
    source: String,
}

fn image_url(agent: &ureq::Agent, name: &str) -> Option<String> {
    if let Some(location) = name.strip_prefix("export:") {
        if !location.starts_with("/Lotus/") || location.contains("..") || location.len() > 300 {
            return None;
        }
        return Some(format!("https://content.warframe.com/PublicExport{}", utf8_percent_encode(location, EXPORT_PATH)));
    }
    if let Some(leaf) = name.strip_prefix("wiki-file:") {
        let leaf = percent_decode_str(leaf).decode_utf8().ok()?;
        if leaf.len() > 180 || leaf.contains(['/', '\\', '?', '#']) || leaf.contains("..") {
            return None;
        }
        let leaf = leaf.replace(' ', "_");
        let leaf = utf8_percent_encode(&leaf, NON_ALPHANUMERIC);
        return Some(format!("{WIKI_IMAGES}{leaf}"));
    }
    if let Some(page) = name.strip_prefix("wiki-page:").filter(|page| page.len() < 180) {
        let mut response = agent.get("https://wiki.warframe.com/api.php")
            .header("User-Agent", "LinuxFrame/0.1 (desktop inventory)")
            .query("action", "query").query("prop", "pageimages")
            .query("pithumbsize", "320").query("redirects", "1")
            .query("titles", page).query("format", "json").query("formatversion", "2")
            .call().ok()?;
        let body: WikiResult = response.body_mut().with_config().limit(64 * 1024).read_json().ok()?;
        let url = body.query.pages.into_iter().find_map(|page| page.thumbnail)?.source;
        return url.starts_with(WIKI_IMAGES).then_some(url);
    }
    valid_image(name).then(|| format!("{CDN}/{name}"))
}

/// Waits for a request and takes the most recently drawn one, so what is on screen now
/// loads before what was scrolled past. `None` if the queue is broken.
fn next_request(queue: &Queue) -> Option<String> {
    let (lock, ready) = &**queue;
    let mut waiting = lock.lock().ok()?;
    loop {
        if let Some(name) = waiting.iter().max_by_key(|(_, frame)| **frame).map(|(name, _)| name.clone()) {
            waiting.remove(&name);
            return Some(name);
        }
        waiting = ready.wait(waiting).ok()?;
    }
}

fn get(agent: &ureq::Agent, cache: &Path, name: &str) -> Option<Decoded> {
    let path = cached_path(cache, name);
    if let Ok(bytes) = fs::read(&path) {
        if let Some(decoded) = decode(&bytes) {
            return Some(decoded);
        }
    }
    let mut response = agent.get(image_url(agent, name)?)
        .header("User-Agent", "LinuxFrame/0.1 (desktop inventory)").call().ok()?;
    let bytes = response.body_mut().with_config().limit(4 * 1024 * 1024).read_to_vec().ok()?;
    let decoded = decode(&bytes)?;
    if fs::create_dir_all(cache).is_ok() && fs::write(&path, bytes).is_ok() {
        // The files this app wrote, so clearing never touches anything else in a chosen folder.
        use std::io::Write;
        if let (Some(file), Ok(mut list)) = (path.file_name().and_then(|name| name.to_str()), fs::OpenOptions::new().create(true).append(true).open(cache.join(DOWNLOADED))) {
            let _ = writeln!(list, "{file}");
        }
    }
    Some(decoded)
}

fn decode(bytes: &[u8]) -> Option<Decoded> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let image = reader.decode().ok()?.thumbnail(512, 512).to_rgba8();
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let size = [width as usize, height as usize];
    let card = card_text(&image);
    let color = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    let mut flat = image.into_raw();
    for pixel in flat.chunks_exact_mut(4) {
        mute(pixel);
    }
    Some(Decoded { color, muted: ColorImage::from_rgba_unmultiplied(size, &flat), card })
}

fn mute(pixel: &mut [u8]) {
    let luminance = (u16::from(pixel[0]) * 30 + u16::from(pixel[1]) * 59 + u16::from(pixel[2]) * 11) / 100;
    let dim = (luminance * 46 / 100) as u8;
    pixel[0] = dim.saturating_add(16);
    pixel[1] = dim.saturating_add(23);
    pixel[2] = dim.saturating_add(30);
    pixel[3] = (u16::from(pixel[3]) * 82 / 100) as u8;
}

/// Opaque colour as it looks on a muted card.
pub fn muted(colour: Color32) -> Color32 {
    let mut pixel = [colour.r(), colour.g(), colour.b(), 255];
    mute(&mut pixel);
    Color32::from_rgb(pixel[0], pixel[1], pixel[2])
}

fn card_text(image: &image::RgbaImage) -> Option<CardText> {
    let layout = crate::card_layout::detect(image)?;
    let [r, g, b] = layout.fill;
    let mut dim = [r, g, b, 255];
    mute(&mut dim);
    let [ir, ig, ib] = layout.ink;
    Some(CardText { top: layout.top, fill: Color32::from_rgb(r, g, b), muted_fill: Color32::from_rgb(dim[0], dim[1], dim[2]), ink: Color32::from_rgb(ir, ig, ib), number: layout.badge })
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn newest_request_is_taken_first() {
        let queue: Queue = Arc::default();
        queue.0.lock().unwrap().extend([("scrolled-past".to_owned(), 3), ("on-screen".to_owned(), 9)]);
        assert_eq!(next_request(&queue).as_deref(), Some("on-screen"));
        assert_eq!(next_request(&queue).as_deref(), Some("scrolled-past"));
    }
}
