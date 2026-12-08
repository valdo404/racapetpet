//! `racapetpet`: converts Mermaid (and later PlantUML) diagrams to draw.io files.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert one diagram to a .drawio file.
    Convert {
        /// Input file, or `-` for standard input.
        input: PathBuf,
        /// Output file; standard output when omitted.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Source language; guessed from the extension, then the content, when omitted.
        #[arg(long, value_enum)]
        from: Option<Language>,
        /// Store pages as draw.io's compressed payload.
        #[arg(long)]
        compress: bool,
    },
    /// Convert without writing anything; exit code reports success (for CI).
    Check {
        /// Input files.
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Language {
    Mermaid,
    Plantuml,
}

fn read(input: &Path) -> anyhow::Result<String> {
    if input == Path::new("-") {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text)?;
        Ok(text)
    } else {
        std::fs::read_to_string(input).with_context(|| format!("reading {}", input.display()))
    }
}

fn detect(input: &Path, text: &str) -> Language {
    match input.extension().and_then(|e| e.to_str()) {
        Some("puml" | "plantuml" | "pu" | "iuml") => Language::Plantuml,
        Some("mmd" | "mermaid") => Language::Mermaid,
        _ if text.trim_start().starts_with("@start") => Language::Plantuml,
        _ => Language::Mermaid,
    }
}

fn convert(input: &Path, from: Option<Language>) -> anyhow::Result<racapetpet_mermaid::Conversion> {
    let text = read(input)?;
    match from.unwrap_or_else(|| detect(input, &text)) {
        Language::Mermaid => Ok(racapetpet_mermaid::convert(&text)?),
        Language::Plantuml => bail!("PlantUML is not supported yet (milestone M2)"),
    }
}

fn warn(input: &Path, warnings: &[String]) {
    for warning in warnings {
        eprintln!("warning: {}: {warning}", input.display());
    }
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Convert {
            input,
            output,
            from,
            compress,
        } => {
            let conversion = convert(&input, from)?;
            warn(&input, &conversion.warnings);
            let options = racapetpet_drawio::Options {
                compress,
                ..Default::default()
            };
            let xml = racapetpet_drawio::write(&[conversion.diagram], &options)?;
            match output {
                Some(path) => std::fs::write(&path, xml)
                    .with_context(|| format!("writing {}", path.display()))?,
                None => print!("{xml}"),
            }
        }
        Command::Check { inputs } => {
            let mut failed = 0;
            for input in &inputs {
                match convert(input, None) {
                    Ok(conversion) => warn(input, &conversion.warnings),
                    Err(error) => {
                        eprintln!("error: {}: {error:#}", input.display());
                        failed += 1;
                    }
                }
            }
            if failed > 0 {
                bail!("{failed} of {} file(s) failed", inputs.len());
            }
        }
    }
    Ok(())
}
