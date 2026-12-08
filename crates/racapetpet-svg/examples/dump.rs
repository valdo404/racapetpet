//! Lists keyed elements of an SVG: `cargo run --example dump -- file.svg [attribute]`.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: dump <file.svg> [attribute]")?;
    let attribute = args.next().unwrap_or_else(|| "id".to_owned());
    let svg = std::fs::read_to_string(path)?;
    let elements = racapetpet_svg::elements_with(&svg, |n| {
        n.attribute(attribute.as_str()).map(str::to_owned)
    })?;
    for (key, element) in elements {
        println!(
            "{key}: origin {:?} paint {:?}",
            element.origin, element.paint
        );
        for label in &element.labels {
            println!(
                "  label {:?} {:?} font {:?}",
                label.text, label.bounds, label.font
            );
        }
        for part in &element.parts {
            println!("  part {} {:?}", part.class, part.bounds);
        }
    }
    Ok(())
}
