# Business Game (Work in Progress)

A tycoon game in a voxel world, inspired by [OpenTTD](https://www.openttd.org/)
and similar games where you manage a business. It runs as a native program and
in the browser.

It is being rewritten from C++ to Rust, with [wgpu](https://wgpu.rs) and
[egui](https://www.egui.rs). The engine, the simulation, the interface and the
model builder work. The business part comes next. The old game is in
the git history, up to commit `5d89201`.

![A forest by the sea](./readme_res/forest.jpg)
![A desert island](./readme_res/desert.jpg)
![Snowy mountains](./readme_res/mountains.jpg)

## Playing it

**[Play it in the browser](https://andreighita2002.github.io/business_game/)**, if
yours has WebGPU: a recent Chrome, Edge or Safari should do. It is always the newest
version on `main`.

To run it yourself you need [Rust](https://rustup.rs).

```bash
cargo run --release
```

In the browser it needs [trunk](https://trunkrs.dev) and a browser with WebGPU:

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk
cd crates/app && trunk serve --release
```

| | |
|---|---|
| Move | WASD or the arrows, Shift to go faster, or drag with the middle button |
| Look | Drag with the right button, or Q, E, F and C |
| Zoom | Wheel or pinch |
| Pause | Space |
| Turn an island being placed | R |
| Save and load | F5 and F9 |

## Building models

```bash
cargo run --release -- --builder
```

This opens the model builder without a world. In the browser, add `#builder` to the
address, and in the game it is in the menu.

A model with a **structure block** gets a random module in its place when it is put in the
world. Name the block `house_roof`, for example, and it becomes one of the models that are
marked as a module for `house_roof`. The panel on the right shows the result in a small
world, with the size of the voxels, how likely each module is, and how many combinations
there are.

| | |
|---|---|
| Tools | 1 to 6: add, remove, paint, pick, structure block, joint |
| Shapes | V, B and N: a voxel, a box, a face |
| Remove or pick with any tool | Hold Shift or Alt |
| Look around, slide | Drag with the right button, or the middle one |
| Look at all of it | F |
| Turn or remove the chosen structure block | R, Delete |
| Undo, redo, save | Ctrl or Cmd with Z, Shift+Z, S |

Models are saved with your saves. When the game runs from its source, the More menu can
also save one in `content/models`, which makes it part of the game.

## Working on it

- [docs/rust_rewrite.md](docs/rust_rewrite.md): the design, and why it is so
- [CLAUDE.md](CLAUDE.md): commands, crates and rules
- `cargo run --release -p cli -- --help`: simulations and pictures from the
  command line
