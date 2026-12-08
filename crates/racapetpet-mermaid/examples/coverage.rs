//! How much of each diagram took its appearance from the rendered SVG:
//! `cargo run --example coverage -- fixtures/*.mmd`. Lists nodes and edges left unstyled.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in std::env::args().skip(1) {
        let source = std::fs::read_to_string(&path)?;
        let conversion = match racapetpet_mermaid::convert(&source) {
            Ok(c) => c,
            Err(e) => {
                println!("{path}: error {e}");
                continue;
            }
        };
        let d = &conversion.diagram;
        let bare_nodes: Vec<&str> = d
            .nodes
            .iter()
            .filter(|n| {
                n.style.font_family.is_none() && n.style.fill.is_none() && n.style.stroke.is_none()
            })
            .map(|n| n.id.as_str())
            .collect();
        let bare_edges: Vec<&str> = d
            .edges
            .iter()
            .filter(|e| e.style.stroke.is_none())
            .map(|e| e.id.as_str())
            .collect();
        let warnings: Vec<&String> = conversion
            .warnings
            .iter()
            .filter(|w| w.contains("appearance"))
            .collect();
        if !bare_nodes.is_empty() || !bare_edges.is_empty() || !warnings.is_empty() {
            println!(
                "{path}: {}/{} nodes, {}/{} edges unstyled {bare_nodes:?} {bare_edges:?} {warnings:?}",
                bare_nodes.len(),
                d.nodes.len(),
                bare_edges.len(),
                d.edges.len()
            );
        }
    }
    Ok(())
}
