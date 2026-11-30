mod art;
mod card_layout;
mod catalog;
mod design;
mod diag;
mod guide_sources;
mod guides;
mod farm;
mod farm_view;
mod feedback;
mod combos;
mod history;
mod install;
mod market;
mod market_view;
mod mod_filter;
mod pricing;
mod locale;
mod profile;
mod profile_data;
// shortcut: only the study tool and the tests use it until the Routes page exists.
#[allow(dead_code)]
mod overlay;
mod reward_screen;
mod rewards;
mod routes;
mod stats;
mod tray;
mod wiki;
mod wfm;

use art::Art;
use catalog::{Account, Item, Presence, Section};
use clap::{Parser, ValueEnum};
use design::*;
use locale::Language;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32, Context, CursorIcon, Frame, Layout,
    Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui, ViewportCommand,
};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// State of the collector the app runs in the background on the `--inventory` file.
#[derive(Clone, PartialEq)]
enum Live {
    Off,
    Waiting,
    Connected,
    /// The background recorder (`--record`) follows the game; the app only reads the file.
    Background,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
enum Filter {
    #[default]
    All,
    Owned,
    Missing,
}

impl Filter {
    fn accepts(self, presence: Presence) -> bool {
        match self {
            Self::All => true,
            Self::Owned => matches!(presence, Presence::Owned(_)),
            Self::Missing => presence == Presence::Missing,
        }
    }
}

#[derive(Parser)]
#[command(about = "Inventário do LinuxFrame para Warframe no Linux.")]
struct Args {
    /// Snapshot JSON exportado pelo coletor LinuxFrame.
    #[arg(long)]
    inventory: Option<PathBuf>,
    /// Diretório local de cache das imagens públicas.
    #[arg(long)]
    art_dir: Option<PathBuf>,
    /// Aba inicial do inventário.
    #[arg(long, default_value = "frames")]
    section: String,
    /// Filtro inicial da grade.
    #[arg(long, value_enum, default_value = "all")]
    filter: Filter,
    /// Interface language. Defaults to the saved preference.
    #[arg(long, value_enum)]
    language: Option<Language>,
    #[arg(long, hide = true)]
    settings: bool,
    #[arg(long, hide = true)]
    statistics: bool,
    #[arg(long, hide = true)]
    farm: bool,
    #[arg(long, hide = true)]
    market: bool,
    /// Runs without a window: follows the game and records every sync in the history.
    #[arg(long)]
    record: bool,
    /// Local history database (default: ~/.local/share/linuxframe/linuxframe.sqlite).
    #[arg(long, hide = true)]
    database: Option<PathBuf>,
    /// Salva uma captura do próprio app e encerra.
    #[arg(long, hide = true)]
    preview: Option<PathBuf>,
    #[arg(long, hide = true)]
    item: Option<String>,
    /// Draws the reward assistant over this reward screen screenshot instead of the app (calibration).
    #[arg(long, hide = true)]
    backdrop: Option<PathBuf>,
    /// Reads the reward names from a screenshot of the reward screen and exits (calibration).
    #[arg(long, hide = true)]
    read_rewards: Option<PathBuf>,
    #[arg(long, hide = true, value_enum, default_value = "summary")]
    profile: profile::Tab,
    /// Installs this binary with a menu entry and icon in your home folder (~/.local), copying
    /// the `--inventory` and `--art-dir` given, and exits.
    #[arg(long)]
    install: bool,
    /// Rank of the mod opened with `--item`, for previews.
    #[arg(long, hide = true)]
    rank: Option<u8>,
}

#[derive(Clone, Copy, Default)]
struct Counts {
    owned: usize,
    missing: usize,
    unknown: usize,
}

impl Counts {
    fn add(&mut self, presence: Presence) {
        match presence {
            Presence::Owned(_) => self.owned += 1,
            Presence::Missing => self.missing += 1,
            Presence::Unknown => self.unknown += 1,
        }
    }

    fn total(self) -> usize {
        self.owned + self.missing + self.unknown
    }
}

struct Preview {
    destination: PathBuf,
    started: Instant,
    requested: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Page {
    Inventory,
    Farm,
    Statistics,
    Market,
    Settings,
}

struct LinuxFrame {
    theme: ThemeArt,
    language: Language,
    page: Page,
    settings_error: bool,
    items: Vec<Item>,
    visible: Vec<usize>,
    sections: Vec<Counts>,
    section: Section,
    filter: Filter,
    /// Game-style category and order, used in the Mods section.
    mod_category: mod_filter::Category,
    mod_sort: mod_filter::Sort,
    sort_descending: bool,
    search: String,
    count: Counts,
    focus: Option<usize>,
    details_open: bool,
    tab: profile::Tab,
    profile_item: Option<String>,
    market_options: profile::MarketOptions,
    /// Rank picked for the mod open in the details panel (`None`: maximum).
    mod_rank: Option<u8>,
    market: market::Market,
    wiki: wiki::Wiki,
    scroll_revision: u64,
    art: Art,
    file: Option<PathBuf>,
    modified: Option<SystemTime>,
    next_poll: Instant,
    account_loaded: bool,
    live: Arc<Mutex<Live>>,
    synced: Option<i64>,
    history: Option<history::History>,
    pricing: pricing::Pricing,
    /// Statistics page contents, rebuilt when the inventory or a price changes.
    stats: Option<stats::Data>,
    farm: farm::Farm,
    farm_page: farm_view::FarmPage,
    assistant: overlay::Assistant,
    combos: combos::Combos,
    /// The Warframe of the active loadout, from the inventory.
    warframe: Option<String>,
    /// Requests from the tray icon; `None` without a tray, and closing then quits.
    tray: Option<Arc<std::sync::atomic::AtomicU8>>,
    /// The player chose to quit from the tray: the close is not turned into hiding.
    quitting: bool,
    /// Diagnostics: frame times (ms) since the last summary, when it was, and the last error logged.
    frames: Vec<f32>,
    summary_at: Instant,
    error_logged: Option<String>,
    /// Account quantity by canonical id, from the last snapshot.
    stock: std::collections::HashMap<String, u64>,
    /// Ids of catalog items the snapshot did not cover, and whether it covered the blueprints.
    unsure: std::collections::HashSet<String>,
    recipes_covered: bool,
    /// Mastery affinity by item (`XPInfo`).
    xp: std::collections::HashMap<String, u64>,
    /// Relic rewards and farmable items were queued for pricing once the drop tables loaded.
    farm_priced: bool,
    /// Credits, platinum and Endo from the snapshot when it has them, plus the ducats item.
    currencies: std::collections::BTreeMap<String, u64>,
    error: Option<String>,
    preview: Option<Preview>,
    /// Text of the problem report while its window is open.
    report: Option<String>,
    /// Item catalog downloaded after the build (WFCD), newest first over the built-in one.
    catalog: Option<Vec<u8>>,
    catalog_updates: Option<std::sync::mpsc::Receiver<Vec<u8>>>,
    /// warframe.market account, started the first time the Market page opens.
    account: Option<wfm::Account>,
    market_page: market_view::Page,
    /// Image cache folder, and its file count and size once measured on the Settings page.
    art_dir: PathBuf,
    art_usage: Option<(usize, u64)>,
}

fn section_index(value: Section) -> usize {
    Section::LIST.iter().position(|section| *section == value).unwrap_or_default()
}

const CATALOG_DOCUMENT: &str = "catalogo-wfcd";

/// Once a day, asks WFCD for a newer item catalog (same fields as the built-in one) and keeps
/// it in the database, so items added by game updates show up without a new LinuxFrame.
fn update_catalog(database: PathBuf, ctx: Context) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (send, receive) = std::sync::mpsc::channel();
    let _ = thread::Builder::new().name("catalogo".into()).spawn(move || {
        let Ok(history) = history::History::open(&database) else { return };
        let saved = history.document(CATALOG_DOCUMENT);
        let now = pricing::now();
        if saved.as_ref().is_some_and(|(_, _, fetched)| now - fetched < 24 * 60 * 60) {
            return;
        }
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).build().into();
        let mut request = agent.get("https://api.warframestat.us/items/")
            .query("language", "pt").query("only", "name,uniqueName,type,imageName,category,tradable")
            .header("User-Agent", "LinuxFrame/0.1 (desktop inventory; +https://github.com/mnstechbr/LinuxFrame)")
            .header("Accept-Language", "pt");
        if let Some(etag) = saved.as_ref().and_then(|(_, etag, _)| etag.as_deref()) {
            request = request.header("If-None-Match", etag);
        }
        match request.call() {
            // Not modified: the saved copy is current.
            Ok(response) if response.status() == 304 => {
                let _ = history.touch_document(CATALOG_DOCUMENT, now);
            }
            Ok(mut response) => {
                let etag = response.headers().get("etag").and_then(|value| value.to_str().ok()).map(str::to_owned);
                let Ok(body) = response.body_mut().with_config().limit(32 * 1024 * 1024).read_to_vec() else { return };
                if catalog::valid_source(&body) && history.set_document(CATALOG_DOCUMENT, &body, etag.as_deref(), now).is_ok() {
                    let _ = send.send(body);
                    ctx.request_repaint();
                }
            }
            Err(_) => {}
        }
    });
    receive
}

fn home_cache() -> PathBuf {
    if let Some(cache) = std::env::var_os("XDG_CACHE_HOME") {
        PathBuf::from(cache).join("linuxframe")
    } else if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home).join(".cache/linuxframe")
    } else {
        std::env::temp_dir().join("linuxframe")
    }
}

impl LinuxFrame {
    fn new(cc: &eframe::CreationContext<'_>, args: Args) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        install(&cc.egui_ctx);
        let section = Section::from_key(&args.section)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Aba do inventário desconhecida"))?;
        let directory = args.art_dir.unwrap_or_else(|| home_cache().join("images"));
        let language = args.language.unwrap_or_else(locale::load);
        language.install(&cc.egui_ctx);
        let database = args.database.clone().or_else(history::default_path);
        let database_dir = database.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let history = database.as_deref().and_then(|path| history::History::open(path).ok());
        let backdrop = args.backdrop.as_deref().map(image::open).transpose()?.map(|image| image.to_rgb8());
        let prefs = history.as_ref().and_then(|history| history.preference("farm")).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
        let prices = history.as_ref().and_then(|history| history.prices().ok()).unwrap_or_default();
        let combo_prefs = history.as_ref().and_then(|history| history.preference("combos")).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
        let pricing = pricing::Pricing::new(&cc.egui_ctx, database.clone().filter(|_| args.preview.is_none()), prices);
        let catalog = history.as_ref().and_then(|history| history.document(CATALOG_DOCUMENT)).map(|(body, ..)| body).filter(|body| catalog::valid_source(body));
        let catalog_updates = database.clone().filter(|_| args.preview.is_none()).map(|database| update_catalog(database, cc.egui_ctx.clone()));
        let mut this = Self {
            theme: ThemeArt::load(&cc.egui_ctx)?,
            language,
            page: if args.settings { Page::Settings } else if args.statistics { Page::Statistics } else if args.farm { Page::Farm } else if args.market { Page::Market } else { Page::Inventory },
            settings_error: false,
            items: Vec::new(), visible: Vec::new(), sections: vec![Counts::default(); Section::LIST.len()],
            section, filter: args.filter, search: String::new(), count: Counts::default(),
            focus: None, details_open: false, scroll_revision: 0, art: Art::new(&cc.egui_ctx, directory.clone()),
            file: args.inventory, modified: None, next_poll: Instant::now() + Duration::from_secs(2),
            account_loaded: false, live: Arc::new(Mutex::new(Live::Off)), synced: None, history, pricing, stats: None,
            farm: farm::Farm::new(&cc.egui_ctx, home_cache().join("drops"), true),
            farm_page: farm_view::FarmPage::with(prefs),
            tray: (args.preview.is_none() && backdrop.is_none()).then(|| tray::start(&cc.egui_ctx, design::EMBLEM, language)).flatten(), quitting: false, frames: Vec::new(), summary_at: Instant::now(), error_logged: None,
            assistant: overlay::Assistant::new(backdrop),
            combos: combos::Combos::new(combo_prefs),
            warframe: None, farm_priced: false, stock: Default::default(), unsure: Default::default(), recipes_covered: false, xp: Default::default(), currencies: Default::default(), error: None,
            mod_category: mod_filter::Category::All, mod_sort: mod_filter::Sort::Name, sort_descending: false,
            tab: args.profile, profile_item: None, market_options: profile::MarketOptions::default(), mod_rank: None,
            market: market::Market::new(&cc.egui_ctx),
            wiki: wiki::Wiki::new(&cc.egui_ctx),
            preview: args.preview.map(|destination| Preview { destination, started: Instant::now(), requested: false }),
            report: None,
            catalog,
            catalog_updates,
            account: None,
            market_page: market_view::Page::default(),
            art_dir: directory.clone(),
            art_usage: None,
        };
        this.reload();
        if let (Some(file), None) = (this.file.clone(), &this.preview) {
            this.start_collector(file, cc.egui_ctx.clone(), lock_path(database_dir.as_deref()));
        }
        if this.items.is_empty() {
            return Err(io::Error::other(this.error.unwrap_or_else(|| "Catálogo vazio.".into())).into());
        }
        if let Some(name) = args.item {
            if args.farm {
                this.farm_page.search.clone_from(&name);
                let currency = [("credits", Currency::Credits), ("platinum", Currency::Platinum), ("endo", Currency::Endo), ("ducats", Currency::Ducats)]
                    .into_iter().find(|(key, _)| name.eq_ignore_ascii_case(key));
                if let Some((_, currency)) = currency {
                    this.farm_page.selected = Some(farm_view::Target::Currency(currency));
                    return Ok(this);
                }
            }
            let found = this.items.iter().position(|item| item.name.eq_ignore_ascii_case(&name));
            if found.is_none() && args.farm {
                // Parts and resources outside the catalog: pick them by their guide name.
                let id = profile::data().ok().and_then(|data| {
                    let titled = data.guides.iter().find(|(_, guide)| guide.wiki_title.as_deref().is_some_and(|title| title.eq_ignore_ascii_case(&name)));
                    let part = data.guides.iter().find(|(id, guide)| id.contains("/Recipes/")
                        && guide.drops.iter().any(|drop| drop.reward.eq_ignore_ascii_case(&name) || drop.reward.eq_ignore_ascii_case(&format!("{name} Blueprint"))));
                    titled.or(part).map(|(id, _)| id.clone())
                });
                this.farm_page.selected = id.map(farm_view::Target::Item);
                return Ok(this);
            }
            let index = found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("Item desconhecido: {name}")))?;
            this.section = this.items[index].section;
            this.focus = Some(index);
            this.details_open = true;
            this.profile_item = this.items[index].ids.first().cloned();
            this.farm_page.selected = Some(farm_view::Target::Item(profile_data::item_key(&this.items[index].ids[0])));
            this.mod_rank = args.rank;
            this.rebuild(true);
        }
        Ok(this)
    }

    fn reload(&mut self) {
        let selected = self.focus.and_then(|index| self.items.get(index)).map(|item| item.ids[0].clone());
        let state = self.file.as_deref().filter(|file| file.exists()).map(Account::load);
        let account = match state {
            Some(Ok(account)) => {
                self.account_loaded = true;
                self.error = None;
                account
            }
            Some(Err(error)) => {
                self.error = Some(format!("{} {error}", self.language.text("Falha ao ler o snapshot.", "Could not read the snapshot.")));
                if self.account_loaded {
                    return;
                }
                Account::default()
            }
            None => Account::default(),
        };
        self.currencies = balances_of(&account);
        self.stock.clone_from(account.stock());
        self.xp.clone_from(&account.xp);
        self.synced = account.synced;
        self.warframe.clone_from(&account.warframe);
        match catalog::load(&account, self.language, self.catalog.as_deref().unwrap_or(catalog::BUILT_IN)) {
            Ok(items) => {
                self.unsure = items.iter().filter(|item| item.status == Presence::Unknown)
                    .flat_map(|item| item.ids.iter().map(|id| profile_data::item_key(id))).collect();
                self.recipes_covered = account.groups.contains("Recipes");
                self.items = items;
            }
            Err(error) => {
                self.error = Some(format!("{} {error}", self.language.text("Falha ao ler o catálogo.", "Could not read the catalog.")));
                return;
            }
        }
        self.modified = self.file.as_ref().and_then(|file| file.metadata().ok()?.modified().ok());
        self.sections.fill(Counts::default());
        for item in &self.items {
            self.sections[0].add(item.status);
            self.sections[section_index(item.section)].add(item.status);
        }
        self.focus = selected.as_ref().and_then(|id| self.items.iter().position(|item| &item.ids[0] == id));
        if let (Some(history), Some(time), true) = (self.history.as_mut(), account.synced, self.account_loaded) {
            if let Err(error) = history.record(&account.revision, time, &self.currencies, account.stock(), &history::Coverage { group_of: &account.group_of, complete: &account.groups }) {
                self.error = Some(format!("{} {error}", self.language.text("Falha ao gravar o histórico.", "Could not save the history.")));
            }
        }
        self.stats = None;
        self.farm_page.gains = None;
        self.refresh_prices();
        self.rebuild(false);
        // Reading the snapshot and the catalog leaves freed heap behind; hand it back.
        // SAFETY: malloc_trim only releases free memory.
        unsafe {
            libc::malloc_trim(0);
        }
    }

    /// Queues prices for the account's tradeable items first, then for every mod (for the
    /// price sort). Fresh cached prices are skipped.
    fn refresh_prices(&mut self) {
        let owned = self.items.iter().filter(|item| matches!(item.status, Presence::Owned(_)) && item.tradable == Some(true));
        let mods = self.items.iter().filter(|item| item.section == Section::Mods);
        let mut seen = std::collections::HashSet::new();
        let tables = self.farm.tables();
        // Relic rewards and their sets next, so the reward assistant has prices ready.
        let rewards = tables.as_deref().map(rewards::price_candidates).unwrap_or_default();
        let farm = tables.as_deref().map(farm_view::price_candidates).unwrap_or_default();
        let queries = owned.filter_map(market_query).chain(rewards).chain(farm).chain(mods.filter_map(market_query))
            .filter(|query| seen.insert(query.slug().to_owned())).collect();
        self.pricing.refresh(queries);
    }

    fn price(&self, item: &Item) -> Option<f64> {
        self.pricing.prices.get(market_query(item)?.slug())?.sell
    }

    fn statistics_data(&self) -> stats::Data {
        let names: std::collections::HashMap<String, &str> = self.items.iter()
            .flat_map(|item| item.ids.iter().map(move |id| (profile_data::item_key(id), item.name.as_str()))).collect();
        let name = |id: &str| stats::currency_name(id, self.language).map(str::to_owned)
            .or_else(|| names.get(&profile_data::item_key(id)).map(|name| (*name).to_owned()))
            .unwrap_or_else(|| id.rsplit('/').next().unwrap_or(id).to_owned());
        let history = self.history.as_ref();
        let mut value = stats::Value { round: self.pricing.round, ..stats::Value::default() };
        let mut holdings = Vec::new();
        for item in self.items.iter().filter(|item| item.tradable == Some(true)) {
            let (Presence::Owned(quantity), Some(query)) = (item.status, market_query(item)) else { continue };
            value.tradeable += 1;
            if let Some(unit) = self.pricing.prices.get(query.slug()).and_then(|price| price.sell) {
                value.priced += 1;
                value.total += unit * quantity as f64;
                holdings.push((item.name.clone(), quantity, unit));
            }
        }
        holdings.sort_by(|a, b| (b.2 * b.1 as f64).total_cmp(&(a.2 * a.1 as f64)));
        holdings.truncate(10);
        value.top = holdings;
        let mut mastery = stats::Mastery::default();
        for item in &self.items {
            let Some((unit, cap)) = item.mastery() else { continue };
            let xp = item.ids.iter().filter_map(|id| self.xp.get(&profile_data::item_key(id))).copied().max().unwrap_or_default();
            let rank = catalog::rank(xp, unit, cap);
            mastery.points += rank * unit / 5;
            mastery.maxed += usize::from(rank == cap);
            if rank < cap {
                mastery.missing += 1;
                if matches!(item.status, Presence::Owned(_)) {
                    mastery.to_level.push((item.name.clone(), rank, cap, (cap - rank) * unit / 5));
                }
            }
        }
        mastery.to_level.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(&b.0)));
        stats::Data {
            mastery,
            sets: rewards::set_sales(&self.stock, &self.pricing.prices),
            syncs: history.and_then(|history| history.syncs(60).ok()).unwrap_or_default(),
            changes: history.and_then(|history| history.changes(80).ok()).unwrap_or_default().into_iter()
                .map(|change| (change.time, name(&change.item), change.delta)).collect(),
            collection: Section::LIST.iter().skip(1).map(|section| {
                let counts = self.sections[section_index(*section)];
                (*section, counts.owned, counts.owned + counts.missing)
            }).filter(|(_, _, total)| *total > 0).collect(),
            value,
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let lang = self.language;
        ui.spacing_mut().item_spacing.y = 7.;
        for (page, label) in [
            (Page::Inventory, lang.text("Inventário", "Inventory")),
            (Page::Farm, "Farm"),
            (Page::Statistics, lang.text("Estatísticas", "Statistics")),
            (Page::Market, lang.text("Mercado", "Market")),
            (Page::Settings, lang.text("Configurações", "Settings")),
        ] {
            let active = page == self.page;
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel, true, active, label,
            ));
            let color = if active || response.has_focus() { TEAL } else { MUTED };
            if active || response.hovered() || response.has_focus() {
                let fill = if active { Color32::from_rgb(67, 37, 96) } else { RAIL };
                panel(ui.painter(), rect, fill, if active { TEAL } else { LINE }, 7);
            }
            let icon = pos2(rect.left() + 16., rect.center().y);
            if page == Page::Inventory {
                glyph(ui.painter(), icon, 8., Section::All, color);
            } else if page == Page::Farm {
                // Pickaxe: handle and curved head.
                let p = ui.painter();
                p.line_segment([icon + vec2(-6., 7.), icon + vec2(4., -3.)], Stroke::new(2.0_f32, color));
                p.add(egui::Shape::line(vec![icon + vec2(-3., -7.), icon + vec2(2., -6.5), icon + vec2(6., -3.), icon + vec2(7.5, 2.)], Stroke::new(2.4_f32, color)));
            } else if page == Page::Statistics {
                for (x, height) in [(-5., 6.), (0., 11.), (5., 8.)] {
                    let bottom = icon + vec2(x, 6.);
                    ui.painter().rect_filled(Rect::from_min_max(bottom + vec2(-1.8, -height), bottom + vec2(1.8, 0.)), 0., color);
                }
            } else if page == Page::Market {
                currency_glyph(ui.painter(), icon, 7., Currency::Platinum);
            } else {
                for (y, x) in [(-5., -2.), (0., 3.), (5., -3.)] {
                    let row = icon + vec2(0., y);
                    ui.painter().line_segment([row + vec2(-7., 0.), row + vec2(7., 0.)], Stroke::new(1.0_f32, color));
                    ui.painter().rect_filled(Rect::from_center_size(row + vec2(x, 0.), vec2(3.8, 3.8)), 0., color);
                }
            }
            ui.painter().text(pos2(rect.left() + 32., rect.center().y), Align2::LEFT_CENTER,
                label, pixel(13.), if active { INK } else { color });
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.page = page;
            }
        }
        // Help the project: report a problem (a GitHub issue) or donate.
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            let link = |ui: &mut Ui, text: &str, color: Color32| {
                ui.add(egui::Button::new(RichText::new(text).size(12.).color(color)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, LINE)).min_size(vec2(ui.available_width(), 30.)))
                    .on_hover_cursor(CursorIcon::PointingHand)
            };
            if link(ui, lang.text("Apoie o projeto", "Support the project"), AMBER).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(feedback::DONATE));
            }
            if link(ui, lang.text("Encontrou um problema?", "Found a problem?"), MUTED).clicked() {
                self.report = Some(String::new());
            }
        });
    }

    fn market_page(&mut self, ui: &mut Ui) {
        let account = self.account.get_or_insert_with(|| wfm::Account::new(ui.ctx()));
        let mut sellable: Vec<market_view::Sellable> = self.items.iter().filter(|item| item.tradable == Some(true)).filter_map(|item| {
            let Presence::Owned(quantity) = item.status else { return None };
            let query = market_query(item)?;
            let max_rank = profile::data().ok()?.listing(item).into_iter().find(|listing| listing.slug == query.slug()).and_then(|listing| listing.max_rank);
            let price = self.pricing.prices.get(query.slug()).and_then(|price| price.sell);
            // Relics are listed per refinement the account holds; the price is the intact one's.
            let refined: Vec<market_view::Sellable> = item.refinements.iter().filter_map(|(level, presence)| match presence {
                Presence::Owned(count) if *count > 0 => Some((item.name.clone(), *count, price.filter(|_| *level == 0), query.slug().to_owned(), max_rank, profile::RELIC_SUBTYPES.get(*level).copied())),
                _ => None,
            }).collect();
            Some(if refined.is_empty() { vec![(item.name.clone(), quantity, price, query.slug().to_owned(), max_rank, None)] } else { refined })
        }).flatten().collect();
        sellable.sort_by(|a, b| b.2.unwrap_or_default().total_cmp(&a.2.unwrap_or_default()).then_with(|| a.0.cmp(&b.0)));
        market_view::show(ui, &mut self.market_page, account, &sellable, self.language);
    }

    fn farm_page(&mut self, ui: &mut Ui) {
        let (tables, world) = (self.farm.tables(), self.farm.world());
        if tables.is_some() && !self.farm_priced {
            self.farm_priced = true;
            self.refresh_prices();
        }
        if let Some(target) = self.farm_page.selected.clone().filter(|target| self.farm_page.gains.as_ref().is_none_or(|(cached, _)| cached != target)) {
            let keys = farm_view::history_keys(&target, &self.items);
            let gains = self.history.as_ref().and_then(|history| history.pace(&keys, 3600).ok());
            self.farm_page.gains = Some((target, gains));
        }
        let mut sell: Vec<(String, u64, f64)> = self.items.iter().filter(|item| item.tradable == Some(true)).filter_map(|item| {
            let Presence::Owned(quantity) = item.status else { return None };
            Some((item.name.clone(), quantity, self.price(item)?))
        }).collect();
        sell.sort_by(|a, b| b.2.total_cmp(&a.2));
        sell.truncate(8);
        let status = self.farm.status.lock().map(|status| status.clone()).unwrap_or_default();
        let view = farm_view::View {
            items: &self.items, stock: &self.stock, loaded: self.account_loaded, tables: tables.as_deref(), world: world.as_deref(), status, lang: self.language, sell: &sell,
            prices: &self.pricing.prices, prefs: self.farm_page.prefs,
        };
        if farm_view::show(ui, &mut self.farm_page, &view) {
            if let (Some(history), Ok(json)) = (&self.history, serde_json::to_string(&self.farm_page.prefs)) {
                let _ = history.set_preference("farm", &json);
            }
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        let lang = self.language;
        ui.add_space(12.);
        ui.label(RichText::new(lang.text("Configurações", "Settings")).font(pixel(37.)));
        ui.add_space(24.);
        Frame::new().fill(RAIL).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(9)
            .inner_margin(Margin::same(20)).show(ui, |ui| {
                ui.set_width(ui.available_width().min(505.));
                ui.label(RichText::new(lang.text("Idioma do LinuxFrame", "LinuxFrame language")).font(pixel(23.)));
                ui.add_space(4.);
                ui.label(RichText::new(lang.text(
                    "Escolha o idioma da interface e dos nomes do catálogo. O idioma do Warframe pode ser diferente.",
                    "Choose the interface and catalog language. Warframe can use a different language.",
                )).color(MUTED));
                ui.add_space(13.);
                let mut selected = lang;
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut selected, Language::Pt, RichText::new("Português (Brasil)").font(pixel(15.)));
                    ui.selectable_value(&mut selected, Language::En, RichText::new("English").font(pixel(15.)));
                });
                if selected != lang {
                    self.language = selected;
                    selected.install(ui.ctx());
                    self.settings_error = locale::save(selected).is_err();
                    self.reload();
                }
                if self.settings_error {
                    ui.label(RichText::new(self.language.text(
                        "Não foi possível salvar a preferência.",
                        "Could not save the preference.",
                    )).color(AMBER));
                }
            });
        let lang = self.language;
        let section = |ui: &mut Ui, title: &str, contents: &mut dyn FnMut(&mut Ui)| {
            ui.add_space(12.);
            Frame::new().fill(RAIL).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(9).inner_margin(Margin::same(20)).show(ui, |ui| {
                ui.set_width(ui.available_width().min(505.));
                ui.label(RichText::new(title).font(pixel(23.)));
                ui.add_space(6.);
                contents(ui);
            });
        };
        let line = |ui: &mut Ui, label: &str, value: String| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(label).color(MUTED));
                ui.label(RichText::new(value).color(INK));
            });
        };
        // Version: this build against the latest release on GitHub.
        let update = feedback::update(ui.ctx());
        section(ui, lang.text("Versão", "Version"), &mut |ui| {
            line(ui, "LinuxFrame", env!("CARGO_PKG_VERSION").to_owned());
            let (text, color) = match &update {
                feedback::Update::Checking => (lang.text("Verificando se há versão nova…", "Checking for a new version…").to_owned(), MUTED),
                feedback::Update::Current => (lang.text("Você está na versão mais recente.", "You have the latest version.").to_owned(), TEAL),
                feedback::Update::Newer(tag) => (format!("{} {tag}", lang.text("Nova versão disponível:", "New version available:")), AMBER),
                feedback::Update::Unknown => (lang.text("Não foi possível verificar a versão mais recente.", "Could not check for the latest version.").to_owned(), MUTED),
            };
            ui.label(RichText::new(text).color(color));
            if matches!(update, feedback::Update::Newer(_)) {
                ui.hyperlink_to(lang.text("Baixar no GitHub", "Download on GitHub"), format!("{}/releases/latest", feedback::REPOSITORY));
            }
        });
        // Sync: who follows the game and when the inventory last changed.
        let live = self.live.lock().map(|live| live.clone()).unwrap_or(Live::Off);
        let synced = self.synced.and_then(|time| moment_text(time, lang));
        let file = self.file.clone();
        section(ui, lang.text("Sincronização", "Sync"), &mut |ui| {
            line(ui, lang.text("Coletor:", "Collector:"), match &live {
                Live::Connected => lang.text("seguindo o jogo", "following the game").to_owned(),
                Live::Background => lang.text("gravador em segundo plano (serviço linuxframe-coletor)", "background recorder (linuxframe-coletor service)").to_owned(),
                Live::Waiting => lang.text("aguardando o Warframe abrir", "waiting for Warframe").to_owned(),
                Live::Failed(error) => format!("{} {error}", lang.text("indisponível:", "unavailable:")),
                Live::Off => lang.text("desligado", "off").to_owned(),
            });
            line(ui, lang.text("Última sincronização:", "Last sync:"), synced.clone().unwrap_or_else(|| lang.text("ainda nenhuma", "none yet").to_owned()));
            line(ui, lang.text("Inventário:", "Inventory:"), file.as_ref().map_or("—".to_owned(), |file| file.display().to_string()));
        });
        // Prices: how many are cached and a way to fetch them all again.
        let (cached, (round, fetched)) = (self.pricing.prices.len(), self.pricing.round);
        let mut refresh = false;
        section(ui, lang.text("Cotações", "Prices"), &mut |ui| {
            line(ui, lang.text("Em cache:", "Cached:"), format!("{} {}", lang.number(cached as u64), lang.text("itens, cada um vale por 24 horas", "items, each kept for 24 hours")));
            if fetched < round {
                line(ui, lang.text("Atualizando:", "Updating:"), format!("{fetched}/{round}"));
            }
            ui.add_space(6.);
            refresh = ui.button(lang.text("Atualizar todas agora", "Refresh all now")).clicked();
        });
        if refresh {
            for price in self.pricing.prices.values_mut() {
                price.fetched = 0;
            }
            self.refresh_prices();
        }
        // Image cache: thumbnails come back on demand after clearing.
        // Files the app downloaded: all of its own cache folder; in a folder the player chose
        // (--art-dir), only the names the app recorded when it wrote them.
        let own = self.art_dir == home_cache().join("images");
        let recorded = std::fs::read_to_string(self.art_dir.join(art::DOWNLOADED)).unwrap_or_default();
        let names: std::collections::HashSet<&str> = recorded.lines().collect();
        let managed = |entry: &std::fs::DirEntry| entry.file_type().is_ok_and(|kind| kind.is_file()) && entry.file_name().to_str().is_some_and(|name|
            name != art::DOWNLOADED && (own || names.contains(name)));
        let usage = *self.art_usage.get_or_insert_with(|| std::fs::read_dir(&self.art_dir).map(|entries| entries.flatten()
            .filter(|entry| managed(entry)).filter_map(|entry| entry.metadata().ok())
            .fold((0, 0), |(count, bytes), meta| (count + 1, bytes + meta.len()))).unwrap_or_default());
        let mut clear = false;
        section(ui, lang.text("Cache de imagens", "Image cache"), &mut |ui| {
            line(ui, lang.text("Miniaturas:", "Thumbnails:"), format!("{} · {:.0} MB", lang.number(usage.0 as u64), usage.1 as f64 / 1e6));
            ui.label(RichText::new(lang.text("Limpar apaga só as miniaturas baixadas; elas voltam quando aparecerem de novo.",
                "Clearing only deletes downloaded thumbnails; they come back when shown again.")).size(11.).color(SOFT));
            ui.add_space(6.);
            clear = ui.button(lang.text("Limpar miniaturas", "Clear thumbnails")).clicked();
        });
        if clear {
            if let Ok(entries) = std::fs::read_dir(&self.art_dir) {
                for entry in entries.flatten().filter(|entry| managed(entry)) {
                    let _ = std::fs::remove_file(entry.path());
                }
                let _ = std::fs::remove_file(self.art_dir.join(art::DOWNLOADED));
            }
            self.art_usage = None;
        }
        // Reward assistant: what it needs from the system.
        // Loading Tesseract takes a moment: check once.
        static OCR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let ocr = *OCR.get_or_init(|| reward_screen::Ocr::new().is_ok());
        let portuguese = ["/usr/share/tesseract/tessdata/por.traineddata", "/usr/share/tessdata/por.traineddata"].iter().any(|path| Path::new(path).exists());
        let log = reward_screen::ee_log();
        section(ui, lang.text("Assistente de recompensas", "Reward assistant"), &mut |ui| {
            line(ui, "Tesseract:", if ocr { lang.text("instalado", "installed") } else { lang.text("não encontrado (sudo dnf install tesseract)", "not found (sudo dnf install tesseract)") }.to_owned());
            line(ui, lang.text("Nomes em português:", "Portuguese names:"), if portuguese { lang.text("sim", "yes") } else { lang.text("não (sudo dnf install tesseract-langpack-por)", "no (sudo dnf install tesseract-langpack-por)") }.to_owned());
            let watching = overlay::WATCHING.load(std::sync::atomic::Ordering::Relaxed);
            line(ui, lang.text("Monitorando:", "Watching:"), if watching { lang.text("sim, a faixa abre na escolha de recompensas", "yes, the strip opens at the reward choice") }
                else { lang.text("ainda não; aguardando o EE.log", "not yet; waiting for EE.log") }.to_owned());
            line(ui, "EE.log:", log.as_ref().map_or_else(|| lang.text("não encontrado; abra o Warframe pelo Steam uma vez", "not found; start Warframe from Steam once").to_owned(), |path| path.display().to_string()));
        });
        let before = self.combos.prefs;
        let prefs = &mut self.combos.prefs;
        section(ui, lang.text("Combos na tela", "On-screen combos"), &mut |ui| {
            ui.label(RichText::new(lang.text("Um cartão pequeno com os combos do Warframe equipado (Dante e Lavos), que acompanha as teclas 1 a 4.",
                "A small card with the equipped Warframe's combos (Dante and Lavos) that follows keys 1 to 4.")).size(11.).color(SOFT));
            ui.add_space(6.);
            ui.checkbox(&mut prefs.enabled, lang.text("Mostrar durante o jogo", "Show while playing"));
            ui.add_enabled_ui(prefs.enabled, |ui| {
                egui::ComboBox::from_label(lang.text("Tamanho", "Size")).selected_text(prefs.size.label(lang)).show_ui(ui, |ui| {
                    for size in combos::Size::ALL {
                        ui.selectable_value(&mut prefs.size, size, size.label(lang));
                    }
                });
                egui::ComboBox::from_label(lang.text("Posição", "Position")).selected_text(prefs.place.label(lang)).show_ui(ui, |ui| {
                    for place in combos::Place::ALL {
                        ui.selectable_value(&mut prefs.place, place, place.label(lang));
                    }
                });
            });
        });
        if self.combos.prefs != before {
            if let (Some(history), Ok(json)) = (&self.history, serde_json::to_string(&self.combos.prefs)) {
                let _ = history.set_preference("combos", &json);
            }
        }
    }

    /// Follows the running game and rewrites the snapshot at each of its syncs (end of a
    /// mission, a relay, a purchase…); `tick_snapshot` then reloads the file.
    fn start_collector(&self, file: PathBuf, ctx: Context, lock: PathBuf) {
        let live = self.live.clone();
        let set = move |state: Live| {
            if let Ok(mut current) = live.lock() {
                *current = state;
            }
            ctx.request_repaint();
        };
        let _ = thread::Builder::new().name("coletor".into()).spawn(move || {
            // While the background recorder holds the lock, only read the file it writes.
            let _lock = loop {
                match collector_lock(&lock) {
                    Ok(Some(held)) => break held,
                    Ok(None) => set(Live::Background),
                    Err(error) => return set(Live::Failed(error.to_string())),
                }
                thread::sleep(Duration::from_secs(5));
            };
            let result = linuxframe_inventory::watch::watch(&file, false, &mut |message| {
                set(if message.starts_with("Aguardando") { Live::Waiting } else { Live::Connected });
            });
            if let Err(error) = result {
                set(Live::Failed(error.to_string()));
            }
        });
    }

    fn tick_snapshot(&mut self, ctx: &Context) {
        ctx.request_repaint_after(Duration::from_secs(1));
        if self.file.is_none() || Instant::now() < self.next_poll {
            return;
        }
        self.next_poll = Instant::now() + Duration::from_secs(1);
        let current = self.file.as_ref().and_then(|file| file.metadata().ok()?.modified().ok());
        if current.is_some() && current != self.modified {
            self.reload();
        }
    }

    fn rebuild(&mut self, reset_scroll: bool) {
        self.visible.clear();
        self.count = Counts::default();
        let needle = catalog::search_key(self.search.trim());
        let mods = self.section == Section::Mods;
        let priced = mods && self.mod_sort == mod_filter::Sort::Price;
        let card = |item: &Item| guides::sources().mods.get(&profile_data::item_key(&item.ids[0]));
        for (idx, item) in self.items.iter().enumerate() {
            if (self.section == Section::All || item.section == self.section) && item.matches(&needle)
                && (!mods || self.mod_category.accepts(card(item), item.status)) {
                self.count.add(item.status);
                if self.filter.accepts(item.status) {
                    self.visible.push(idx);
                }
            }
        }
        if mods {
            let prices: std::collections::HashMap<usize, f64> = if priced {
                self.visible.iter().filter_map(|&index| Some((index, self.price(&self.items[index])?))).collect()
            } else {
                Default::default()
            };
            let (items, sort) = (&self.items, self.mod_sort);
            self.visible.sort_by(|&ia, &ib| {
                let (a, b) = (&items[ia], &items[ib]);
                sort.compare((&a.name, card(a), a.status, prices.get(&ia).copied()), (&b.name, card(b), b.status, prices.get(&ib).copied()))
            });
            if self.sort_descending {
                self.visible.reverse();
            }
            if priced {
                // Mods without a price yet go last in either direction.
                self.visible.sort_by_key(|index| !prices.contains_key(index));
            }
        }
        if !self.focus.is_some_and(|id| self.visible.contains(&id)) {
            self.focus = self.visible.first().copied();
        }
        if reset_scroll {
            self.scroll_revision = self.scroll_revision.wrapping_add(1);
        }
    }

    /// Category icons of the game's mod screen, styled like the section toolbar. Returns
    /// whether the pick changed.
    fn mod_categories(&mut self, ui: &mut Ui) -> bool {
        let lang = self.language;
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5., 5.);
            for category in mod_filter::Category::ALL {
                let active = self.mod_category == category;
                let label = category.label(lang);
                let (rect, response) = ui.allocate_exact_size(vec2(37., 37.), Sense::click());
                response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label));
                let hover = self.preview.is_none() && response.hovered();
                let fill = match (active, hover) {
                    (true, _) => Color32::from_rgb(65, 34, 96),
                    (_, true) => Color32::from_rgb(53, 32, 78),
                    _ => Color32::from_rgb(31, 20, 52),
                };
                let painter = ui.painter();
                panel(painter, rect, fill, if active || response.has_focus() { TEAL } else { LINE }, 6);
                mod_glyph(painter, rect.center(), 12., category, if active { TEAL } else { MUTED }, fill);
                if active {
                    painter.hline((rect.left() + 7.)..=(rect.right() - 7.), rect.bottom() - 2., Stroke::new(1.5_f32, TEAL));
                }
                if response.clicked() && !active {
                    self.mod_category = category;
                    changed = true;
                }
                if self.preview.is_none() {
                    response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label);
                }
            }
        });
        changed
    }

    /// "Sort by" menu and direction, like the game's mod screen. Returns whether either changed.
    fn mod_sort_menu(&mut self, ui: &mut Ui) -> bool {
        let lang = self.language;
        let mut changed = false;
        // Same height and centre line as the search box beside it.
        ui.allocate_ui_with_layout(vec2(260., 30.), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().interact_size.y = 30.;
            ui.label(RichText::new(lang.text("Ordenar por", "Sort by")).font(pixel(13.)).color(MUTED));
            egui::ComboBox::from_id_salt("mod-sort").height(320.).width(118.)
                .selected_text(RichText::new(self.mod_sort.label(lang)).font(pixel(14.)))
                .show_ui(ui, |ui| {
                    for sort in mod_filter::Sort::ALL {
                        let text = RichText::new(sort.label(lang)).font(pixel(14.));
                        changed |= ui.selectable_value(&mut self.mod_sort, sort, text).changed();
                    }
                });
            let hint = if self.sort_descending { lang.text("Decrescente", "Descending") } else { lang.text("Crescente", "Ascending") };
            let button = ui.add(Button::new("").min_size(vec2(30., 30.))).on_hover_text(hint);
            // The pixel and UI fonts have no arrow glyphs, so the direction is drawn.
            let (c, r) = (button.rect.center(), 5.);
            let points = if self.sort_descending { vec![c + vec2(-r, -r * 0.6), c + vec2(r, -r * 0.6), c + vec2(0., r * 0.7)] }
                else { vec![c + vec2(-r, r * 0.6), c + vec2(r, r * 0.6), c + vec2(0., -r * 0.7)] };
            ui.painter().add(egui::Shape::convex_polygon(points, TEAL, Stroke::NONE));
            if button.clicked() {
                self.sort_descending = !self.sort_descending;
                changed = true;
            }
        });
        changed
    }

    fn top(&mut self, ui: &mut Ui) {
        let lang = self.language;
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(40., 36.), Sense::hover());
            self.theme.emblem(ui.painter(), Rect::from_center_size(r.center(), vec2(38., 38.)));
            ui.add_space(3.);
            ui.label(RichText::new("LinuxFrame").font(pixel(27.)));
            ui.add_space(9.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.balances(ui);
                let live = self.live.lock().map(|live| live.clone()).unwrap_or(Live::Off);
                let (text, tint, hint) = match &live {
                    Live::Connected => (lang.text("Jogo conectado", "Game connected"), TEAL,
                        lang.text("O inventário atualiza sozinho a cada sincronização do jogo: fim de missão, relé, compra…",
                            "The inventory updates by itself at each game sync: end of a mission, a relay, a purchase…").to_owned()),
                    Live::Background => (lang.text("Gravador em segundo plano", "Background recorder"), TEAL,
                        lang.text("O serviço linuxframe-coletor segue o jogo e grava cada sincronização.",
                            "The linuxframe-coletor service follows the game and records every sync.").to_owned()),
                    Live::Waiting => (lang.text("Aguardando o jogo", "Waiting for the game"), MUTED,
                        lang.text("Abra o Warframe: o inventário passa a atualizar sozinho.", "Open Warframe: the inventory will update by itself.").to_owned()),
                    Live::Failed(error) => (lang.text("Coletor indisponível", "Collector unavailable"), AMBER, error.clone()),
                    Live::Off if self.account_loaded => (lang.text("Inventário local conectado", "Local inventory connected"), TEAL, String::new()),
                    Live::Off => (lang.text("Catálogo", "Catalog"), MUTED, String::new()),
                };
                let label = ui.label(RichText::new(text).color(tint).size(12.));
                if !hint.is_empty() {
                    label.on_hover_text(hint);
                }
                let (dot, _) = ui.allocate_exact_size(vec2(9., 9.), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.1, tint);
            });
        });
    }

    /// Account balances, like the game's top bar. Drawn right to left, so platinum's free share
    /// stays in its tooltip.
    fn balances(&self, ui: &mut Ui) {
        let lang = self.language;
        let get = |field: &str| self.currencies.get(field).copied();
        let entries = [
            (Currency::Ducats, get("PrimeBucks"), lang.text("Ducados", "Ducats").to_owned()),
            (Currency::Endo, get("FusionPoints"), "Endo".to_owned()),
            (Currency::Platinum, get("PremiumCredits"), match get("PremiumCreditsFree") {
                Some(free) => format!("{} · {} {}", lang.text("Platina", "Platinum"), lang.number(free), lang.text("não negociáveis", "untradeable")),
                None => lang.text("Platina", "Platinum").to_owned(),
            }),
            (Currency::Credits, get("RegularCredits"), lang.text("Créditos", "Credits").to_owned()),
        ];
        let mut shown = false;
        for (kind, value, name) in entries {
            let Some(value) = value else { continue };
            shown = true;
            ui.label(RichText::new(lang.number(value)).font(mono(14.)).color(INK)).on_hover_text(&name);
            let (icon, response) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
            currency_glyph(ui.painter(), icon.center(), 7., kind);
            response.on_hover_text(name);
            ui.add_space(6.);
        }
        if shown {
            ui.add_space(8.);
        }
    }

    fn category_toolbar(&mut self, ui: &mut Ui) {
        let lang = self.language;
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5., 5.);
            for section in Section::LIST {
                let active = self.section == section;
                let label = section.label(lang);
                let total = self.sections[section_index(section)].total();
                let (rect, response) = ui.allocate_exact_size(vec2(37., 37.), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label)
                });
                if response.clicked() {
                    next = Some(section);
                }
                let hover = self.preview.is_none() && response.hovered();
                let painter = ui.painter();
                let fill = match (active, hover) {
                    (true, _) => Color32::from_rgb(65, 34, 96),
                    (_, true) => Color32::from_rgb(53, 32, 78),
                    _ => Color32::from_rgb(31, 20, 52),
                };
                let border = if active || response.has_focus() { TEAL } else { LINE };
                panel(painter, rect, fill, border, 6);
                glyph(painter, rect.center(), 11., section, if active { TEAL } else { MUTED });
                if active {
                    painter.hline(
                        (rect.left() + 7.)..=(rect.right() - 7.),
                        rect.bottom() - 2.,
                        Stroke::new(1.5_f32, TEAL),
                    );
                }
                if self.preview.is_none() {
                    response.on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(format!("{label} · {} {}", lang.number(total as u64), lang.text("itens", "items")));
                }
            }
        });
        if let Some(section) = next.filter(|section| *section != self.section) {
            self.section = section;
            self.rebuild(true);
        }
    }

    fn center(&mut self, ui: &mut Ui) {
        let lang = self.language;
        ui.add_space(4.);
        self.category_toolbar(ui);
        ui.add_space(9.);
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(35., 34.), Sense::hover());
            panel(ui.painter(), icon, Color32::from_rgb(54, 31, 81), LINE, 8);
            glyph(ui.painter(), icon.center(), 12., self.section, TEAL);
            ui.add_space(3.);
            ui.label(RichText::new(self.section.label(lang)).font(pixel(37.)));
        });
        ui.horizontal_wrapped(|ui| {
            let owned = format!("{} {}", lang.number(self.count.owned as u64), lang.text("possuídos", "owned"));
            let missing = format!("{} {}", lang.number(self.count.missing as u64), lang.text("faltantes", "missing"));
            ui.label(RichText::new(owned).color(TEAL).size(13.));
            ui.label(RichText::new("·").color(SOFT));
            ui.label(RichText::new(missing).color(MUTED).size(13.));
            if self.count.unknown > 0 {
                ui.label(RichText::new("·").color(SOFT));
                ui.label(RichText::new(format!("{} {}", lang.number(self.count.unknown as u64), lang.text("sem confirmação", "unconfirmed"))).color(AMBER).size(13.));
            }
        });
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(AMBER).size(12.));
        }
        ui.add_space(3.);
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (value, text) in [(Filter::All, lang.text("Todos", "All")), (Filter::Owned, lang.text("Possuo", "Owned")), (Filter::Missing, lang.text("Faltam", "Missing"))] {
                if ui.add(Button::selectable(self.filter == value, RichText::new(text).font(pixel(15.)))).clicked() && self.filter != value {
                    self.filter = value;
                    changed = true;
                }
            }
            ui.add_space(3.);
            let search_width = ui.available_width().clamp(122., 344.);
            changed |= ui.add_sized(
                [search_width, 30.],
                egui::TextEdit::singleline(&mut self.search)
                    .font(pixel(15.)).hint_text(lang.text("Buscar item…", "Search items…"))
                    .char_limit(120),
            ).changed();
            if !self.search.is_empty() && ui.button(lang.text("Limpar", "Clear")).clicked() {
                self.search.clear();
                changed = true;
            }
            if self.section == Section::Mods {
                ui.add_space(9.);
                changed |= self.mod_sort_menu(ui);
            }
        });
        if self.section == Section::Mods {
            ui.add_space(5.);
            changed |= self.mod_categories(ui);
        }
        if changed {
            self.rebuild(true);
        }
        ui.add_space(7.);
        let (divider, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
        ui.painter().hline(divider.x_range(), divider.center().y, Stroke::new(1.0_f32, LINE));
        ui.add_space(6.);
        if self.visible.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(lang.text("Nenhum item para este filtro.", "No items match this filter.")).color(MUTED).size(17.));
            });
            return;
        }

        let gap = 12.;
        let available = (ui.available_width() - 9.).max(120.);
        let columns = ((available + gap) / (150. + gap)).floor().max(1.) as usize;
        let width = (available - gap * (columns - 1) as f32) / columns as f32;
        // Mod cards carry their effects, as in the game, so they need a taller cell.
        let height = if self.section == Section::Mods { (width * 1.55).clamp(230., 290.) } else { (width * 1.01).clamp(161., 200.) };
        let row_count = self.visible.len().div_ceil(columns);
        let mut selected = None;
        ui.spacing_mut().item_spacing.y = gap;
        ScrollArea::vertical().id_salt(("stock", self.scroll_revision)).show_rows(ui, height, row_count, |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &index in self.visible.iter().skip(row * columns).take(columns) {
                        if card(ui, &self.items[index], self.focus == Some(index), &mut self.art, vec2(width, height), self.preview.is_none()) {
                            selected = Some(index);
                        }
                    }
                });
            }
        });
        if let Some(index) = selected {
            self.focus = Some(index);
            self.details_open = true;
        }
    }

    fn detail(&mut self, ui: &mut Ui) {
        let lang = self.language;
        ui.style_mut().text_styles.insert(egui::TextStyle::Button, pixel(14.));
        let Some(item) = self.focus.and_then(|index| self.items.get(index)) else {
            ui.label(RichText::new(lang.text("Selecione um item na grade.", "Select an item in the grid.")).color(MUTED));
            return;
        };
        if self.profile_item.as_ref() != item.ids.first() {
            self.profile_item = item.ids.first().cloned();
            self.market_options = profile::MarketOptions::default();
            self.mod_rank = None;
        }
        // The grid already shows the item's image; the panel keeps its room for details.
        let color = presence_color(item.status);
        ui.label(RichText::new(item.section.label(lang)).color(BLUE).font(pixel(13.)));
        ui.label(RichText::new(&item.name).font(pixel(30.)));
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(14., 16.), Sense::hover());
            presence_icon(ui.painter(), icon.center(), item.status, color);
            ui.label(RichText::new(item.status.label(lang)).color(color).font(pixel(14.)));
        });
        rank_picker(ui, item, &mut self.mod_rank);
        ui.add_space(7.);
        ui.separator();
        ui.horizontal(|ui| {
            for tab in profile::Tab::ALL {
                let label = tab.label(lang);
                let active = self.tab == tab;
                let tint = if active { TEAL } else { MUTED };
                if ui.add(Button::new(RichText::new(label).color(tint).font(pixel(15.)))
                    .selected(active).min_size(vec2(78., 29.))).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.add_space(7.);
        ScrollArea::vertical().id_salt((&item.ids[0], self.tab as u8)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let data = profile::data().ok();
            match (self.tab, data) {
                (profile::Tab::Summary, data) => profile::summary(ui, item, data, self.mod_rank),
                (profile::Tab::Obtain, Some(data)) => profile::obtain(ui, item, data, &mut self.wiki, &mut self.art),
                (profile::Tab::Market, Some(data)) => {
                    profile::market(ui, item, data, &mut self.market_options, &mut self.market);
                }
                _ => { ui.label(lang.text("Não foi possível abrir o catálogo da ficha.", "Could not open the item details catalog.")); }
            }
        });
    }

    fn preview_event(&mut self, ctx: &Context) {
        let Some(preview) = &mut self.preview else { return };
        for event in ctx.input(|input| input.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                let bytes: Vec<u8> = image.pixels.iter().flat_map(|pixel| pixel.to_array()).collect();
                let outcome = image::save_buffer(&preview.destination, &bytes,
                    image.width() as u32, image.height() as u32, image::ColorType::Rgba8);
                if let Err(error) = outcome {
                    eprintln!("Erro ao salvar a captura: {error}");
                } else {
                    println!("Captura salva em {}", preview.destination.display());
                }
                self.preview = None;
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
        }
        if !preview.requested {
            let elapsed = preview.started.elapsed();
            let farm_loading = self.page == Page::Farm && (self.farm.tables().is_none() || self.farm.world().is_none());
            if (elapsed > Duration::from_millis(1400) && !farm_loading && !self.art.pending() && !self.market.pending() && !self.wiki.pending()) || elapsed > Duration::from_secs(10) {
                preview.requested = true;
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::default()));
            }
        }
        ctx.request_repaint_after(Duration::from_millis(65));
    }
}

impl LinuxFrame {
    /// With a tray icon, closing the window hides it (the reward assistant keeps working); the
    /// tray shows it again or quits.
    fn tray_requests(&mut self, ctx: &Context) {
        use std::sync::atomic::Ordering;
        let Some(request) = &self.tray else { return };
        match request.swap(tray::NONE, Ordering::Relaxed) {
            tray::SHOW => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            tray::QUIT => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
        if ctx.input(|input| input.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }
}

impl eframe::App for LinuxFrame {
    /// Transparent, so the reward assistant's window shows only its cards; the main window
    /// paints its own background.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }

    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let started = Instant::now();
        self.frame(ctx, frame);
        if diag::on() {
            self.diagnostics(started.elapsed().as_secs_f32() * 1000.);
        }
    }
}

impl LinuxFrame {
    /// Diagnostics: slow frames, errors shown and a summary a minute.
    fn diagnostics(&mut self, ms: f32) {
        use serde_json::json;
        if ms > 100. {
            diag::event("quadro-lento", json!({ "ms": ms.round(), "pagina": format!("{:?}", self.page) }));
        }
        self.frames.push(ms);
        if self.error != self.error_logged {
            self.error_logged.clone_from(&self.error);
            if let Some(error) = &self.error {
                diag::event("erro", json!({ "msg": error, "pagina": format!("{:?}", self.page) }));
            }
        }
        if self.summary_at.elapsed() >= Duration::from_secs(60) {
            self.summary_at = Instant::now();
            let mut frames = std::mem::take(&mut self.frames);
            frames.sort_by(f32::total_cmp);
            let at = |share: f32| frames.get(((frames.len() as f32 - 1.) * share) as usize).copied().unwrap_or(0.);
            diag::event("resumo", json!({ "quadros": frames.len(), "p50_ms": at(0.5), "p95_ms": at(0.95), "max_ms": at(1.),
                "rss_kb": diag::rss_kb(), "pagina": format!("{:?}", self.page), "precos": self.pricing.prices.len(),
                "tabelas": self.farm.tables().is_some(), "inventario": self.account_loaded }));
        }
    }

    fn frame(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.tray_requests(ctx);
        if let Some(body) = self.catalog_updates.as_ref().and_then(|updates| updates.try_recv().ok()) {
            self.catalog = Some(body);
            self.reload();
        }
        self.art.poll(ctx);
        self.market.poll();
        if self.pricing.poll() {
            self.stats = None;
        }
        self.wiki.poll();
        self.tick_snapshot(ctx);
        let lang = self.language;
        lang.install(ctx);
        let tables = self.farm.tables();
        let (unsure, recipes) = (&self.unsure, self.recipes_covered);
        let covered = move |id: &str| !unsure.contains(id) && (recipes || !id.contains("/Recipes/"));
        let data = overlay::Data { stock: &self.stock, loaded: self.account_loaded, covered: &covered, prices: &self.pricing.prices, tables: tables.as_deref(), lang };
        if self.assistant.calibrating() {
            egui::CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| self.assistant.show_calibration(ui, &data));
            self.preview_event(ctx);
            return;
        }
        self.assistant.show(ctx, &data);
        self.combos.show(ctx, self.warframe.as_deref(), lang);
        let wide = ctx.content_rect().width() >= 1200.;
        self.theme.wallpaper(ctx);
        egui::TopBottomPanel::top("banner")
            .exact_height(55.)
            .frame(Frame::new().fill(RAIL).inner_margin(Margin::symmetric(19, 8)).stroke(Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| self.top(ui));
        egui::TopBottomPanel::bottom("footer")
            .exact_height(26.)
            .frame(Frame::new().fill(RAIL).inner_margin(Margin::symmetric(19, 5)).stroke(Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if self.page == Page::Inventory {
                        let count = format!("{} {}", lang.number(self.visible.len() as u64), lang.text("itens exibidos", "items shown"));
                        ui.label(RichText::new(count).size(11.).color(MUTED));
                        if let Some(text) = self.synced.and_then(|time| synced_text(time, lang)) {
                            ui.label(RichText::new("·").size(11.).color(SOFT));
                            ui.label(RichText::new(text).size(11.).color(MUTED));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.hyperlink_to(RichText::new(lang.text("Dados e imagens · WFCD", "Data and images · WFCD")).size(11.).color(SOFT), "https://github.com/WFCD/warframe-items");
                        if self.page == Page::Inventory {
                            ui.hyperlink_to(RichText::new(lang.text("Imagens e locais · Wiki", "Images and locations · Wiki")).size(11.).color(SOFT), "https://wiki.warframe.com/");
                        }
                    });
                });
            });
        egui::SidePanel::left("navigation")
            .exact_width(151.)
            .resizable(false)
            .frame(Frame::new().fill(RAIL).inner_margin(Margin::symmetric(8, 16)).stroke(Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| self.sidebar(ui));
        if self.report.is_some() {
            let page = match self.page { Page::Inventory => "Inventário", Page::Farm => "Farm", Page::Statistics => "Estatísticas", Page::Market => "Mercado", Page::Settings => "Configurações" };
            let environment = feedback::environment(page, self.error.as_deref());
            feedback::dialog(ctx, &mut self.report, &environment, self.language);
        }
        if wide && self.page == Page::Inventory {
            egui::SidePanel::right("specimen")
                .exact_width(335.)
                .resizable(false)
                .frame(Frame::new().fill(RAIL).inner_margin(Margin::symmetric(15, 18)).stroke(Stroke::new(1.0_f32, LINE)))
                .show(ctx, |ui| self.detail(ui));
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(20, 17)))
            .show(ctx, |ui| match self.page {
                Page::Inventory => self.center(ui),
                Page::Statistics => {
                    if self.stats.is_none() {
                        self.stats = Some(self.statistics_data());
                    }
                    if let Some(data) = &self.stats {
                        stats::show(ui, data, lang, |time| moment_text(time, lang).unwrap_or_default());
                    }
                }
                Page::Farm => self.farm_page(ui),
                Page::Market => self.market_page(ui),
                Page::Settings => { egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.settings(ui)); }
            });
        if !wide && self.details_open && self.page == Page::Inventory {
            let mut open = true;
            egui::Window::new(lang.text("Detalhes", "Details"))
                .open(&mut open).default_width(335.)
                .max_height(ctx.content_rect().height() - 40.).show(ctx, |ui| self.detail(ui));
            self.details_open = open;
        }
        self.preview_event(ctx);
    }
}

fn card(ui: &mut Ui, item: &Item, selected: bool, artwork: &mut Art, size: egui::Vec2, hover: bool) -> bool {
    let lang = Language::of(ui);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let is_owned = matches!(item.status, Presence::Owned(_));
    let is_missing = item.status == Presence::Missing;
    let stroke = if selected {
        BLUE
    } else if hover && response.hovered() {
        if is_owned { TEAL } else { MUTED }
    } else if is_owned {
        Color32::from_rgb(103, 65, 139)
    } else {
        Color32::from_rgb(72, 55, 97)
    };
    let p = ui.painter();
    if is_owned {
        panel(p, rect.expand(2.), Color32::TRANSPARENT, Color32::from_rgba_unmultiplied(215, 151, 248, 26), 11);
    }
    panel(p, rect, if is_owned { Color32::from_rgba_unmultiplied(37, 19, 61, 160) } else { Color32::from_rgba_unmultiplied(24, 17, 41, 183) }, stroke, 9);
    let image_rect = Rect::from_min_max(rect.min + vec2(10., 12.), pos2(rect.right() - 10., rect.bottom() - 47.));
    if is_owned {
        let center = image_rect.center() + vec2(0., 6.);
        for size in [0.43, 0.33, 0.23] {
            p.circle_filled(center, image_rect.width() * size, Color32::from_rgba_unmultiplied(230, 163, 253, 9));
        }
        p.circle_stroke(center, image_rect.width() * 0.36, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(206, 148, 245, 37)));
    } else {
        p.circle_stroke(image_rect.center(), image_rect.width() * 0.36, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(178, 143, 214, 17)));
    }
    if !draw_mod(ui, item, artwork, image_rect, is_missing, None)
        && !artwork.draw(p, item.image.as_deref(), image_rect.shrink2(vec2(3., 2.)), is_missing) {
        glyph(p, image_rect.center(), 25., item.section, if is_owned { BLUE } else { SOFT });
    }

    let badge_color = presence_color(item.status);
    let badge = Rect::from_min_size(rect.min + vec2(9., 9.), vec2(21., 20.));
    panel(p, badge, Color32::from_rgb(26, 16, 48), LINE, 5);
    presence_icon(p, badge.center(), item.status, badge_color);
    if let Presence::Owned(amount) = item.status {
        let quantity = format!("×{}", compact_u64(amount, lang));
        let width = (quantity.chars().count() as f32 * 7. + 13.).max(32.);
        let amount_rect = Rect::from_min_size(pos2(rect.right() - width - 9., rect.top() + 9.), vec2(width, 20.));
        panel(p, amount_rect, Color32::from_rgb(51, 28, 76), Color32::from_rgb(113, 71, 146), 5);
        p.text(amount_rect.center(), Align2::CENTER_CENTER, quantity, pixel(12.), TEAL);
    }
    let pad = 9.;
    p.hline(rect.left() + pad..=rect.right() - pad, rect.bottom() - 45., Stroke::new(1.0_f32, LINE));
    let name_area = Rect::from_min_max(pos2(rect.left() + pad, rect.bottom() - 42.),
        pos2(rect.right() - pad, rect.bottom() - 4.));
    let mut job = egui::text::LayoutJob::simple(item.name.clone(), pixel(15.),
        if is_missing { MUTED } else { INK }, name_area.width());
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = false;
    let galley = p.layout_job(job);
    let at = pos2(name_area.left(), name_area.center().y - galley.size().y * 0.5);
    p.with_clip_rect(name_area.intersect(p.clip_rect())).galley(at, galley, INK);
    let clicked = response.clicked();
    if hover {
        response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{} · {}", item.name, item.status.label(lang)));
    }
    clicked
}

/// Ranks the mod's data describes (0 to max), when there is one effect list per rank.
fn rank_count(card: &guide_sources::ModCard) -> Option<u8> {
    let max = card.rank.filter(|max| *max > 0)?;
    (card.ranks_pt.len() == usize::from(max) + 1).then_some(max)
}

/// Rank selector under the card in the details panel, like the rank shown by the card's pips.
fn rank_picker(ui: &mut Ui, item: &Item, rank: &mut Option<u8>) {
    if item.section != Section::Mods {
        return;
    }
    let Some(card) = guides::sources().mods.get(&profile_data::item_key(&item.ids[0])) else { return };
    let Some(max) = rank_count(card) else { return };
    let lang = Language::of(ui);
    let mut value = rank.unwrap_or(max);
    ui.add_space(4.);
    ui.horizontal(|ui| {
        ui.label(RichText::new(lang.text("Nível", "Rank")).font(pixel(14.)).color(MUTED));
        if ui.add_enabled(value > 0, Button::new("−")).clicked() {
            value -= 1;
        }
        ui.label(RichText::new(format!("{value} / {max}")).font(mono(14.)).color(TEAL));
        if ui.add_enabled(value < max, Button::new("+")).clicked() {
            value += 1;
        }
        if let Some(drain) = card.drain {
            // Mod capacity cost grows by one per rank.
            let cost = i32::from(drain) + i32::from(value);
            ui.label(RichText::new(format!("{} {cost}", lang.text("· custo", "· cost"))).size(12.).color(MUTED));
        }
    });
    *rank = (value != max).then_some(value);
}

fn draw_mod(ui: &Ui, item: &Item, art: &mut Art, area: Rect, muted: bool, rank: Option<u8>) -> bool {
    if item.section != Section::Mods {
        return false;
    }
    let Some(card) = guides::sources().mods.get(&profile_data::item_key(&item.ids[0])) else {
        return false;
    };
    let p = ui.painter();
    let height = area.height();
    let width = (height * 250. / 364.).min(area.width());
    let frame = Rect::from_center_size(area.center(), vec2(width, width * 364. / 250.));
    let lang = Language::of(ui);
    if let Some(file) = card.art.as_deref() {
        let text = art.card_text(file);
        if let Some(drawn) = art.draw_wiki_fitted(p, file, frame, muted) {
            let max = rank_count(card);
            let shown = rank.zip(max).map(|(rank, max)| rank.min(max));
            // Portuguese: keep the game's card and repaint only its English text. Layouts other
            // than the regular one (Parazon…) stay as the Wiki shows them.
            if let Some(text) = text.filter(|_| lang == Language::Pt) {
                let name = card.name_pt.as_deref().unwrap_or(&item.name);
                let effects = shown.map_or(&card.stats_pt, |rank| &card.ranks_pt[usize::from(rank)]);
                let stats: Vec<String> = effects.iter().map(|stat| profile::plain_game_text(stat)).collect();
                let flawed = (catalog::variant(&item.ids[0]) == Some("Beginner")).then_some("FLAWED");
                let pips = shown.zip(max);
                let equipment = card.equipment_pt.as_deref().filter(|name| !name.contains('<'));
                // Preferred: the game's clean art laid over the card, so no English text remains.
                let clean = card.texture.as_deref().zip(card.placement)
                    .and_then(|(location, placement)| Some((art.export_texture(location, muted)?, placement)));
                card_text(p, drawn, text, clean, CardWords { name, tag: flawed, stats: &stats, equipment, pips }, muted);
            }
            // The Wiki badge shows the drain at maximum rank, sometimes from an older version or
            // from the regular variant (Flawed shares its image). Auras (negative drain) keep theirs.
            let value = card.drain.filter(|drain| *drain >= 0).zip(shown.or(card.rank))
                .map(|(drain, rank)| i32::from(drain) + i32::from(rank));
            if let Some((number, value)) = text.and_then(|text| text.number).zip(value) {
                drain_number(p, drawn, number, value, muted);
            }
            return true;
        }
    }
    let color = if muted { MUTED } else {
        match card.rarity.as_str() {
            "Rare" => AMBER,
            "Legendary" => Color32::from_rgb(230, 220, 246),
            "Uncommon" => Color32::from_rgb(184, 194, 221),
            _ => Color32::from_rgb(198, 146, 109),
        }
    };
    let frame = Rect::from_center_size(area.center(), vec2(width, height.min(width * 364. / 250.)));
    panel(p, frame, Color32::from_rgb(37, 25, 46), color, 5);
    let art_area = Rect::from_min_max(frame.left_top() + vec2(3., 3.),
        pos2(frame.right() - 3., frame.top() + frame.height() * 0.55));
    if !card.art.as_deref().is_some_and(|file| art.draw_mod_art(p, file, art_area, muted))
        && !art.draw(p, item.image.as_deref(), art_area, muted) {
        glyph(p, art_area.center(), 13., Section::Mods, color);
    }
    let clipped = p.with_clip_rect(frame.intersect(p.clip_rect()));
    let name = card.name_pt.as_deref().unwrap_or(&item.name);
    let text_area = Rect::from_min_max(pos2(frame.left() + 4., art_area.bottom() + 2.),
        pos2(frame.right() - 4., frame.bottom() - 22.));
    let galley = fitted(&clipped, name, text_area.size(), (frame.height() * 0.085).max(8.), INK, 3);
    clipped.galley(pos2(text_area.center().x, text_area.top()), galley, INK);
    let equip = card.equipment_pt.as_deref().filter(|name| !name.contains('<')).unwrap_or("Mod");
    let equip = fitted(&clipped, equip, vec2(width - 10., 12.), 9., color, 1);
    clipped.galley(pos2(frame.center().x, frame.bottom() - 21.), equip, color);
    if let Some(drain) = card.drain {
        let spot = frame.right_top() + vec2(-12., 11.);
        clipped.rect_filled(Rect::from_center_size(spot, vec2(19., 15.)), 3, Color32::from_rgb(33, 23, 43));
        clipped.text(spot, Align2::CENTER_CENTER, drain.to_string(), mono(10.), color);
    }
    if let Some(rank) = card.rank.filter(|rank| *rank > 0) {
        let count = rank.clamp(1, 10);
        for index in 0..count {
            let x = frame.center().x + (f32::from(index) - (f32::from(count) - 1.) * 0.5) * 5.;
            clipped.rect_filled(Rect::from_center_size(pos2(x, frame.bottom() - 5.), vec2(2.5, 2.5)), 0, color);
        }
    }
    true
}

/// Lays out centred, wrapped text, shrinking it until it fits `size` (elided after `rows`).
fn fitted(p: &egui::Painter, text: &str, size: egui::Vec2, start: f32, color: Color32, rows: usize) -> std::sync::Arc<egui::Galley> {
    // Shrink at most 20% so cards keep a common type size; past that, cut with "…".
    let smallest = (start * 0.8).max(6.);
    let mut font_size = start;
    loop {
        let last = font_size <= smallest;
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), font(font_size), color, size.x);
        job.halign = Align::Center;
        job.wrap.max_rows = if last { rows.min(((size.y / (font_size * 1.25)).floor() as usize).max(1)) } else { rows };
        job.wrap.break_anywhere = false;
        let galley = p.layout_job(job);
        if last || (galley.size().y <= size.y && galley.size().x <= size.x + 0.5 && !galley.elided) {
            return galley;
        }
        font_size -= 0.5;
    }
}

/// Mesh of horizontal bands over `x`, each `(y, alpha)` pair a row of vertices; textured when
/// `uv` maps a point to texture coordinates.
fn bands(x: (f32, f32), rows: &[(f32, u8)], color: Color32, texture: Option<(egui::TextureId, &dyn Fn(egui::Pos2) -> egui::Pos2)>) -> egui::Mesh {
    let mut mesh = match texture {
        Some((id, _)) => egui::Mesh::with_texture(id),
        None => egui::Mesh::default(),
    };
    for &(y, alpha) in rows {
        for x in [x.0, x.1] {
            let point = pos2(x, y);
            let uv = texture.map_or(egui::epaint::WHITE_UV, |(_, uv)| uv(point));
            let tint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
            mesh.vertices.push(egui::epaint::Vertex { pos: point, uv, color: tint });
        }
    }
    for row in 0..rows.len().saturating_sub(1) as u32 {
        let base = row * 2;
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base + 1, base + 2, base + 3);
    }
    mesh
}

/// Replaces the English text of a Wiki mod card with the Portuguese one. With the game's clean
/// art (`clean`: texture and its place in the card), the art and text area are rebuilt like the
/// game draws them; otherwise the detected English text is covered.
/// Repaints the badge's drain number: the plate over the old digits, then `value` right-aligned
/// against the polarity icon in the digits' own colour and height.
fn drain_number(p: &egui::Painter, card: Rect, number: card_layout::Number, value: i32, muted: bool) {
    let [left, right, top, bottom] = number.area;
    let (w, h) = (card.width(), card.height());
    let colour = |[r, g, b]: [u8; 3]| if muted { art::muted(Color32::from_rgb(r, g, b)) } else { Color32::from_rgb(r, g, b) };
    let digits = Rect::from_min_max(pos2(card.left() + left * w, card.top() + top * h), pos2(card.left() + right * w, card.top() + bottom * h));
    // Digit glyphs fill ~72% of the font size.
    let galley = p.layout_no_wrap(value.to_string(), egui::FontId::proportional(digits.height() / 0.72), colour(number.ink));
    let pad = w * 0.006;
    let cover = Rect::from_min_max(pos2(digits.left().min(digits.right() - galley.size().x) - pad, digits.top() - pad),
        pos2(digits.right() + pad, digits.bottom() + pad));
    p.rect_filled(cover, 1., colour(number.plate));
    let at = pos2(digits.right() - galley.size().x, digits.center().y - galley.size().y / 2.);
    // The game's digits are bold; a second pass a hair to the left thickens the light font.
    p.galley(at - vec2((w * 0.004).max(0.5), 0.), galley.clone(), Color32::WHITE);
    p.galley(at, galley, Color32::WHITE);
}

/// Portuguese wording drawn on a card; `pips` is the picked rank and the maximum.
struct CardWords<'a> {
    name: &'a str,
    tag: Option<&'a str>,
    stats: &'a [String],
    equipment: Option<&'a str>,
    pips: Option<(u8, u8)>,
}

fn card_text(p: &egui::Painter, card: Rect, text: art::CardText, clean: Option<(egui::TextureId, [f32; 3])>,
    words: CardWords, muted: bool) {
    let CardWords { name, tag, stats, equipment, pips } = words;
    let (w, h) = (card.width(), card.height());
    let at = |x: f32, y: f32| pos2(card.left() + x * w, card.top() + y * h);
    let fill = if muted { text.muted_fill } else { text.fill };
    let ink = if muted { MUTED } else { text.ink };
    let bottom = card.top() + h * card_layout::TEXT_BOTTOM;
    let width = w * 0.86;
    let space = bottom - (card.top() + h * 0.22);
    let title = fitted(p, name, vec2(width, h * 0.15), (h * 0.06).max(7.), ink, 2);
    let lines = stats.join("\n");
    let details = (!lines.is_empty()).then(|| fitted(p, &lines, vec2(width, space - title.size().y - 2.), (h * 0.043).max(6.), ink, 12));
    let label = tag.map(|tag| fitted(p, tag, vec2(width, h * 0.05), (h * 0.04).max(6.), ink, 1));
    let total = title.size().y + details.as_ref().map_or(0., |galley| galley.size().y + 2.)
        + label.as_ref().map_or(0., |galley| galley.size().y);
    // Bottom-aligned like the game: the name sits right above the effects.
    let mut y = bottom - h * 0.01 - total;
    let sides = (card.left() + w * card_layout::WINDOW.0, card.right() - w * (1. - card_layout::WINDOW.1));
    if let Some((texture, [left, top, size])) = clean {
        let cut = card.top() + h * card_layout::art_cut(w / h);
        let seam = h * 0.035;
        let art = Rect::from_min_size(pos2(card.left() + left * w, card.top() + top * h), vec2(size * w, size * w));
        let art_bottom = art.bottom().min(bottom);
        // Opaque base under everything rebuilt; the Wiki card still shows through the seam fade.
        p.add(bands(sides, &[(cut + seam, 255), (bottom, 255)], fill, None));
        let uv = |point: egui::Pos2| pos2((point.x - art.left()) / art.width(), (point.y - art.top()) / art.height());
        let end = if art.bottom() < bottom { 0 } else { 255 };
        p.add(bands((sides.0.max(art.left()), sides.1.min(art.right())),
            &[(cut, 0), (cut + seam, 255), (art_bottom - h * 0.05, 255), (art_bottom, end)],
            Color32::WHITE, Some((texture, &uv))));
        // The game darkens the art behind its text.
        let shade = (y - h * 0.10).max(cut + seam);
        p.add(bands(sides, &[(shade, 0), (y - h * 0.01, 200), (bottom, 230)], fill, None));
    } else {
        // Cover whichever starts higher, the English text or ours; the art above stays visible.
        let top = (y - h * 0.012).min(card.top() + (text.top - 0.015) * h);
        p.add(bands((sides.0, sides.1), &[(top - h * 0.07, 0), (top, 255), (bottom, 255)], fill, None));
    }
    p.galley(pos2(card.center().x, y), title.clone(), ink);
    y += title.size().y;
    if let Some(label) = label {
        p.galley(pos2(card.center().x, y), label.clone(), ink);
        y += label.size().y;
    }
    y += 2.;
    if let Some(details) = details {
        p.galley(pos2(card.center().x, y), details, ink);
    }
    // The card shows every rank pip lit (maximum rank); dim the ones above the picked rank.
    // Pips sit centred at 95.9% of the height, 5% of the width apart (measured on the cards).
    if let Some((rank, max)) = pips {
        for index in rank..max {
            let x = 0.5 + (f32::from(index) - f32::from(max - 1) / 2.) * 0.05;
            p.circle_filled(at(x, 0.959), w * 0.02, Color32::from_rgb(22, 26, 34));
            p.circle_filled(at(x, 0.959), w * 0.009, Color32::from_rgb(62, 78, 96));
        }
    }
    if let Some(equipment) = equipment {
        let bar = Rect::from_min_max(at(0.21, 0.83), at(0.79, 0.874));
        p.rect_filled(bar, 0, Color32::from_rgb(14, 9, 6));
        let label = fitted(p, &equipment.to_uppercase(), bar.size(), h * 0.042, ink, 1);
        p.galley(pos2(bar.center().x, bar.center().y - label.size().y * 0.5), label, Color32::WHITE);
    }
}

/// Local (day, month, hour, minute) of a Unix time.
fn local_time(seconds: i64) -> Option<(i32, i32, i32, i32)> {
    let time = libc::time_t::try_from(seconds).ok()?;
    // SAFETY: localtime_r only writes the `tm` it is given; a zeroed `tm` is a valid value.
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    let converted = unsafe { libc::localtime_r(&time, &mut parts) };
    (!converted.is_null()).then_some((parts.tm_mday, parts.tm_mon + 1, parts.tm_hour, parts.tm_min))
}

/// "hoje às 14:05", or with the date when it was not today.
fn moment_text(seconds: i64, lang: Language) -> Option<String> {
    let (day, month, hour, minute) = local_time(seconds)?;
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
    let today = local_time(i64::try_from(now).ok()?).is_some_and(|(d, m, _, _)| (d, m) == (day, month));
    Some(match (today, lang) {
        (true, Language::Pt) => format!("hoje às {hour:02}:{minute:02}"),
        (true, Language::En) => format!("today at {hour:02}:{minute:02}"),
        (false, Language::Pt) => format!("{day:02}/{month:02} às {hour:02}:{minute:02}"),
        (false, Language::En) => format!("{month:02}/{day:02} at {hour:02}:{minute:02}"),
    })
}

/// "Sincronizado às 14:05", with the date when it was not today.
fn synced_text(seconds: i64, lang: Language) -> Option<String> {
    let moment = moment_text(seconds, lang)?;
    let moment = moment.strip_prefix("hoje ").or_else(|| moment.strip_prefix("today ")).map_or(
        format!("{} {moment}", lang.text("em", "on")), str::to_owned);
    Some(format!("{} {moment}", lang.text("Sincronizado", "Synced")))
}

/// Market query of an item's own listing (not its set, not a contract).
fn market_query(item: &Item) -> Option<market::Query> {
    profile::data().ok()?.listing(item).into_iter()
        .find(|listing| !listing.set && listing.kind == profile_data::MarketKind::Order)
        .map(market::Query::new)
}

fn compact_u64(value: u64, lang: Language) -> String {
    match value {
        0..=9_999 => lang.number(value),
        10_000..=999_999 => format!("{}{}", value / 1_000, lang.text(" mil", "K")),
        _ => format!("{}M", value / 1_000_000),
    }
}

fn inventory_default() -> Option<PathBuf> {
    let root = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| {
        std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share"))
    })?;
    // The collector creates it at the first sync after install.
    Some(root.join("linuxframe/inventory.json"))
}

/// Account balances by snapshot field, plus ducats, which the game keeps as an item.
fn balances_of(account: &Account) -> std::collections::BTreeMap<String, u64> {
    let mut balances = account.currencies.clone();
    if let Some(ducats) = account.amount("/Lotus/Types/Items/MiscItems/PrimeBucks").filter(|_| !balances.is_empty()) {
        balances.insert("PrimeBucks".to_owned(), ducats);
    }
    balances
}

fn lock_path(database_dir: Option<&Path>) -> PathBuf {
    database_dir.map_or_else(|| std::env::temp_dir().join("linuxframe-coletor.lock"), |dir| dir.join("coletor.lock"))
}

/// Only one process follows the game: the holder of this lock. `None` when another holds it.
fn collector_lock(path: &Path) -> io::Result<Option<std::fs::File>> {
    use std::os::fd::AsRawFd;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    // SAFETY: flock on a descriptor this function owns; released when the file is dropped.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::EWOULDBLOCK) { Ok(None) } else { Err(error) }
}

/// `--record`: no window. Follows the game, rewrites the snapshot at each sync and records it
/// in the history, so every mission's loot is kept even with the app closed.
fn record(args: &Args) -> Result<(), Box<dyn std::error::Error>> {
    let file = args.inventory.clone().ok_or("informe --inventory com o arquivo do inventário")?;
    let database = args.database.clone().or_else(history::default_path).ok_or("sem pasta de dados")?;
    let mut history = history::History::open(&database)?;
    let lock = lock_path(database.parent());
    let _lock = loop {
        if let Some(held) = collector_lock(&lock)? {
            break held;
        }
        println!("Outro coletor está seguindo o jogo; aguardando.");
        thread::sleep(Duration::from_secs(30));
    };
    let save = |history: &mut history::History| -> Result<(), Box<dyn std::error::Error>> {
        let account = Account::load(&file)?;
        let Some(time) = account.synced else { return Ok(()) };
        if history.record(&account.revision, time, &balances_of(&account), account.stock(), &history::Coverage { group_of: &account.group_of, complete: &account.groups })? {
            println!("Sincronização {} gravada.", account.revision);
            diag::event("sincronizacao", serde_json::json!({ "revisao": account.revision, "itens": account.stock().len(), "grupos_completos": account.groups.len(), "rss_kb": diag::rss_kb() }));
        }
        Ok(())
    };
    if file.is_file() {
        save(&mut history)?;
    }
    linuxframe_inventory::watch::watch(&file, false, &mut |message| {
        println!("{message}");
        if message.starts_with("Inventário") {
            if let Err(error) = save(&mut history) {
                eprintln!("Falha ao gravar o histórico: {error}");
            }
        }
    })?;
    Ok(())
}

fn read_rewards(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let tables = farm::cached(&home_cache().join("drops")).ok_or("sem tabelas de drop no cache")?;
    let candidates = rewards::screen_names(&tables);
    // "jogo" reads the live game window, and saves the capture next to the binary's cwd.
    let image = if path.as_os_str() == "jogo" {
        let started = Instant::now();
        let capture = reward_screen::capture()?;
        println!("captura {}x{} em ({}, {}) em {} ms", capture.image.width(), capture.image.height(), capture.x, capture.y, started.elapsed().as_millis());
        capture.image.save("captura-jogo.png")?;
        capture.image
    } else {
        image::open(path)?.to_rgb8()
    };
    let mut ocr = reward_screen::Ocr::new()?;
    let started = Instant::now();
    let [x, y, width, height] = reward_screen::title_area(image.width(), image.height());
    let title = reward_screen::shows_reward_title(&image::imageops::crop_imm(&image, x, y, width, height).to_image(), &mut ocr);
    println!("título de recompensas: {title} em {} ms", started.elapsed().as_millis());
    let started = Instant::now();
    let names = reward_screen::read_rewards(&image, &mut ocr, &candidates);
    println!("{:?} em {} ms", names.iter().map(|reading| format!("{} @ {:.0}", reading.reward, reading.center)).collect::<Vec<_>>(), started.elapsed().as_millis());
    Ok(())
}

fn main() -> eframe::Result<()> {
    // glibc gives each thread its own malloc arena; with a dozen worker threads that alone
    // held ~90 MB of idle memory. Two arenas keep the app lean at no measurable cost.
    // SAFETY: mallopt only tunes the allocator and runs before any other thread starts.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    let mut args = Args::parse();
    diag::catch_panics();
    diag::event("inicio", serde_json::json!({ "versao": env!("CARGO_PKG_VERSION"), "args": std::env::args().skip(1).collect::<Vec<_>>() }));
    if args.install {
        if let Err(error) = install::install(args.inventory.as_deref(), args.art_dir.as_deref()) {
            eprintln!("Falha na instalação: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.inventory.is_none() {
        args.inventory = inventory_default();
    }
    if let Some(path) = &args.read_rewards {
        match read_rewards(path) {
            Ok(()) => return Ok(()),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    }
    if args.record {
        if let Err(error) = record(&args) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    // One window per session: opening the app again brings back the one waiting in the tray.
    let _single = if args.preview.is_none() && args.backdrop.is_none() {
        let path = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from).join("linuxframe-app.lock");
        match collector_lock(&path) {
            Ok(Some(mut held)) => {
                use std::io::Write;
                let _ = held.set_len(0).and_then(|()| write!(held, "{}", std::process::id()));
                Some(held)
            }
            Ok(None) => {
                if let Some(pid) = std::fs::read_to_string(&path).ok().and_then(|text| text.trim().parse::<u32>().ok()) {
                    let shown = std::process::Command::new("busctl").args(["--user", "call", &format!("org.kde.StatusNotifierItem-{pid}-1"),
                        "/StatusNotifierItem", "org.kde.StatusNotifierItem", "Activate", "ii", "0", "0"]).status().is_ok_and(|status| status.success());
                    if shown {
                        return Ok(());
                    }
                }
                None
            }
            Err(_) => None,
        }
    } else {
        None
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LinuxFrame")
        .with_app_id("local.LinuxFrame")
        .with_inner_size(vec2(1440., 910.)).with_min_inner_size(vec2(825., 550.))
        // An alpha surface lets the reward assistant's window be see-through; the main window
        // paints an opaque background.
        .with_transparent(true);
    if let Ok(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    // X11 (XWayland) instead of Wayland: only there can the reward assistant's window be placed
    // above the game, which runs under XWayland with Proton.
    // SAFETY: no other thread exists yet.
    unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    eframe::run_native(
        "LinuxFrame",
        // No vsync: XWayland holds the buffer swap of a covered window (the app behind the game),
        // which would hold the reward strip until the app is shown again.
        eframe::NativeOptions { viewport, vsync: false, ..Default::default() },
        Box::new(move |cc| Ok(Box::new(LinuxFrame::new(cc, args)?))),
    )
}
