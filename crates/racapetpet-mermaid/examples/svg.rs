//! Prints what Mermaid renders for a file:
//! `cargo run --example svg -- diagram.mmd [layout]` (SVG, or the layout snapshot as JSON).

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: svg <file.mmd> [layout]")?;
    let source = std::fs::read_to_string(path)?;
    if args.next().as_deref() == Some("layout") {
        let json = racapetpet_mermaid::layout_json(&source)?;
        println!("{}", serde_json::to_string_pretty(&json)?);
    } else {
        println!("{}", racapetpet_mermaid::render_svg(&source)?);
    }
    Ok(())
}
