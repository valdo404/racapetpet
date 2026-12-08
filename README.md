# racapetpet

Mermaid → draw.io and PlantUML → draw.io converters, in Rust. Output diagrams are made of
native, editable draw.io shapes. See [PLAN.md](PLAN.md) for the design and milestones.

## Layout

| Path | Content |
|---|---|
| `crates/racapetpet-ir` | Source-independent diagram IR: free-form semantics (open `kind`, stereotypes, typed properties) and drawing (shape, bounds, style) |
| `crates/racapetpet-drawio` | IR → `.drawio` (`mxfile`) writer, plain or compressed; semantics kept as cell data, custom shapes as stencils |
| `crates/racapetpet-svg` | Reads a renderer's SVG as a browser would (CSS via Servo's `cssparser` and `selectors`, colors via `cssparser-color`, fonts, HTML labels): outlines, paint and text of each element |
| `crates/racapetpet-mermaid` | Mermaid → IR (flowchart, class, state, ER, sequence, C4): exact geometry from merman's layout snapshot, appearance and rich text from merman's SVG |
| `crates/racapetpet-cli` | `racapetpet` binary |
| `examples/` | Sample inputs and outputs (kept up to date by tests) |
| `specs/` | Reference submodules (PlantUML, Mermaid 12.4.1, draw.io, mxGraph) |

## Usage

```sh
cargo run -p racapetpet-cli -- convert diagram.mmd -o diagram.drawio   # --compress for draw.io's packed format
# Fonts: @font-face and Google Fonts (catalog fetched at run time) load in draw.io through
# `fontSource`; --font "Corp Sans=https://cdn.example/corp.css" declares others,
# --no-web-fonts skips the Google Fonts catalog
cargo run -p racapetpet-cli -- check docs/*.mmd                       # CI: non-zero exit on failure
```

Approximations (unsupported shapes, dropped invisible links…) are reported as warnings on stderr.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
git submodule update --init --depth 1   # only to browse the specs
```
