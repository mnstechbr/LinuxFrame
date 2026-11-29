use clap::Parser;
use linuxframe_inventory::{comparison::{compare, read_totals}, Result};
use std::{io::{self, BufWriter, Write}, path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(about = "Compara IDs e quantidades de dois inventários do Warframe.")]
struct Args {
    extraction: PathBuf,
    reference: PathBuf,
}

fn run(args: Args) -> Result<bool> {
    let extracted = read_totals(&args.extraction)?;
    let reference = read_totals(&args.reference)?;
    let report = compare(&extracted, &reference);
    let mut output = BufWriter::new(io::stdout().lock());
    serde_json::to_writer_pretty(&mut output, &report)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(report.differences.is_empty())
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(equal) => ExitCode::from(u8::from(!equal)),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}
