pub mod capture;
pub mod comparison;
pub mod inventory;
pub mod watch;

use serde::Serialize;
use std::{
    error::Error,
    fs,
    io::{self, BufWriter, Write},
    path::Path,
};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let directory = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    {
        let mut output = BufWriter::new(temporary.as_file_mut());
        serde_json::to_writer_pretty(&mut output, value)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    temporary.persist(path)?;
    Ok(())
}
