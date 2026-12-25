# CLAUDE.md

Guidance for Claude Code when working in this repository.

Business Game is a work-in-progress tycoon game in a voxel world, inspired by
OpenTTD. It is written in Rust with plain wgpu and egui, and runs natively and in
the browser (WebGPU only). [docs/rust_rewrite.md](docs/rust_rewrite.md) holds the
design and the reasons for it. The old C++ game is in the git history: its last commit
is `5d89201`.

## Commands

Building, running and testing are all allowed without asking.

```bash
cargo run                     # the game; add --release for real frame times
cargo run -- --builder        # only the model builder, without a world; #builder in the browser
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt
sh scripts/check_web_sim.sh   # the same game natively and as WebAssembly

cd crates/app && CARGO_TARGET_DIR=../../target/web trunk serve --release   # the browser version
```

`CARGO_TARGET_DIR` only keeps the web build from undoing the native one.

Every push to `main` that passes CI is published at
https://andreighita2002.github.io/business_game/ (the `publish` job in `ci.yml`).

`bg` is the command line tool (`cargo run --release -p cli -- <command>`):

| Command | Does |
|---|---|
| `run SCENARIO` | Plays a scenario; `--out` a .csv or .json, `--log` for `replay`, `--save` for the game |
| `sweep SCENARIO --seeds 1..500` | The same with many seeds at once |
| `replay LOG` | Plays a log again and checks its checksums |
| `diff A B` | Which parts of two saves differ |
| `bench` | How long things take |
| `map`, `screenshot` | Pictures. **Look at a screenshot after changing anything visible** |

Scenarios are in `scenarios/`, metrics in `crates/cli/src/scenario.rs`.

## Crates

Each may only use those below it. `sim` must never reach graphics.

| Crate | Holds |
|---|---|
| `app` | Window, input, camera, interface, storage |
| `cli` | `bg` |
| `render` | wgpu passes and shaders |
| `voxel` | Models, figures, meshing, rays. No GPU |
| `session` | Who sends commands and when ticks run; scripted players |
| `content` | Reads and checks `content/` |
| `sim` | The game itself |

## Rules for `sim`

It has to give the same result on every machine, or multiplayer breaks.

- No floats, hash maps, clocks, threads or outside randomness. `Fixed` for
  fractions. No `usize` in state, commands or hashes.
- Only a `Command` inside `Simulation::step` changes the world. Commands come
  from strangers: check every number, and never panic.
- Commands, events and saved types are written with postcard, so **the order of
  variants and fields is the format**. Add variants at the end, and raise
  `SAVE_VERSION` when anything saved changes.
- `tests/determinism.rs` pins a checksum. If it changes, either the rules of the
  game changed on purpose, and the pin is updated, or something is wrong.

## Rules for the rest

- All play goes through `Session`, single player included. The interface may not
  assume that a command worked: it waits for the event. Test with the
  Developer window's delay.
- Selection, camera and open windows are not part of the simulation.
- One voxel is one unit everywhere, except in a model with another `voxel_size`. A cell is 256 x 256, a build tile 8 x 8, and
  the world 32 x 32 cells, the most a WebGPU texture allows for.
- Colours, spacing and fonts of the interface live in `crates/app/src/theme.rs`.
- wgpu, winit and egui are upgraded together: egui decides the versions.
- Every file in `content/models` is part of the game, with no list to add it to. A
  model with a structure block is put together by `Library::assemble` in
  `voxel/src/library.rs`. The same seed has to give the same structure everywhere, so a
  test pins it. The builder is in `crates/app/src/builder`.
- Iulia makes the models. Only make placeholders, unless she asks for a finished one,
  and let no code or test depend on a particular one.

## Shaders

They are in `crates/render/src/shaders`, joined together in `pipelines.rs`.
Chrome's compiler is stricter than the native one: `*` mixed with `^`, or `>>`
with `&`, needs brackets. **Native passing does not mean the browser passes**, so
open the web version after changing a shader. The ray march in `heights.wgsl` has
a twin in `voxel/src/heights.rs`, and a test compares the two.

## Files the game writes

Saves, settings and models go to the system's data folder, or to
`BUSINESS_GAME_DATA` if that is set, and to IndexedDB in the browser.
`content/materials.ron` is read again while the native game runs, as long as
materials are only changed or added at the end.
