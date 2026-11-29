use eframe::egui::Context;
use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use scraper::{Html, Selector};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

const API: &str = "https://wiki.warframe.com/api.php";

pub fn title(wiki: Option<&str>, candidate: Option<&str>) -> Option<String> {
    if let Some(path) = wiki.and_then(|url| url.strip_prefix("https://wiki.warframe.com/w/")) {
        let name = path.split(['?', '#']).next()?;
        return Some(percent_decode_str(name).decode_utf8_lossy().replace('_', " "));
    }
    candidate.filter(|value| !value.contains(['<', '>', '\n']) && value.chars().count() <= 128).map(str::to_owned)
}

pub fn link(title: &str, section: Option<&str>) -> String {
    let title = utf8_percent_encode(&title.replace(' ', "_"), NON_ALPHANUMERIC).to_string();
    let fragment = section.map(|anchor| format!("#{}", utf8_percent_encode(anchor, NON_ALPHANUMERIC)))
        .unwrap_or_default();
    format!("https://wiki.warframe.com/w/{title}{fragment}")
}

pub enum Lookup {
    Found(Excerpt),
    NoSection(String),
    Failed,
}

pub struct Excerpt {
    pub url: String,
    pub paragraphs: Vec<String>,
}

type Message = (String, Lookup);

pub struct Wiki {
    send: Sender<String>,
    receive: Receiver<Message>,
    cache: HashMap<String, Lookup>,
    pending: bool,
}

impl Wiki {
    pub fn new(ctx: &Context) -> Self {
        let context = ctx.clone();
        let (send, queue) = mpsc::channel::<String>();
        let (reply, receive) = mpsc::channel::<Message>();
        std::thread::spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(6))).build().into();
            let mut previous = None;
            for title in queue {
                let result = lookup(&agent, &title, &mut previous).unwrap_or(Lookup::Failed);
                if reply.send((title, result)).is_err() {
                    break;
                }
                context.request_repaint();
            }
        });
        Self { send, receive, cache: HashMap::new(), pending: false }
    }

    pub fn poll(&mut self) {
        if let Ok((title, result)) = self.receive.try_recv() {
            self.pending = false;
            if self.cache.len() >= 256 {
                self.cache.clear();
            }
            self.cache.insert(title, result);
        }
    }

    pub fn pending(&self) -> bool {
        self.pending
    }

    pub fn get(&mut self, title: &str, retry: bool) -> Option<&Lookup> {
        if retry {
            self.cache.remove(title);
        }
        if !self.pending && !self.cache.contains_key(title) {
            if self.send.send(title.to_owned()).is_ok() {
                self.pending = true;
            } else {
                self.cache.insert(title.to_owned(), Lookup::Failed);
            }
        }
        self.cache.get(title)
    }
}

#[derive(Deserialize)]
struct ApiResult {
    parse: Option<Page>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    code: String,
}

#[derive(Deserialize)]
struct Page {
    title: String,
    pageid: u64,
    #[serde(default)]
    sections: Vec<Section>,
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Section {
    anchor: String,
    index: String,
    line: String,
}

fn request(
    agent: &ureq::Agent,
    page: (&str, &str),
    section: Option<&str>,
    previous: &mut Option<Instant>,
) -> Option<ApiResult> {
    if let Some(time) = previous {
        std::thread::sleep(Duration::from_millis(800).saturating_sub(time.elapsed()));
    }
    *previous = Some(Instant::now());
    let mut request = agent.get(API)
        .header("User-Agent", "LinuxFrame/0.1 (desktop inventory profile)")
        .query("action", "parse")
        .query("format", "json")
        .query("formatversion", "2")
        .query("redirects", "1")
        .query(page.0, page.1);
    if let Some(section) = section {
        request = request.query("section", section).query("prop", "text").query("disableeditsection", "1");
    } else {
        request = request.query("prop", "sections");
    }
    request.call().ok()?.body_mut().with_config().limit(1024 * 1024).read_json().ok()
}

fn lookup(agent: &ureq::Agent, title: &str, previous: &mut Option<Instant>) -> Option<Lookup> {
    let result = request(agent, ("page", title), None, previous)?;
    let Some(page) = result.parse else {
        if result.error.is_some_and(|err| err.code == "missingtitle") {
            return Some(Lookup::NoSection(format!(
                "https://wiki.warframe.com/w/Special:Search?search={}",
                utf8_percent_encode(title, NON_ALPHANUMERIC),
            )));
        }
        return None;
    };
    let Some(section) = page.sections.iter().find(|section| {
        let label = section.line.to_ascii_lowercase();
        matches!(label.trim(), "acquisition" | "obtaining" | "how to obtain" | "drop locations"
            | "how to get" | "availability" | "sources" | "blueprint acquisition")
            || label.ends_with(" acquisition")
    }) else {
        return Some(Lookup::NoSection(link(&page.title, None)));
    };
    let url = link(&page.title, Some(&section.anchor));
    let acquisition = request(agent, ("pageid", &page.pageid.to_string()), Some(&section.index), previous)?.parse?;
    let paragraphs = paragraphs(&acquisition.text);
    if paragraphs.is_empty() {
        return Some(Lookup::NoSection(url));
    }
    Some(Lookup::Found(Excerpt { url, paragraphs }))
}

fn paragraphs(html: &str) -> Vec<String> {
    let page = Html::parse_fragment(html);
    let selector = Selector::parse(".mw-parser-output > p, .mw-parser-output > ul > li, .mw-parser-output > ol > li")
        .expect("seletores fixos");
    let mut remaining = 1600;
    let mut entries = Vec::new();
    for node in page.select(&selector) {
        let text = node.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() || text.starts_with("Sourced from the official drop table repository.") {
            continue;
        }
        let length = text.chars().count();
        if length > remaining {
            let cut: String = text.chars().take(remaining).collect();
            if let Some((prefix, _)) = cut.rsplit_once(' ') {
                entries.push(format!("{prefix}…"));
            }
            break;
        }
        entries.push(text);
        remaining -= length;
        if entries.len() == 7 || remaining < 40 {
            break;
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpt_keeps_source_text_and_ignores_crafting_table() {
        let text = paragraphs(r#"<div class="mw-parser-output"><p>Blueprint from the <a>Market</a>.</p><table><tr><td>Manufacturing</td></tr></table></div>"#);
        assert_eq!(text, ["Blueprint from the Market."]);
        assert_eq!(title(Some("https://wiki.warframe.com/w/Ash%2FPrime#Acquisition"), None).as_deref(), Some("Ash/Prime"));
    }
}
