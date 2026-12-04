//! "Encontrou um problema?" and donations. A report opens GitHub's new-issue page already filled
//! in, so the player reviews the text and sends it with their own account; the app holds no token.

use crate::{design::*, locale::Language};
use eframe::egui::{self, RichText};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};

pub const REPOSITORY: &str = "https://github.com/mnstechbr/LinuxFrame";
pub const DONATE: &str = "https://github.com/sponsors/mnstechbr";

/// The new-issue address with title and body; the description's first line is the title.
pub fn issue_url(description: &str, environment: &str) -> String {
    let title: String = description.lines().find(|line| !line.trim().is_empty()).unwrap_or("Problema").trim().chars().take(80).collect();
    let body = format!("{}\n\n---\n{environment}", description.trim());
    let encode = |text: &str| utf8_percent_encode(text, NON_ALPHANUMERIC).to_string();
    format!("{REPOSITORY}/issues/new?labels=relato&title={}&body={}", encode(&title), encode(&body))
}

/// App version, system and session, plus the error the app is showing, if any.
pub fn environment(page: &str, error: Option<&str>) -> String {
    #[cfg(windows)]
    let system = crate::win::os_version();
    #[cfg(unix)]
    let system = std::fs::read_to_string("/etc/os-release").ok()
        .and_then(|text| text.lines().find_map(|line| line.strip_prefix("PRETTY_NAME=").map(|name| name.trim_matches('"').to_owned())))
        .unwrap_or_else(|| "Linux".into());
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    format!(
        "- LinuxFrame {}\n- Sistema: {system} ({desktop} {session})\n- Tela: {page}\n- Erro exibido: {}",
        env!("CARGO_PKG_VERSION"), error.unwrap_or("nenhum"),
    )
}

/// The report window; `draft` is `None` while closed.
pub fn dialog(ctx: &egui::Context, draft: &mut Option<String>, environment: &str, lang: Language) {
    let Some(text) = draft else { return };
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::new("relatar-problema")).show(ctx, |ui| {
        ui.set_width(460.);
        ui.label(RichText::new(lang.text("Encontrou um problema?", "Found a problem?")).font(pixel(20.)).color(INK));
        ui.add_space(6.);
        ui.label(RichText::new(lang.text(
            "Conte o que aconteceu e o que você esperava. O GitHub abre com o relato pronto para você revisar e enviar.",
            "Tell what happened and what you expected. GitHub opens with the report ready for you to review and send.",
        )).color(MUTED));
        ui.add_space(8.);
        let field = ui.add(egui::TextEdit::multiline(text).desired_rows(7).desired_width(f32::INFINITY)
            .hint_text(lang.text("Ex.: a faixa de recompensas não apareceu na fissura Axi…", "E.g.: the reward strip did not show in an Axi fissure…")));
        if text.is_empty() && !field.has_focus() {
            field.request_focus();
        }
        ui.add_space(6.);
        ui.label(RichText::new(lang.text("Vai junto:", "Also sent:")).size(11.).color(MUTED));
        ui.label(RichText::new(environment).size(11.).color(SOFT));
        ui.add_space(10.);
        ui.horizontal(|ui| {
            let ready = !text.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new(lang.text("Abrir no GitHub", "Open on GitHub"))).clicked() {
                ctx.open_url(egui::OpenUrl::new_tab(issue_url(text, environment)));
                close = true;
            }
            if ui.button(lang.text("Cancelar", "Cancel")).clicked() {
                close = true;
            }
        });
    });
    if close || modal.should_close() {
        *draft = None;
    }
}

/// What the release check found.
#[derive(Clone, PartialEq)]
pub enum Update {
    Checking,
    Current,
    /// A newer published version: its tag and, when this install can update itself, the
    /// installer to download (the Setup on Windows, the RPM on Fedora).
    Newer(String, Option<String>),
    /// The check could not be made (offline, repository private, nothing published).
    Unknown,
}

/// Latest published release compared with this build, checked once per run in the background.
pub fn update(ctx: &egui::Context) -> Update {
    use std::sync::{Arc, Mutex, OnceLock};
    static STATE: OnceLock<Arc<Mutex<Update>>> = OnceLock::new();
    let state = STATE.get_or_init(|| {
        let state = Arc::new(Mutex::new(Update::Checking));
        let (shared, ctx) = (state.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("versao".into()).spawn(move || {
            let found = latest().map_or(Update::Unknown, |(tag, installer)| {
                if newer(&tag, env!("CARGO_PKG_VERSION")) { Update::Newer(tag, installer) } else { Update::Current }
            });
            if let Ok(mut state) = shared.lock() {
                *state = found;
            }
            ctx.request_repaint();
        });
        state
    });
    state.lock().map_or(Update::Unknown, |state| state.clone())
}

/// The latest release's tag and the installer for this system among its files.
fn latest() -> Option<(String, Option<String>)> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(8))).build().into();
    let api = REPOSITORY.replace("https://github.com/", "https://api.github.com/repos/");
    let mut response = agent.get(format!("{api}/releases/latest"))
        .header("User-Agent", "LinuxFrame/0.1 (update check)").header("Accept", "application/vnd.github+json").call().ok()?;
    let value: serde_json::Value = response.body_mut().read_json().ok()?;
    let tag = value["tag_name"].as_str()?.to_owned();
    let installer = value["assets"].as_array().into_iter().flatten()
        .filter(|asset| asset["name"].as_str().is_some_and(is_installer))
        .find_map(|asset| asset["browser_download_url"].as_str().map(str::to_owned))
        .filter(|_| can_install());
    Some((tag, installer))
}

#[cfg(windows)]
fn is_installer(name: &str) -> bool {
    name.starts_with("LinuxFrame-Setup") && name.ends_with(".exe")
}

#[cfg(unix)]
fn is_installer(name: &str) -> bool {
    name.ends_with(".x86_64.rpm")
}

/// Windows: always (the Setup installs per user). Linux: only the RPM install in /usr/bin, on a
/// system with dnf and pkexec to ask for the password.
fn can_install() -> bool {
    #[cfg(windows)]
    return true;
    #[cfg(unix)]
    {
        let installed = std::env::current_exe().is_ok_and(|exe| exe.starts_with("/usr/bin"));
        installed && ["/usr/bin/dnf", "/usr/bin/pkexec"].iter().all(|tool| std::path::Path::new(tool).exists())
    }
}

/// Where "Atualizar agora" is.
#[derive(Clone, PartialEq)]
pub enum Install {
    Idle,
    Working,
    Failed(String),
    /// Installed (Linux) or the Setup is running (Windows): the app closes now and opens again.
    Done,
}

fn install_state() -> &'static std::sync::Mutex<Install> {
    static STATE: std::sync::OnceLock<std::sync::Mutex<Install>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(Install::Idle))
}

pub fn installing() -> Install {
    install_state().lock().map_or(Install::Idle, |state| state.clone())
}

/// Downloads `url` and installs it in the background.
pub fn install(url: String, ctx: &egui::Context) {
    let set = |state: Install| if let Ok(mut current) = install_state().lock() { *current = state };
    set(Install::Working);
    let ctx = ctx.clone();
    let _ = std::thread::Builder::new().name("atualizar".into()).spawn(move || {
        let outcome = download(&url).and_then(|file| run_installer(&file));
        set(outcome.map_or_else(Install::Failed, |()| Install::Done));
        ctx.request_repaint();
    });
}

fn download(url: &str) -> Result<std::path::PathBuf, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(600))).build().into();
    let mut response = agent.get(url).header("User-Agent", "LinuxFrame/0.1 (update)").call().map_err(|error| error.to_string())?;
    let name = url.rsplit('/').next().unwrap_or("linuxframe-update");
    let folder = crate::platform::cache_dir();
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let path = folder.join(name);
    let mut file = std::fs::File::create(&path).map_err(|error| error.to_string())?;
    std::io::copy(&mut response.body_mut().with_config().limit(500 << 20).reader(), &mut file).map_err(|error| error.to_string())?;
    Ok(path)
}

/// The Setup closes this app, installs and opens the new version.
#[cfg(windows)]
fn run_installer(setup: &std::path::Path) -> Result<(), String> {
    std::process::Command::new(setup).args(["/SILENT", "/SUPPRESSMSGBOXES", "/CLOSEAPPLICATIONS", "/NORESTART"]).spawn().map(drop).map_err(|error| error.to_string())
}

/// dnf through pkexec (the system asks for the password), then a new app once this one closes.
#[cfg(unix)]
fn run_installer(rpm: &std::path::Path) -> Result<(), String> {
    let status = std::process::Command::new("pkexec").arg("dnf").arg("install").arg("-y").arg(rpm).status().map_err(|error| error.to_string())?;
    match status.code() {
        Some(0) => {}
        Some(126 | 127) => return Err("senha não confirmada".into()),
        _ => return Err(format!("o dnf falhou ({status})")),
    }
    std::process::Command::new("sh").args(["-c", "sleep 2; exec /usr/bin/linuxframe"]).spawn().map(drop).map_err(|error| error.to_string())
}

/// Whether release tag `tag` ("v0.2.0") is newer than `version` ("0.1.0").
fn newer(tag: &str, version: &str) -> bool {
    let parts = |text: &str| -> Vec<u64> { text.trim_start_matches('v').split('.').map(|part| part.parse().unwrap_or(0)).collect() };
    parts(tag) > parts(version)
}

#[cfg(test)]
mod tests {
    #[test]
    fn release_tags_compare_by_number() {
        assert!(super::newer("v0.10.0", "0.9.3"));
        assert!(super::newer("v0.1.1", "0.1.0"));
        assert!(!super::newer("v0.1.0", "0.1.0"));
        assert!(!super::newer("v0.0.9", "0.1.0"));
    }

    use super::*;

    #[test]
    fn issue_link_carries_title_and_body() {
        let url = issue_url("\nFaixa não abriu\nna fissura", "- LinuxFrame 0.1");
        assert!(url.starts_with("https://github.com/mnstechbr/LinuxFrame/issues/new?"));
        assert!(url.contains("title=Faixa%20n%C3%A3o%20abriu&"));
        assert!(url.contains("LinuxFrame%200%2E1"));
    }
}
