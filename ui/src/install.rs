//! `linuxframe --install`: puts this binary, its menu entry and icon in the user's home, so the
//! app runs from the menu without the project folder. Everything the app needs at run time is
//! inside the binary; only Tesseract (for the reward assistant) comes from the system.

use std::{
    fs,
    path::{Path, PathBuf},
};

const DESKTOP_ID: &str = "local.LinuxFrame.desktop";

/// On Windows the setup program does all of this.
#[cfg(windows)]
pub fn install(_inventory: Option<&Path>, _art_dir: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    Err("no Windows, instale pelo LinuxFrame-Setup.exe".into())
}

#[cfg(unix)]
pub fn install(inventory: Option<&Path>, art_dir: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME não definido")?);
    let data = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);

    let bin = home.join(".local/bin/linuxframe");
    let current = std::env::current_exe()?;
    if fs::canonicalize(&current)? != fs::canonicalize(&bin).unwrap_or_default() {
        fs::create_dir_all(bin.parent().ok_or("caminho inválido")?)?;
        // Copy beside and rename, so a running copy of the app is not overwritten in place.
        let staging = bin.with_extension("new");
        fs::copy(&current, &staging)?;
        fs::rename(&staging, &bin)?;
    }
    println!("Programa: {}", bin.display());

    let icon = data.join("icons/hicolor/256x256/apps/linuxframe.png");
    fs::create_dir_all(icon.parent().ok_or("caminho inválido")?)?;
    image::load_from_memory(crate::design::EMBLEM)?.resize(256, 256, image::imageops::FilterType::Nearest).save(&icon)?;

    let desktop = data.join("applications").join(DESKTOP_ID);
    fs::create_dir_all(desktop.parent().ok_or("caminho inválido")?)?;
    fs::write(&desktop, include_str!("../local.LinuxFrame.desktop").replace("Exec=linuxframe", &format!("Exec={}", exec_quote(&bin.display().to_string()))))?;
    println!("Menu: {}", desktop.display());

    // Data the app already used from other places carries over, without replacing anything.
    let own = data.join("linuxframe");
    fs::create_dir_all(&own)?;
    let target = own.join("inventory.json");
    if let (Some(source), false) = (inventory, target.exists()) {
        fs::copy(source, &target)?;
        println!("Inventário copiado de {}", source.display());
    }
    let cache = std::env::var_os("XDG_CACHE_HOME").map_or_else(|| home.join(".cache"), PathBuf::from).join("linuxframe/images");
    if let Some(source) = art_dir.filter(|source| *source != cache) {
        fs::create_dir_all(&cache)?;
        let mut copied = 0;
        for entry in fs::read_dir(source)?.flatten() {
            let to = cache.join(entry.file_name());
            if entry.file_type()?.is_file() && !to.exists() {
                fs::copy(entry.path(), to)?;
                copied += 1;
            }
        }
        println!("Imagens copiadas para o cache: {copied}");
    }

    if crate::reward_screen::Ocr::new().is_err() {
        println!("\nO assistente de recompensas precisa do Tesseract: sudo dnf install tesseract (ou apt install tesseract-ocr).");
    }
    println!("\nPronto: abra o LinuxFrame pelo menu de aplicativos.");
    Ok(())
}

/// A path as one desktop-entry Exec argument: quoted, with `"`, `` ` ``, `$` and `\\` escaped.
fn exec_quote(path: &str) -> String {
    let mut quoted = String::from('"');
    for char in path.chars() {
        if matches!(char, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(char);
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    #[test]
    fn exec_path_with_spaces_stays_one_argument() {
        assert_eq!(super::exec_quote("/home/a b/.local/bin/linuxframe"), "\"/home/a b/.local/bin/linuxframe\"");
        assert_eq!(super::exec_quote("/x/$y"), "\"/x/\\$y\"");
    }
}
