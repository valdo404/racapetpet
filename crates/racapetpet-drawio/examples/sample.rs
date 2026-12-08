//! Writes the M0 sample diagram: `cargo run -p racapetpet-drawio --example sample > sample.drawio`.
//! Pass `--compress` for draw.io's compressed payload.

#[path = "../tests/common/mod.rs"]
mod common;

fn main() -> Result<(), racapetpet_drawio::Error> {
    let options = racapetpet_drawio::Options {
        compress: std::env::args().any(|a| a == "--compress"),
        ..Default::default()
    };
    print!(
        "{}",
        racapetpet_drawio::write(&[common::sample()], &options)?
    );
    Ok(())
}
