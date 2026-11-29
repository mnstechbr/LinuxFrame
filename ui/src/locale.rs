use clap::ValueEnum;
use eframe::egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Pt,
    En,
}

impl Language {
    pub fn text<'a>(self, portuguese: &'a str, english: &'a str) -> &'a str {
        match self {
            Self::Pt => portuguese,
            Self::En => english,
        }
    }

    pub fn of(ui: &Ui) -> Self {
        ui.data(|data| data.get_temp(Id::new("linuxframe-language")).unwrap_or_default())
    }

    /// The language the app shows, for threads that only have the context.
    pub fn current(ctx: &eframe::egui::Context) -> Self {
        ctx.data(|data| data.get_temp(Id::new("linuxframe-language")).unwrap_or_default())
    }

    pub fn install(self, ctx: &eframe::egui::Context) {
        ctx.data_mut(|data| data.insert_temp(Id::new("linuxframe-language"), self));
    }

    pub fn number(self, value: u64) -> String {
        let raw = value.to_string();
        let mut result = String::new();
        for (index, ch) in raw.chars().enumerate() {
            if index > 0 && (raw.len() - index).is_multiple_of(3) {
                result.push(match self { Self::Pt => '.', Self::En => ',' });
            }
            result.push(ch);
        }
        result
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Preferences {
    #[serde(default)]
    language: Language,
}

fn config_path() -> Option<PathBuf> {
    let folder = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
    })?;
    Some(folder.join("linuxframe/settings.json"))
}

pub fn load() -> Language {
    config_path().and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<Preferences>(&bytes).ok())
        .unwrap_or_default().language
}

pub fn save(language: Language) -> io::Result<()> {
    let path = config_path().ok_or_else(|| io::Error::other("XDG_CONFIG_HOME/HOME"))?;
    let directory = path.parent().ok_or_else(|| io::Error::other("Config directory"))?;
    fs::create_dir_all(directory)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temporary = directory.join(format!(".settings-{}-{stamp}.tmp", std::process::id()));
    let bytes = serde_json::to_vec_pretty(&Preferences { language })?;
    fs::write(&temporary, bytes)?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(temporary);
        return Err(error);
    }
    Ok(())
}
