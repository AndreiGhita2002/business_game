# Business Game (Work in Progress)

A tycoon game in a voxel world, inspired by [OpenTTD](https://www.openttd.org/)
and similar games where you manage a business. It runs as a native program and
in the browser.

It is being rewritten from C++ to Rust, with [wgpu](https://wgpu.rs) and
[egui](https://www.egui.rs). The engine, the simulation, the interface and the
model tool work. The business part comes next. The old game is in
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

## Working on it

- [docs/rust_rewrite.md](docs/rust_rewrite.md): the design, and why it is so
- [CLAUDE.md](CLAUDE.md): commands, crates and rules
- `cargo run --release -p cli -- --help`: simulations and pictures from the
  command line
