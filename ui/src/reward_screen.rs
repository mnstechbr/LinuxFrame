//! Reads the fissure reward screen: EE.log says when it opens, the game window is captured over
//! X11 (Warframe runs under XWayland with Proton) and the card names are read with Tesseract,
//! then matched to the relic rewards in the drop tables. This is the same approach WFInfo and
//! AlecaFrame use; the game sends no file or network data with the options before the choice.

use image::{imageops, GrayImage, RgbImage};
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};

/// Log lines that mark the reward choice and its end (from WFInfo).
const OPEN: [&str; 2] = ["Pause countdown done", "Got rewards"];
const CLOSE: [&str; 2] = ["Relic timer closed", "MatchingService::EndSession"];
/// Mission lines name the fissure tier ("voidTier":"VoidT1"); EE.log is written in 4 KB chunks,
/// so the reward lines can arrive seconds late, but this one comes minutes before the rewards.
const FISSURE: &str = "\"voidTier\":\"VoidT";
const LEFT: &str = "MatchingService::EndSession";
/// The game closed (its last line).
const SHUTDOWN: &str = "Main Shutdown Complete";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Open,
    Close,
    /// A void fissure mission started (seen long before its reward screen).
    Fissure,
    /// The mission session ended.
    Left,
}

/// Reward screen geometry as fractions of the game window height, measured on the player's
/// 1920×1080 screen. Only the band of names is fixed; the cards are found from the words read.
/// Card width (and spacing), used when only one card is read.
pub const CARD: f32 = 0.229;
/// Band that holds the card names (one or two lines at the bottom of each card).
const NAME_TOP: f32 = 0.34;
const NAME_BOTTOM: f32 = 0.43;
/// Brightness above which a pixel is part of a name.
const THRESHOLD: u32 = 125;
/// Where the strip goes: just under the game's cards and player names.
pub const STRIP_TOP: f32 = 0.555;

pub fn ee_log() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("LINUXFRAME_EE_LOG") {
        return Some(path.into());
    }
    #[cfg(windows)]
    return Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Warframe\EE.log")).filter(|path| path.exists());
    #[cfg(unix)]
    let home = PathBuf::from(std::env::var_os("HOME")?);
    #[cfg(unix)]
    ["~/.steam/steam", "~/.local/share/Steam", "~/.var/app/com.valvesoftware.Steam/data/Steam"].iter()
        .map(|root| home.join(root.trim_start_matches("~/")).join("steamapps/compatdata/230410/pfx/drive_c/users/steamuser/AppData/Local/Warframe/EE.log"))
        .find(|path| path.exists())
}

/// Follows EE.log from its current end and reports when a reward choice opens or closes. Handles
/// the log being recreated when the game restarts. Never returns.
pub fn follow(path: &Path, notes: Option<PathBuf>, mut on_event: impl FnMut(Event)) -> ! {
    let start = File::open(path).ok();
    let mut position = start.as_ref().and_then(|file| file.metadata().ok()).map_or(0, |meta| meta.len());
    let mut current = start.as_ref().and_then(identity);
    let mut pending = Vec::new();
    let mut trades = crate::trade::Reader::default();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let Ok(mut file) = File::open(path) else { continue };
        let Ok(meta) = file.metadata() else { continue };
        let length = meta.len();
        // A new file (the game restarted), even a longer one, is read from its start.
        let now = identity(&file);
        if length < position || current != now {
            position = 0;
            pending.clear();
            current = now;
            crate::combos::seen_in_log(None);
        }
        if length == position || file.seek(SeekFrom::Start(position)).is_err() {
            continue;
        }
        let mut chunk = Vec::new();
        let Ok(read) = file.take(length - position).read_to_end(&mut chunk) else { continue };
        position += read as u64;
        pending.extend_from_slice(&chunk);
        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line = String::from_utf8_lossy(&pending[..end]).into_owned();
            pending.drain(..=end);
            // Keeps the log lines around the reward screen, to check the signals in real fissures.
            if let Some(notes) = notes.as_deref().filter(|_| ["Reward", "Relic", "Projection", "countdown", "voidTier"].iter().any(|word| line.contains(word))) {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(notes) {
                    let _ = writeln!(file, "{}", line.trim_end());
                }
            }
            if let Some(trade) = trades.line(&line) {
                crate::trade::record(&trade);
                crate::wfm::traded(trade);
            }
            if let Some(frame) = crate::combos::loaded_in_log(&line) {
                crate::combos::seen_in_log(frame);
            }
            if line.contains(SHUTDOWN) {
                crate::combos::seen_in_log(None);
            }
            if line.contains(FISSURE) {
                on_event(Event::Fissure);
            }
            if line.contains(LEFT) {
                on_event(Event::Left);
            }
            if OPEN.iter().any(|mark| line.contains(mark)) {
                on_event(Event::Open);
            } else if CLOSE.iter().any(|mark| line.contains(mark)) {
                on_event(Event::Close);
            }
        }
    }
}

/// Which file `file` is, to notice EE.log being deleted and written again.
#[cfg(unix)]
fn identity(file: &File) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    file.metadata().ok().map(|meta| (meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn identity(file: &File) -> Option<(u64, u64)> {
    crate::win::file_identity(file)
}

/// The game window in root coordinates and its pixels.
pub struct Capture {
    pub x: i32,
    pub y: i32,
    pub image: RgbImage,
}

/// Captures the Warframe window from the X server (XWayland).
pub fn capture() -> Result<Capture, Box<dyn std::error::Error>> {
    Game::find()?.capture()
}

/// The visible game window, kept to grab it again without searching.
pub struct Game {
    #[cfg(unix)]
    connection: x11rb::rust_connection::RustConnection,
    #[cfg(unix)]
    window: u32,
    #[cfg(unix)]
    root: u32,
    pub x: i32,
    pub y: i32,
    pub width: u16,
    pub height: u16,
    /// Test hook: a screenshot file stands in for the game window.
    test: Option<RgbImage>,
}

#[cfg(windows)]
impl Game {
    pub fn find() -> Result<Self, Box<dyn std::error::Error>> {
        if let Some(path) = std::env::var_os("LINUXFRAME_REWARDS_IMAGE") {
            let image = image::open(path)?.to_rgb8();
            return Ok(Self { x: 0, y: 0, width: image.width() as u16, height: image.height() as u16, test: Some(image) });
        }
        let window = crate::win::game_window().ok_or("janela do Warframe não encontrada")?;
        let [x, y, width, height] = crate::win::client_area(window).ok_or("janela do Warframe sem área")?;
        Ok(Self { x, y, width: width as u16, height: height as u16, test: None })
    }

    /// Pixels of a part of the window, in window coordinates. Read from the screen: the strip
    /// never covers the title or the names.
    pub fn grab(&self, x: u16, y: u16, width: u16, height: u16) -> Result<RgbImage, Box<dyn std::error::Error>> {
        if let Some(image) = &self.test {
            return Ok(imageops::crop_imm(image, u32::from(x), u32::from(y), u32::from(width), u32::from(height)).to_image());
        }
        crate::win::grab_screen(self.x + i32::from(x), self.y + i32::from(y), i32::from(width), i32::from(height))
    }

    pub fn grab_screen(&self) -> Result<RgbImage, Box<dyn std::error::Error>> {
        self.grab(0, 0, self.width, self.height)
    }
}

impl Game {
    pub fn capture(&self) -> Result<Capture, Box<dyn std::error::Error>> {
        Ok(Capture { x: self.x, y: self.y, image: self.grab(0, 0, self.width, self.height)? })
    }

    /// Whether the fissure reward screen is showing: its title ("VOID FISSURE/REWARDS") is read
    /// in a small corner of the window, cheap enough to check a few times a second.
    pub fn reward_title(&self, ocr: &mut Ocr) -> Result<bool, Box<dyn std::error::Error>> {
        let [x, y, width, height] = title_area(u32::from(self.width), u32::from(self.height));
        Ok(shows_reward_title(&self.grab(x as u16, y as u16, width as u16, height as u16)?, ocr))
    }
}

#[cfg(unix)]
impl Game {
    pub fn find() -> Result<Self, Box<dyn std::error::Error>> {
        use x11rb::{connection::Connection, protocol::xproto::{AtomEnum, ConnectionExt, MapState, Window}};
        let (connection, screen) = x11rb::connect(None)?;
        if let Some(path) = std::env::var_os("LINUXFRAME_REWARDS_IMAGE") {
            let image = image::open(path)?.to_rgb8();
            let x = std::env::var("LINUXFRAME_REWARDS_X").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
            return Ok(Self { connection, window: 0, root: 0, x, y: 0, width: image.width() as u16, height: image.height() as u16, test: Some(image) });
        }
        let root = connection.setup().roots[screen].root;
        let class = |window: Window| -> Option<String> {
            let reply = connection.get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256).ok()?.reply().ok()?;
            Some(String::from_utf8_lossy(&reply.value).to_lowercase())
        };
        // The game has several windows with its class; only a visible one can be read, and the
        // largest is the game itself.
        let mut stack = vec![root];
        let mut game: Option<(Window, u32)> = None;
        while let Some(window) = stack.pop() {
            if class(window).is_some_and(|class| class.contains("warframe") || class.contains("steam_app_230410")) {
                let viewable = connection.get_window_attributes(window)?.reply().is_ok_and(|attributes| attributes.map_state == MapState::VIEWABLE);
                if let (true, Ok(geometry)) = (viewable, connection.get_geometry(window)?.reply()) {
                    let area = u32::from(geometry.width) * u32::from(geometry.height);
                    if game.is_none_or(|(_, best)| area > best) {
                        game = Some((window, area));
                    }
                }
            }
            if let Ok(tree) = connection.query_tree(window)?.reply() {
                stack.extend(tree.children);
            }
        }
        let window = game.ok_or("janela do Warframe não encontrada")?.0;
        let geometry = connection.get_geometry(window)?.reply()?;
        let origin = connection.translate_coordinates(window, root, 0, 0)?.reply()?;
        Ok(Self { connection, window, root, x: i32::from(origin.dst_x), y: i32::from(origin.dst_y), width: geometry.width, height: geometry.height, test: None })
    }

    /// Pixels of a part of the window, in window coordinates.
    pub fn grab(&self, x: u16, y: u16, width: u16, height: u16) -> Result<RgbImage, Box<dyn std::error::Error>> {
        if let Some(image) = &self.test {
            return Ok(imageops::crop_imm(image, u32::from(x), u32::from(y), u32::from(width), u32::from(height)).to_image());
        }
        self.pixels(self.window, x as i16, y as i16, width, height)
    }

    fn pixels(&self, drawable: u32, x: i16, y: i16, width: u16, height: u16) -> Result<RgbImage, Box<dyn std::error::Error>> {
        use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
        let reply = self.connection.get_image(ImageFormat::Z_PIXMAP, drawable, x, y, width, height, !0)?.reply()?;
        let (width, height) = (u32::from(width), u32::from(height));
        let stride = reply.data.len() / height.max(1) as usize;
        if stride < width as usize * 4 {
            return Err("formato de imagem do X11 inesperado".into());
        }
        // 24/32-bit ZPixmap on little-endian X servers is BGRX.
        Ok(RgbImage::from_fn(width, height, |x, y| {
            let at = y as usize * stride + x as usize * 4;
            image::Rgb([reply.data[at + 2], reply.data[at + 1], reply.data[at]])
        }))
    }

    /// The screen over the game window, with whatever is drawn above it (the strip): what the
    /// player sees.
    pub fn grab_screen(&self) -> Result<RgbImage, Box<dyn std::error::Error>> {
        if self.test.is_some() {
            return self.grab(0, 0, self.width, self.height);
        }
        self.pixels(self.root, self.x as i16, self.y as i16, self.width, self.height)
    }
}

/// The title area (x, y, width, height) in a window of this size.
pub fn title_area(width: u32, height: u32) -> [u32; 4] {
    let (width, height) = (width as f32, height as f32);
    [(TITLE[0] * width) as u32, (TITLE[1] * height) as u32, ((TITLE[2] - TITLE[0]) * width) as u32, ((TITLE[3] - TITLE[1]) * height) as u32]
}

pub fn shows_reward_title(title: &RgbImage, ocr: &mut Ocr) -> bool {
    is_reward_title(&ocr.line(&ink(title, None)))
}

/// Title area of the reward screen (left, top, right, bottom), as fractions of the window.
const TITLE: [f32; 4] = [0.10, 0.02, 0.50, 0.11];

/// The title read, in English or Portuguese, with the game's wide letter spacing removed.
fn is_reward_title(text: &str) -> bool {
    let joined: String = letters(text).chars().filter(|char| !char.is_whitespace()).collect();
    // Not "fissure" alone: the matchmaking banner ("Starting Titan (Saturn) - Meso Fissure") sits
    // in the same corner as a fissure mission starts.
    ["voidfissure", "rewards", "recompensa", "fendadovazio"].iter().any(|word| joined.contains(word))
}

/// Turns the window titled `title` into an unmanaged (override-redirect) window: KWin keeps a
/// focused fullscreen game above every managed window, but not above unmanaged ones, which also
/// stay out of the taskbar and never take focus. Waits up to a second for the window to exist.
/// Returns whether it had to change it (it lost its content and must be drawn again).
/// On Windows the always-on-top flag already keeps the strip above a borderless game.
#[cfg(windows)]
pub fn float_above(_title: &str) -> Result<bool, Box<dyn std::error::Error>> {
    Ok(false)
}

#[cfg(unix)]
pub fn float_above(title: &str) -> Result<bool, Box<dyn std::error::Error>> {
    use x11rb::{connection::Connection, protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt, StackMode}};
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let pid = connection.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
    let clients = connection.intern_atom(false, b"_NET_CLIENT_LIST")?.reply()?.atom;
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        let mut stack = vec![root];
        while let Some(window) = stack.pop() {
            let name = connection.get_property(false, window, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 256)?.reply().map(|reply| reply.value).unwrap_or_default();
            // Only this process's window (a second LinuxFrame has one with the same title).
            let ours = connection.get_property(false, window, pid, AtomEnum::CARDINAL, 0, 1)?.reply().ok().and_then(|reply| reply.value32()?.next()) == Some(std::process::id());
            if ours && name.windows(title.len()).any(|part| part == title.as_bytes()) {
                // The window manager can still hold it when its map request crossed ours at startup:
                // it is then in the taskbar and under the game, so only an unlisted window is done.
                let managed = connection.get_property(false, root, clients, AtomEnum::WINDOW, 0, 4096)?.reply()
                    .is_ok_and(|reply| reply.value32().is_some_and(|mut ids| ids.any(|id| id == window)));
                if connection.get_window_attributes(window)?.reply()?.override_redirect && !managed {
                    connection.configure_window(window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
                    connection.flush()?;
                    return Ok(false);
                }
                connection.unmap_window(window)?;
                connection.change_window_attributes(window, &ChangeWindowAttributesAux::new().override_redirect(1))?;
                connection.map_window(window)?;
                connection.configure_window(window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
                connection.flush()?;
                return Ok(true);
            }
            if let Ok(tree) = connection.query_tree(window)?.reply() {
                stack.extend(tree.children);
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    Err("janela da faixa não encontrada".into())
}

#[cfg(unix)]
unsafe fn load(name: &str) -> Result<libloading::Library, libloading::Error> {
    // SAFETY: loading Tesseract runs only its own initialisers.
    unsafe { libloading::Library::new(name) }
}

/// From the app folder, with its other DLLs (Leptonica, libstdc++…) found there too.
#[cfg(windows)]
unsafe fn load(name: &str) -> Result<libloading::Library, libloading::Error> {
    use libloading::os::windows::{Library, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR};
    let path = crate::win::app_folder().map_or_else(|| name.into(), |folder| folder.join(name));
    // SAFETY: loading Tesseract runs only its own initialisers.
    unsafe { Library::load_with_flags(path, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) }.map(Into::into)
}

/// Where Tesseract's language files are: the system default on Linux, the app folder on Windows.
fn tessdata() -> Option<PathBuf> {
    #[cfg(windows)]
    return crate::win::app_folder().map(|folder| folder.join("tessdata"));
    #[cfg(unix)]
    None
}

/// Whether Tesseract can read Portuguese names (tesseract-langpack-por on Linux).
pub fn portuguese() -> bool {
    match tessdata() {
        Some(folder) => folder.join("por.traineddata").exists(),
        None => ["/usr/share/tesseract/tessdata/por.traineddata", "/usr/share/tessdata/por.traineddata"].iter().any(|path| Path::new(path).exists()),
    }
}

/// Tesseract through its C API, loaded at run time so the app works without it.
pub struct Ocr {
    _library: libloading::Library,
    api: *mut c_void,
    set_image: unsafe extern "C" fn(*mut c_void, *const u8, c_int, c_int, c_int, c_int),
    tsv: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_char,
    text: unsafe extern "C" fn(*mut c_void) -> *mut c_char,
    mode: unsafe extern "C" fn(*mut c_void, c_int),
    free_text: unsafe extern "C" fn(*mut c_char),
    delete: unsafe extern "C" fn(*mut c_void),
}

impl Drop for Ocr {
    fn drop(&mut self) {
        // SAFETY: `api` came from TessBaseAPICreate and is not used after this.
        unsafe { (self.delete)(self.api) }
    }
}

impl Ocr {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        // SAFETY: the symbols are Tesseract's stable C API (capi.h) with matching signatures.
        unsafe {
            #[cfg(unix)]
            let names = ["libtesseract.so.5.5", "libtesseract.so.5", "libtesseract.so"];
            // The installer puts it next to LinuxFrame.exe, which Windows searches first.
            #[cfg(windows)]
            let names = ["libtesseract-5.dll", "libtesseract-5.5.dll", "tesseract55.dll"];
            let mut error = None;
            let library = names.iter().find_map(|name| load(name).map_err(|failed| error = Some(failed)).ok())
                .ok_or_else(|| format!("Tesseract não instalado ({})", error.map_or_else(String::new, |error| error.to_string())))?;
            let create: libloading::Symbol<unsafe extern "C" fn() -> *mut c_void> = library.get(b"TessBaseAPICreate")?;
            let init: libloading::Symbol<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int> = library.get(b"TessBaseAPIInit3")?;
            let mode: unsafe extern "C" fn(*mut c_void, c_int) = *library.get(b"TessBaseAPISetPageSegMode")?;
            let text = *library.get(b"TessBaseAPIGetUTF8Text")?;
            let variable: libloading::Symbol<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int> = library.get(b"TessBaseAPISetVariable")?;
            let set_image = *library.get(b"TessBaseAPISetImage")?;
            let tsv = *library.get(b"TessBaseAPIGetTsvText")?;
            let free_text = *library.get(b"TessDeleteText")?;
            let delete = *library.get(b"TessBaseAPIDelete")?;
            let api = create();
            // Portuguese too when its data is installed (tesseract-langpack-por).
            let language = CString::new(if portuguese() { "eng+por" } else { "eng" })?;
            let data = tessdata().map(|path| CString::new(path.to_string_lossy().into_owned())).transpose()?;
            if init(api, data.as_ref().map_or(std::ptr::null(), |path| path.as_ptr()), language.as_ptr()) != 0 {
                return Err("Tesseract sem o idioma inglês (tesseract-langpack-eng)".into());
            }
            let (name, letters) = (CString::new("tessedit_char_whitelist")?, CString::new("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzÁÂÃÀÇÉÊÍÓÔÕÚáâãàçéêíóôõú &-':()")?);
            variable(api, name.as_ptr(), letters.as_ptr());
            Ok(Self { _library: library, api, set_image, tsv, text, mode, free_text, delete })
        }
    }

    /// Words found in `image`, with their boxes, skipping the ones Tesseract doubts.
    fn words(&mut self, image: &GrayImage) -> Vec<Word> {
        // SAFETY: the buffer outlives the call; Tesseract copies it in SetImage.
        let tsv = unsafe {
            (self.mode)(self.api, 11); // PSM_SPARSE_TEXT: words anywhere, each with its box.
            (self.set_image)(self.api, image.as_ptr(), image.width() as c_int, image.height() as c_int, 1, image.width() as c_int);
            let text = (self.tsv)(self.api, 0);
            if text.is_null() {
                return Vec::new();
            }
            let result = CStr::from_ptr(text).to_string_lossy().into_owned();
            (self.free_text)(text);
            result
        };
        // level page block par line word left top width height conf text
        tsv.lines().filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let number = |index: usize| fields.get(index)?.parse::<f32>().ok();
            let text = fields.get(11)?.trim();
            if fields.first() != Some(&"5") || number(10)? < 30. || letters(text).len() < 2 {
                return None;
            }
            let (left, top) = (number(6)?, number(7)?);
            Some(Word { left, top, right: left + number(8)?, bottom: top + number(9)?, text: text.to_owned(), confidence: number(10)? })
        }).collect()
    }
}

impl Ocr {
    /// One line of text (PSM_SINGLE_LINE).
    fn line(&mut self, image: &GrayImage) -> String {
        self.read(image, 7)
    }

    fn read(&mut self, image: &GrayImage, mode: c_int) -> String {
        // SAFETY: as in `words`.
        unsafe {
            (self.mode)(self.api, mode);
            (self.set_image)(self.api, image.as_ptr(), image.width() as c_int, image.height() as c_int, 1, image.width() as c_int);
            let text = (self.text)(self.api);
            if text.is_null() {
                return String::new();
            }
            let result = CStr::from_ptr(text).to_string_lossy().into_owned();
            (self.free_text)(text);
            result
        }
    }

    /// The text of one name (one or two lines), read as a block, which reads better than
    /// scattered words.
    fn block(&mut self, image: &GrayImage) -> String {
        self.read(image, 6) // PSM_SINGLE_BLOCK
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Word {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    text: String,
    confidence: f32,
}

/// Groups words into cards: words that overlap horizontally (lines of one name) or nearly touch
/// belong together; names of neighbouring cards are separated by a gap.
fn cards(mut words: Vec<Word>, gap: f32) -> Vec<Vec<Word>> {
    words.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut groups: Vec<(f32, Vec<Word>)> = Vec::new();
    for word in words {
        match groups.last_mut() {
            Some((right, group)) if word.left <= *right + gap => {
                *right = right.max(word.right);
                group.push(word);
            }
            _ => groups.push((word.right, vec![word])),
        }
    }
    groups.into_iter().map(|(_, mut group)| {
        // Reading order: line by line, then left to right.
        group.sort_by(|a, b| {
            let same_line = (a.top - b.top).abs() < (a.bottom - a.top).max(1.) / 2.;
            if same_line { a.left.total_cmp(&b.left) } else { a.top.total_cmp(&b.top) }
        });
        group
    }).collect()
}

/// The band of card names, enlarged for Tesseract (Tesseract likes ~30 px letters), and its scale.
fn band(image: &RgbImage) -> (RgbImage, f32) {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let crop = imageops::crop_imm(image, 0, (NAME_TOP * height) as u32, width as u32, ((NAME_BOTTOM - NAME_TOP) * height) as u32).to_image();
    let scale = (1.5 * 1080. / height).max(1.);
    let crop = imageops::resize(&crop, (crop.width() as f32 * scale) as u32, (crop.height() as f32 * scale) as u32, imageops::FilterType::CatmullRom);
    (crop, scale)
}

/// Dark text on white: light pixels, or, once the theme's text color is known, pixels close to
/// it (so white or gold art behind a name drops out).
fn ink(band: &RgbImage, color: Option<[u8; 3]>) -> GrayImage {
    GrayImage::from_fn(band.width(), band.height(), |x, y| {
        let [r, g, b] = band.get_pixel(x, y).0;
        let text = match color {
            Some(color) => [r, g, b].iter().zip(color).map(|(a, b)| (i32::from(*a) - i32::from(b)).abs()).sum::<i32>() < 90,
            None => (u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b)) / 10 > THRESHOLD,
        };
        image::Luma([if text { 0 } else { 255 }])
    })
}

/// The theme's text color: the brightest pixels inside the words Tesseract is surest of.
fn text_color(band: &RgbImage, words: &[Word]) -> Option<[u8; 3]> {
    let (mut sum, mut count) = ([0u64; 3], 0u64);
    for word in words.iter().filter(|word| word.confidence >= 70.) {
        for y in word.top as u32..(word.bottom as u32).min(band.height()) {
            for x in word.left as u32..(word.right as u32).min(band.width()) {
                let [r, g, b] = band.get_pixel(x, y).0;
                if (u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b)) / 10 > THRESHOLD + 15 {
                    sum[0] += u64::from(r);
                    sum[1] += u64::from(g);
                    sum[2] += u64::from(b);
                    count += 1;
                }
            }
        }
    }
    (count > 50).then(|| sum.map(|channel| (channel / count) as u8))
}

/// Lowercase letters and single spaces, accents folded ("Diagrama: Chassi" → "diagrama chassi").
pub fn letters(text: &str) -> String {
    text.chars().map(|char| match char {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'Á' | 'À' | 'Â' | 'Ã' => 'a',
        'é' | 'ê' | 'è' | 'É' | 'Ê' => 'e',
        'í' | 'Í' => 'i',
        'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => 'o',
        'ú' | 'ü' | 'Ú' => 'u',
        'ç' | 'Ç' => 'c',
        other => other,
    }).filter(|char| char.is_ascii_alphabetic() || char.is_whitespace()).collect::<String>()
        .split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Edits to find `name` anywhere inside `text` (junk read around the name is free).
fn distance_within(name: &str, text: &str) -> usize {
    let text: Vec<char> = text.chars().collect();
    let mut row = vec![0; text.len() + 1];
    for (i, letter) in name.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, read) in text.iter().enumerate() {
            let current = row[j + 1];
            row[j + 1] = (previous + usize::from(letter != *read)).min(row[j] + 1).min(current + 1);
            previous = current;
        }
    }
    row.into_iter().min().unwrap_or(name.len())
}

/// A name the reader may find: its text in one language and the reward it means.
pub struct Candidate {
    pub text: String,
    pub reward: String,
}

impl Candidate {
    pub fn new(text: &str, reward: &str) -> Self {
        Self { text: letters(text), reward: reward.to_owned() }
    }
}

/// How well `name` is found in `read` (0–1): as written, or word by word in any order, since a
/// translation may order the words differently.
fn similarity(name: &str, read: &str) -> f32 {
    let whole = 1. - distance_within(name, read) as f32 / name.len().max(1) as f32;
    let words: Vec<&str> = name.split(' ').collect();
    let found: f32 = words.iter().map(|word| (1. - distance_within(word, read) as f32 / word.len().max(1) as f32).max(0.) * word.len() as f32).sum();
    let letters: usize = words.iter().map(|word| word.len()).sum();
    whole.max(found / letters.max(1) as f32 - 0.05)
}

/// The reward closest to what was read, with its similarity (0–1). Longer names win ties, so
/// "Hydroid Prime Chassis Blueprint" beats "Hydroid Prime Blueprint".
pub fn closest<'a>(read: &str, candidates: &'a [Candidate]) -> Option<(&'a str, f32)> {
    let read = letters(read);
    if read.len() < 4 {
        return None;
    }
    let scored: Vec<(&Candidate, f32)> = candidates.iter().map(|candidate| (candidate, similarity(&candidate.text, &read))).collect();
    let (best, score) = scored.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1).then(a.0.text.len().cmp(&b.0.text.len())))?;
    // Another reward almost as close makes the read ambiguous, unless its name is just a shorter
    // form of the best one ("Hydroid Prime Blueprint" inside "Hydroid Prime Chassis Blueprint",
    // "Fang Prime Handle" inside "Sarofang Prime Handle").
    let words: Vec<&str> = best.text.split(' ').collect();
    let rival = scored.iter().any(|(other, other_score)| other.reward != best.reward && *other_score > score - AMBIGUOUS
        && !other.text.split(' ').all(|word| words.contains(&word)) && !best.text.contains(other.text.as_str()));
    if rival {
        return None;
    }
    // The words that tell the best apart from the next closest reward ("blade" vs "hilt") must
    // be on the card, and read at least as well as the other reward's own words.
    let evidence = |word: &str| (1. - distance_within(word, &read) as f32 / word.len().max(1) as f32).max(0.);
    if let Some((next, _)) = scored.iter().filter(|(other, _)| other.reward != best.reward).max_by(|a, b| a.1.total_cmp(&b.1)) {
        let theirs: Vec<&str> = next.text.split(' ').collect();
        let ours = words.iter().filter(|word| !theirs.contains(word)).map(|word| evidence(word)).fold(f32::MAX, f32::min);
        let others = theirs.iter().filter(|word| !words.contains(word)).map(|word| evidence(word)).fold(0., f32::max);
        if ours != f32::MAX && (ours < 0.6 || ours < others) {
            return None;
        }
    }
    Some((best.reward.as_str(), score))
}

/// How close in similarity two different rewards may be before a read counts as ambiguous.
const AMBIGUOUS: f32 = 0.05;

/// Minimum similarity to trust a name.
const TRUST: f32 = 0.7;

/// A card read on the screen: the reward and the x of its center in the image.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub reward: String,
    pub center: f32,
}

/// Reads the reward cards in the game's order, wherever they are and however many (1–4).
/// A card whose name is uncertain keeps its place with an empty reward.
pub fn read_rewards(image: &RgbImage, ocr: &mut Ocr, candidates: &[Candidate]) -> Vec<Reading> {
    let (band, scale) = band(image);
    let words = ocr.words(&ink(&band, None));
    let color = text_color(&band, &words);
    let band = ink(&band, color);
    let gap = 0.012 * image.height() as f32 * scale;
    let debug = std::env::var_os("LINUXFRAME_OCR_DEBUG");
    if let Some(dir) = &debug {
        let _ = band.save(Path::new(dir).join("faixa.png"));
    }
    // The words say where the cards are. The game centers its cards on the screen with even
    // spacing, so the cards sit on a grid; each card is then read again as a block over its
    // whole width, which catches words the scattered read missed.
    let groups: Vec<(f32, f32)> = cards(words, gap).iter().map(|group| {
        (group.iter().map(|word| word.left).fold(f32::MAX, f32::min), group.iter().map(|word| word.right).fold(f32::MIN, f32::max))
    }).collect();
    let (centers, spacing, fits) = grid(&groups.iter().map(|(left, right)| (left + right) / 2.).collect::<Vec<_>>(), band.width() as f32, CARD * image.height() as f32 * scale);
    let mut readings = centers.into_iter().enumerate().map(|(index, center)| {
        let (from, to) = if fits {
            ((center - spacing / 2.).max(0.) as u32, ((center + spacing / 2.) as u32).min(band.width()))
        } else {
            let (left, right) = groups[index];
            ((left - gap).max(0.) as u32, ((right + gap) as u32).min(band.width()))
        };
        let text = ocr.block(&imageops::crop_imm(&band, from, 0, to.saturating_sub(from), band.height()).to_image());
        let found = closest(&text, candidates);
        if debug.is_some() {
            eprintln!("{:.0}: {text:?} -> {found:?} (cor {color:?})", center / scale);
        }
        let reward = found.filter(|(_, score)| *score >= TRUST).map_or_else(String::new, |(reward, _)| reward.to_owned());
        Reading { reward, center: center / scale }
    }).collect::<Vec<_>>();
    // The game shows at most 4 cards: with more groups, the unread ones are noise.
    if readings.len() > 4 {
        readings.retain(|reading| !reading.reward.is_empty());
    }
    readings
}

/// Card slots on the game's grid: the game centers its 1–4 cards in `width`, evenly spaced.
/// Tries every card count and the spacings the groups suggest (around `usual`), and keeps the
/// grid that places every group read with the fewest empty slots. Empty slots are cards whose
/// name was not read. Returns the slots, their spacing and whether a grid fit; without a fit,
/// the groups' own centers.
fn grid(found: &[f32], width: f32, usual: f32) -> (Vec<f32>, f32, bool) {
    if found.is_empty() {
        return (Vec::new(), usual, false);
    }
    let mut spacings = vec![usual];
    for (index, a) in found.iter().enumerate() {
        for b in &found[index + 1..] {
            spacings.extend((1..=3).map(|k| (b - a).abs() / k as f32).filter(|spacing| *spacing > usual * 0.85 && *spacing < usual * 1.35));
        }
    }
    let mut best: Option<((usize, f32, usize), Vec<f32>, f32)> = None;
    for &spacing in &spacings {
        for count in 1..=4_usize {
            let cells: Vec<f32> = (0..count).map(|index| width / 2. + (index as f32 - (count as f32 - 1.) / 2.) * spacing).collect();
            let mut used = vec![false; count];
            let mut deviation = 0.;
            let fits = found.iter().all(|read| {
                let (cell, distance) = cells.iter().enumerate().map(|(cell, center)| (cell, (read - center).abs()))
                    .min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, f32::MAX));
                used[cell] = true;
                deviation += distance / spacing;
                distance < spacing * 0.35
            });
            let score = (used.iter().filter(|used| !**used).count(), deviation, count);
            if fits && best.as_ref().is_none_or(|(best, ..)| score.0 < best.0 || score.0 == best.0 && (score.1 < best.1 - 0.05 || (score.1 - best.1).abs() <= 0.05 && score.2 < best.2)) {
                best = Some((score, cells, spacing));
            }
        }
    }
    match best {
        Some((_, cells, spacing)) => (cells, spacing, true),
        None => (found.to_vec(), usual, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(left: f32, top: f32, text: &str) -> Word {
        Word { left, top, right: left + text.len() as f32 * 10., bottom: top + 20., text: text.to_owned(), confidence: 90. }
    }

    #[test]
    fn cards_snap_to_the_centered_grid() {
        // Three cards 250 px apart on a 1920 px band; the middle one was read off-center.
        let slots = |found: &[f32], width: f32, usual: f32| grid(found, width, usual).0;
        assert_eq!(slots(&[710., 940., 1210.], 1920., 250.), [710., 960., 1210.]);
        assert_eq!(slots(&[930.], 1920., 250.), [960.], "one card sits at the center");
        assert_eq!(slots(&[100., 1500.], 1920., 250.), [100., 1500.], "not a centered pair: keep what was read");
        // A card's name split in two groups (355, 451) and every slot of four cards kept.
        assert_eq!(slots(&[355., 451., 617., 822., 1029.], 1440., 205.), [412.5, 617.5, 822.5, 1027.5]);
        // Only the last of four cards read: only four cards put a slot there, so the other three stay unread.
        assert_eq!(slots(&[1027.], 1440., 205.), [412.5, 617.5, 822.5, 1027.5]);
    }

    #[test]
    fn words_are_grouped_by_card() {
        // Two-line name on the first card, one line on the second, 60 px apart.
        let words = vec![word(110., 30., "Prime"), word(20., 0., "Sevagoth"), word(110., 0., "Prime"), word(0., 30., "Neuroptics"), word(170., 30., "Blueprint"),
            word(320., 30., "Titania"), word(400., 30., "Prime")];
        let groups = cards(words, 15.);
        let texts: Vec<String> = groups.iter().map(|group| group.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ")).collect();
        assert_eq!(texts, ["Sevagoth Prime Neuroptics Prime Blueprint", "Titania Prime"]);
    }

    #[test]
    fn reward_title_is_read_with_spaced_letters() {
        assert!(is_reward_title("V O I D  F I S S U R E / R E W A R D S"));
        assert!(is_reward_title("RECOMPENSAS DA FENDA"));
        assert!(!is_reward_title("NAVIGATION"));
        assert!(!is_reward_title("Starting Titan (Saturn) - Meso Fissure"));
        assert!(!is_reward_title("Iniciando Mot (Vazio) - Fenda Axi"));
    }

    #[test]
    fn names_match_despite_ocr_noise() {
        let candidates = [
            Candidate::new("Hydroid Prime Chassis Blueprint", "hydroid prime chassis blueprint"),
            Candidate::new("Hydroid Prime: Chassi (Diagrama)", "hydroid prime chassis blueprint"),
            Candidate::new("Hydroid Prime Blueprint", "hydroid prime blueprint"),
            Candidate::new("Hydroid Prime (Diagrama)", "hydroid prime blueprint"),
            Candidate::new("Forma Blueprint", "forma blueprint"),
        ];
        assert_eq!(closest("Hydroid Prime Chassis\nB1ueprint", &candidates).unwrap().0, "hydroid prime chassis blueprint");
        assert_eq!(closest("Forrna Blueprint", &candidates).unwrap().0, "forma blueprint");
        assert_eq!(closest("Diagrama: Chassi do Hydroid Prime", &candidates).unwrap().0, "hydroid prime chassis blueprint", "other word order");
        assert_eq!(closest("Hydroid Prime: Chássi\n(Diagrama)", &candidates).unwrap().0, "hydroid prime chassis blueprint");
        assert!(closest("ab", &candidates).is_none());
        let twins = [Candidate::new("Akstiletto Prime Barrel", "akstiletto prime barrel"), Candidate::new("Akstiletto Prime Receiver", "akstiletto prime receiver")];
        assert!(closest("Akstiletto Prime", &twins).is_none(), "two parts equally close: unknown");
        let parts = [Candidate::new("Nikana Prime Blade", "nikana prime blade"), Candidate::new("Nikana Prime Hilt", "nikana prime hilt"),
            Candidate::new("Forma Blueprint", "forma blueprint"), Candidate::new("Gram Prime Blueprint", "gram prime blueprint")];
        assert_eq!(closest("Nikana Prime B1ade", &parts).unwrap().0, "nikana prime blade");
        assert!(closest("Nikana Prime", &parts).is_none(), "the telling word is missing: unknown, not a guess");
        assert!(closest("rme Blueprint", &parts).is_none(), "neither Forma nor Gram is on the card");
        let fangs = [Candidate::new("Fang Prime Handle", "fang prime handle"), Candidate::new("Sarofang Prime Handle", "sarofang prime handle"),
            Candidate::new("Sarofang Prime Blade", "sarofang prime blade")];
        assert_eq!(closest("Sarofang Prime Handle", &fangs).unwrap().0, "sarofang prime handle", "a name inside a longer one");
        assert_eq!(closest("Fang Prime Handle", &fangs).unwrap().0, "fang prime handle");
    }
}

/// Tesseract really loads and reads (on Windows: the DLLs and tessdata next to the test program).
#[cfg(test)]
#[test]
#[ignore = "needs Tesseract installed"]
fn ocr_reads_the_reward_title() {
    let title = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/reward-title.png")).unwrap().to_rgb8();
    let mut ocr = Ocr::new().expect("Tesseract loads");
    assert!(shows_reward_title(&title, &mut ocr));
}
