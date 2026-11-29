use clap::Parser;
use flate2::read::MultiGzDecoder;
use linuxframe_inventory::{
    capture::{find_process, install_interrupt_handler, stopped, Collector, MAX_BODY},
    invalid, inventory::Snapshot, watch::{watch, LIVE}, write_json, Result,
};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

const DISK: &str = "arquivo_local";

#[derive(Parser)]
#[command(about = "Exporta um snapshot de inventário do Warframe no Linux/Proton.")]
struct Args {
    /// Arquivo local com o inventário original em JSON ou JSON.GZ.
    #[arg(long, conflicts_with_all = ["probe", "watch"])]
    input: Option<PathBuf>,
    /// Destino da exportação em JSON.
    #[arg(long, required_unless_present = "probe")]
    output: Option<PathBuf>,
    /// Segundos de espera na captura avulsa.
    #[arg(long, default_value_t = 75.0)]
    wait: f64,
    /// Localiza as filas da sessão sem exportar.
    #[arg(long, conflicts_with = "watch")]
    probe: bool,
    /// Mostra contagens sem imprimir o conteúdo dos buffers.
    #[arg(long)]
    diagnostics: bool,
    /// Atualiza o arquivo a cada nova sincronização até Ctrl+C.
    #[arg(long)]
    watch: bool,
}

fn load(path: &Path) -> Result<Option<Snapshot>> {
    let file = File::open(path)?;
    let source: Box<dyn Read> = if path.extension().is_some_and(|extension| extension == "gz") {
        Box::new(MultiGzDecoder::new(file))
    } else {
        Box::new(file)
    };
    let mut data = Vec::new();
    source.take(MAX_BODY as u64 + 1).read_to_end(&mut data)?;
    Ok((data.len() <= MAX_BODY).then(|| Snapshot::parse(&data)).flatten())
}

fn run(args: Args) -> Result<u8> {
    if !args.wait.is_finite() || args.wait <= 0.0 || args.wait > 600.0 {
        return Err(invalid("--wait deve estar entre 0 e 600 segundos.").into());
    }
    if args.watch {
        println!("Pressione Ctrl+C para encerrar.");
        watch(args.output.as_deref().ok_or_else(|| invalid("--output é obrigatório"))?, args.diagnostics, &mut |message| {
            println!("{message}");
            let _ = io::stdout().flush();
        })?;
        return Ok(0);
    }
    let (snapshot, source) = if let Some(path) = args.input {
        (load(&path)?, DISK)
    } else {
        let Some(process) = find_process()? else {
            eprintln!("Warframe não encontrado.");
            return Ok(2);
        };
        let mut collector = Collector::open(&process)?;
        let count = collector.reader_count();
        println!("Leitores da resposta de sincronização: {count}");
        io::stdout().flush()?;
        if args.probe {
            return Ok(if count == 0 { 3 } else { 0 });
        }
        let deadline = Instant::now() + Duration::from_secs_f64(args.wait);
        let snapshot = if count > 0 { collector.next_batch(Some(deadline), args.diagnostics).and_then(|mut batch| batch.pop()) } else { None };
        (snapshot, LIVE)
    };
    let Some(snapshot) = snapshot else {
        if stopped() {
            return Ok(0);
        }
        eprintln!("Nenhum documento integral de inventário foi validado.");
        return Ok(4);
    };
    let result = snapshot.export(source);
    write_json(args.output.as_deref().ok_or_else(|| invalid("--output é obrigatório"))?, &result)?;
    let rows: usize = result.categorias.values().map(Vec::len).sum();
    println!("Snapshot validado. Categorias: {}, registros: {rows}, revisão: {}.", result.categorias.len(), result.issue_count());
    Ok(0)
}

fn main() -> ExitCode {
    let args = Args::parse();
    match install_interrupt_handler().map_err(Into::into).and_then(|()| run(args)) {
        Ok(code) => {
            if stopped() {
                eprintln!("Captura encerrada.");
            }
            ExitCode::from(code)
        }
        Err(error) => {
            eprintln!("Leitura indisponível: {error}");
            ExitCode::from(3)
        }
    }
}
