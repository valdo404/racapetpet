# racapetpet

Mermaid → draw.io and PlantUML → draw.io converters, in Rust. Output diagrams are made of
native, editable draw.io shapes. See [PLAN.md](PLAN.md) for the design and milestones.

## Layout

| Path | Content |
|---|---|
| `crates/racapetpet-ir` | Positioned, source-independent diagram IR and its validation |
| `crates/racapetpet-drawio` | IR → `.drawio` (`mxfile`) writer, plain or compressed |
| `crates/racapetpet-mermaid` | Mermaid → IR, through merman's layout snapshot (flowchart, class, state, ER, sequence, C4) |
| `crates/racapetpet-cli` | `racapetpet` binary |
| `examples/` | Sample inputs and outputs (kept up to date by tests) |
| `specs/` | Reference submodules (PlantUML, Mermaid 12.4.1, draw.io, mxGraph) |

## Usage

```sh
cargo run -p racapetpet-cli -- convert diagram.mmd -o diagram.drawio   # --compress for draw.io's packed format
cargo run -p racapetpet-cli -- check docs/*.mmd                       # CI: non-zero exit on failure
```

Approximations (unsupported shapes, dropped invisible links…) are reported as warnings on stderr.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
git submodule update --init --depth 1   # only to browse the specs
```
