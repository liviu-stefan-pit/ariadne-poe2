# Contributing to Ariadne

Ariadne is a free, native Path of Exile 2 passive-tree planner written in Rust
(egui/eframe on wgpu, also built for the web). It is an independent project and is
**not affiliated with, endorsed by, or sponsored by Grinding Gear Games**. Path of
Exile and related names are trademarks of Grinding Gear Games.

## Ground rules

- **No GGG logos, art or branding** in the code, UI, docs or screenshots that you
  add. Tree art comes only from GGG's own export and stays in the data step below.
- **Keep the non-affiliation notice** in the README and anywhere the project
  introduces itself (about pages, release notes).
- **No paid features.** Ariadne stays free. No accounts, ads, subscriptions or
  paywalled functionality.
- **Keep tests to critical logic.** Unit-test the parts where a bug would corrupt
  a build or the data (tree parsing, path/allocation rules, serialization). Don't
  add tests for trivial getters or for visuals; check UI changes by running the app.

## Getting the game data

GGG's official passive-tree export is **not** part of this repository: it has no
licence that allows redistribution, so it is gitignored. To run the real-tree
tests and the app with real data, clone it into the ignored folder:

```powershell
git clone https://github.com/grindinggear/poe2-skilltree-export.git data/upstream/poe2-skilltree-export
```

Never commit anything under `data/upstream/`.

## Building and running

You need a recent stable Rust toolchain. `rust-toolchain.toml` selects stable and
installs `rustfmt`, `clippy` and the `wasm32-unknown-unknown` target automatically
when you use rustup.

```powershell
cargo run -p app                                  # desktop app
cargo check -p app --target wasm32-unknown-unknown  # web build check
```

## Before you open a pull request

Run the same checks CI runs:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p app --target wasm32-unknown-unknown
```

CI runs these on Windows and Ubuntu, after cloning the data export above.

On Ubuntu, egui needs a few system packages (CI installs them): `libxkbcommon-dev`,
`libwayland-dev`, `libx11-dev`, `libxcursor-dev`, `libxi-dev`, `libxrandr-dev`,
`libgl1-mesa-dev`, `libudev-dev`.

## Pull requests

- Keep a PR to one concern, and say which crate it touches.
- Describe what you checked (tests run, app launched, screenshots for UI changes).
- Contributions are accepted under the project licence, `MIT OR Apache-2.0`
  (see `LICENSE-MIT` and `LICENSE-APACHE`).
