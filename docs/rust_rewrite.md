# Rust rewrite

The design for rewriting Business Game in Rust with wgpu, and the order to do it
in. Status: **phases 0 to 3 and 5 are done**. Phase 4 waits for Iulia's opinion of
the look, and phase 6 for the merge. `cpp/` is deleted: the last C++ commit is
`5d89201`. What came of it is in [Results](#results).

Items marked *(proposed)* were choices made while writing this. All of them were
built as proposed. The open questions are at the end.

## Goals

- One codebase that runs natively and in the browser.
- Terrain that looks natural, with no visible block grid.
- Lighting, water, clouds and wind that look good together.
- A simulation that can be run from the command line, quickly and in bulk.
- Multiplayer can be added later without redesigning the simulation, the UI or
  the save format.

This is a rewrite, not a port. The C++ game is a reference for ideas and for the
parts that already work well. Terrain does not have to match it, and old saves
and `.bgvox` files will not load.

## Decisions already made

| Topic | Decision |
|---|---|
| Engine | Plain wgpu, no Bevy |
| UI | egui |
| Terrain | A height and a surface material per column, no caves or overhangs |
| Building | Roads and buildings snap to an invisible grid |
| Scale | A voxel is one unit, but a model can have its own voxel size |
| Web | WebGPU only, no WebGL2 fallback |
| Placing islands | The ocean cell grid stays |
| Compatibility | Clean break from C++ saves and model files |

## Code layout

A Cargo workspace. Dependencies only point downwards in this list, so the
simulation cannot reach graphics code.

| Crate | Holds | May depend on |
|---|---|---|
| `app` | Window, input, egui, camera, native and web entry points | everything but `cli` |
| `cli` | The `bg` command line tool | everything but `app`; `render` only for screenshots |
| `render` | wgpu passes and shaders | `voxel`, `sim` (read only) |
| `voxel` | Voxel models, meshing, picking. No GPU | `sim` (read only) |
| `session` | Who submits commands and when ticks run; later, networking | `sim` |
| `content` | Loads and checks the data files | `sim` |
| `sim` | The game itself | no graphics, no I/O, no clock |

Starting versions: egui 0.38 needs **wgpu 30** and **winit 0.30**, although wgpu
31 is out. We follow egui's versions and upgrade all three together. egui-wgpu
turns on WebGL by default, so its default features have to be off.

## Simulation

### What carries over

These worked well in C++ and stay:

- 20 fixed ticks a second, with no knowledge of frames or the camera.
- 48.16 fixed point for everything fractional.
- Generational handles into pools that are walked in slot order.
- Every change is a command, checked and applied inside `step()`, and refused
  with a reason if it no longer makes sense.
- Events for discrete changes. Continuous state is read, not pushed.
- Saves that refuse to load, with a reason, when a version does not match.

### What changes

- **Commands are an enum**, not a class per action. It gives the same exhaustive
  handling with less code.
- **Commands, saves and network messages share one encoding** *(proposed:
  `serde` with `postcard`)*. Enum variants are only ever appended, as their
  order is the format.
- **Random numbers have a stream per system.** With one shared generator, a new
  random draw in one system changes every other system.
- **Checksums are per section** (terrain, vehicles, economy and so on) and
  combined into one. Each terrain cell caches its hash until it is written to,
  so a tick no longer rehashes every island. A debug check recomputes the
  cached hashes from scratch.

### Determinism rules

The same seed and commands have to give the same state natively and in the
browser. C++ enforced part of this with a keyword check. In Rust:

- No `f32` or `f64` in `sim`, enforced by a lint and a CI check.
- No `HashMap` or `HashSet` in `sim`, as their order is random per run.
- No `usize` in state, commands or hashes: it is 32 bits on the web.
- Integer overflow behaves the same in every build: overflow checks on in every
  profile, and explicit wrapping or saturating maths where it is intended.
- No clock, threads or operating system randomness in `sim`.
- Decimal numbers in data files are parsed straight to fixed point, never
  through a float.

## Terrain

### Storage

The world is still a grid of cells, each 256 x 256 voxels. An ocean cell stores
nothing. A land cell stores, per column:

- a height, `u16`
- a surface material, `u8`

That is 192 KiB a cell, against 16 MiB for a full 256-voxel-tall voxel grid. The
layers under the surface, seen on cliffs, are worked out from the biome and
depth. Arches, overhanging rocks and similar are objects placed on the terrain.

### Islands

`IslandSpec` (shape, turn, elevation, biome, seed) stays, and `PlaceIsland`
still sends only the spec. Generation now works per voxel column:

1. The footprint, and each column's distance from its edge.
2. A coastline from that distance, bent by noise at several scales.
3. Relief from the elevation type, faded in from the beach.
4. Light erosion, so valleys and ridges look worn rather than noisy.
5. Material from height, slope, moisture and biome.
6. Plants and rocks, scattered by the same inputs.

The footprint's edge stays pinned to the sea floor, so any island can go in any
free cell.

A large island takes much longer to grow than one picture may take. So it appears
a fixed time after it is placed (1, 3 or 6 seconds, by size), on the same tick on
every machine, and its cells are taken until then. Each machine does the work in
small slices in the time it has to spare, and `Simulation::step` does whatever is
left on that tick. How far the work has come is not part of the world, its
checksum or a save.

### Plants

Trees and shrubs are simulation objects, as they will block building and could
be harvested. The simulation stores a species, position and variant. The voxel
model and its swaying are presentation only.

From 520 voxels away a plant is a billboard. When the game starts, every plant is
painted once from 48 sides, most of them steep as the game is seen from above, and
the picture painted from nearest to the camera's side is shown. The pictures hold
colours and which way each surface faces, so the light on them still changes with
the time of day. There are no coarser voxel models in between: those lost a
cactus altogether and turned snowy pines green. Their shadows still use them.

### Cities

`PlaceCity` sends a tile and a `CitySpec` (size, seed), and every machine lays out
the same city. For now that is a grid: roads two tiles wide round blocks of three by
three lots, and a lot is two by two tiles. A building is one lot, two in a row, two
by two, or three round a corner, and is turned so that its front is at a road. A
lot in the middle that nothing took stays green. Shops are in the middle, then flats, then
houses. What would be in water, on a steep slope or on another city is left out,
along with whatever that cuts off. If less than a quarter is left, it is refused.

- **A flat island is flat to the simulation.** Each cell knows the elevation its island
  was made with. On a flat one nothing is checked for slope or levelled, and the
  bumps are only for show: the renderer puts each building on the ground it finds.
  On other islands lots are levelled, and tiles that are too steep are left out.
- **Roads are a ground material**, so they need no meshes, and follow the ground.
- **Buildings are stored by kind, shape and turn** and drawn with a model from
  `content/models` for each kind and shape, such as `commercial.corner`. Unturned,
  a model's front is towards -y, and a corner's other front towards -x. They are
  plain boxes until there are real models.

### Build grid

Roads and buildings snap to tiles *(proposed: 8 voxels, so a cell is 32 x 32
tiles)*. A car is about 8 voxels long, so a two-lane road is two tiles wide.
Placing something levels the ground under it within a limit, except on flat islands,
which count as level. The grid only shows while building.

The tile size must be settled before any building or pathfinding is written.
Milestone 1 includes a car and a house as props to judge it by.

## Rendering

### Frame

1. Shadows
2. Opaque: terrain, buildings, vehicles, plants
3. Sky
4. Water, reading the opaque colour and depth
5. Clouds and fog
6. Bloom and tone mapping
7. egui

Everything up to step 6 is in HDR. The C++ shaders work directly in display
colours, which is a large part of why the lighting looks flat.

### Terrain meshes

Terrain is meshed straight from the heights rather than through a voxel map.
Natural slopes merge into fewer large faces than flat blocks do, so:

- Distant terrain uses coarser versions of the heights.
- Small colour variation is computed in the shader from the voxel's position, as
  putting it in the mesh would stop faces merging.
- Meshing runs within a time budget each frame, nearest first, as it does now.

### Materials

Each voxel material has a colour, colour variation, roughness, reflectance,
metalness and glow. They live in a data file, and a voxel stores only its
material number.

### Light and shadow

- **Sun and sky:** one sky model gives the sun colour, ambient light, fog and
  reflections, so they always agree.
- **Terrain shadows** *(proposed)*: rays marched through a height texture, with a
  reduced version for skipping empty space. A 10 x 10 cell world takes about
  17 MB, where the current 3D shadow texture can reach 256 MB and still covers
  only part of the world.
- **Object shadows** *(proposed)*: shadow maps near the camera for buildings,
  vehicles and trees. The current approach allows eight casters per draw, which
  a forest would exceed at once.
- **Ambient occlusion** stays baked into meshes.
- **Bounced light** is left out for now. It can be added later as a quality
  setting.

### Water, clouds and wind

- **Water:** waves driven by the wind, depth-based colour, foam at the shore, and
  reflections of the sky and sun. Wave shape is visual only. The wind sets how
  high the waves are and never which way they run: it turns all the time, and a
  pattern turning with it sweeps past at hundreds of voxels a second far from the
  corner of the world. Near land, waves follow the distance to the nearest shore,
  which the shader looks up in the levels of the height texture.
- **Clouds:** a full-screen pass at reduced resolution. They drift with the wind,
  and their shadows are sampled in the lighting pass.
- **Wind:** `wind_at(seed, tick, position)` in the simulation returns a
  fixed-point direction and strength. It is a pure function, so it needs no
  saving or syncing. Sail boats and visuals read the same value; small gusts on
  trees and grass are added by the renderer.

## Multiplayer

Networking is **not** part of this rewrite. The seams it needs are, because they
are expensive to add later.

### The model

Lockstep through a server. Clients send commands, the server decides which tick
each runs on and sends everyone the same list, and every machine runs the same
simulation. Traffic depends on what players do, not on how big the world is.

```
client --command--> server --tick 1042: [commands]--> every client
```

- Browsers cannot accept connections, so the server is a native program:
  eventually `bg serve`, running the simulation without graphics.
- Browsers also cannot use plain UDP or TCP. WebSockets work everywhere and
  lockstep tolerates their latency, so they are the starting point.
- The server does not wait for slow players. They catch up or are dropped.

### What we build now

| Requirement | Why |
|---|---|
| **All play goes through `Session`**, including single player. It takes commands and hands back ticks to run. | Networking becomes another kind of session, and the rest of the game does not change |
| **The UI never assumes a command worked.** It shows "pending" and reacts to the event or refusal. | Online, the answer comes several ticks later |
| **A debug setting delays commands by N ticks** | UI that depends on instant answers shows up in single player |
| **Every command has a player, and players belong to a company** | Ownership is hard to add afterwards. Single player is player 0 |
| **Commands check permission** | One player must not sell another's boats |
| **World settings such as water level, and speed and pause, need host rights** | They affect everyone. Speed and pause belong to the session, not the simulation |
| **Commands are untrusted input.** Sizes and ranges are checked, and bad bytes can never panic. | They will come from strangers |
| **A state snapshot can be made and loaded at any tick** | Joining late is a snapshot plus the commands since. Saves use the same path. An island nobody has edited can be sent as its spec |
| **Per-section checksums, and a tool that compares two states** | "Desync at tick 9120 in vehicles" can be fixed; "desync" cannot |
| **A hash of the simulation's code version and data files** | Players with different vehicle prices would desync. Mismatches are refused on joining |
| **Selection, camera and open panels stay out of the simulation** | They differ per player |

### Proving it without a network

A test session runs several simulations in one process and passes commands
between them as bytes, delayed and out of order. Their checksums must agree on
every tick. It also has a client join halfway from a snapshot. CI runs the same
scenario natively and as WebAssembly, and compares the results.

### Limits to know about

- **Every machine simulates everything**, so the slowest player's machine sets
  the limit. The simulation has to stay cheap enough for one browser thread:
  the target is 10 ms a tick on average out of the 50 ms available.
- **Every machine knows everything.** A modified client could reveal hidden
  information. That is fine for a tycoon game among friends.
- **There is a delay on every action**, typically 100 to 200 ms. Placement
  previews hide most of it.

## Command line

One tool, `bg`, using the same simulation, content and session code as the game.

| Command | Does |
|---|---|
| `bg run` | Runs a scenario for a number of ticks, as fast as possible |
| `bg sweep` | Runs many seeds or settings in parallel, one simulation per core |
| `bg replay` | Replays a command log and checks its checksums |
| `bg diff` | Compares two saves or states, section by section |
| `bg bench` | Reports ticks a second and time per system |
| `bg screenshot` | Renders a view to an image without a window |
| `bg serve` | Later: hosts a multiplayer game |

```bash
bg sweep scenarios/first_island.ron --seeds 1..500 --seconds 600 --out results.csv
```

- **Scenarios** are data files: world settings, starting commands, scripted
  players and an end condition.
- **Metrics** are named values that systems report, sampled at an interval and
  written as CSV or JSON.
- **Scripted players** read the simulation and submit commands, exactly as a
  person does. They sit outside `sim`, so they also exercise the multiplayer
  path and could later become AI opponents.
- Any run can save its command log, so an odd result from a sweep can be opened
  in the game and watched.

## Content files

Materials, biomes, plants, vehicles and, later, goods and prices are RON files.
They are checked when loaded, with errors that name the file and field. Natively
they reload while the game runs, in single player only, as they are part of the
multiplayer hash. The web build embeds them.

## Structures

A model can hold **structure blocks**, each with a name such as `house_roof`. A model
that says it goes in place of `house_roof` is a **module**. When a structure is placed,
each block is replaced by one of the modules with its name, so three walls and three
roofs give nine houses. The idea is from Minecraft.

- A module says which of its voxels, the joint, lands on the block. The block can turn
  the module by quarters.
- Modules have weights, and a block can also have a chance of being left empty.
- Modules can hold blocks themselves: in the example the roof hangs on the walls, so
  walls of another height carry it along. Depth and number of pieces are limited, so
  that modules that hold each other come to an end.
- `Library::assemble` takes a seed and uses whole numbers only. The same seed gives the
  same structure on every machine, so the simulation only has to keep a name and a seed.
- Modules take the voxel size of the model they are put in.

Nothing places structures in the world yet. Growing them with the islands is next.

## User interface

egui replaces all of `src/ui`. The islands menu, game settings, graphics settings
and vehicle panel are rebuilt. The model builder is a view of its own, which
opens without making a world, and shows the model in a small world beside it. All colours, spacing
and fonts live in one theme module, so styling later is one place to change.

## Web

- Development and release builds use `trunk` *(proposed)*.
- Saves go through a small storage interface: files natively, IndexedDB in the
  browser, plus download and upload.
- Everything runs on one thread at first. Browser threads need special server
  headers, so nothing may depend on them.
- Browsers without WebGPU get a clear message rather than a blank page.

## Tests

There are 226 C++ tests. This was decided from the test names and gets a second
look as each area is written.

| C++ file | Tests | Plan |
|---|---|---|
| `test_sim_core` | 14 | **Keep.** Pinned `Rng` values must match C++. Byte-level tests shrink, as postcard does that work |
| `test_sim_simulation` | 19 | **Keep.** Command order, refusals and events are the multiplayer contract |
| `test_sim_determinism` | 6 | **Keep and extend** with the several-machines test |
| `test_sim_save` | 12 | **Keep.** Add loading a snapshot in the middle of a game |
| `test_sim_routes` | 6 | **Keep for now.** Routes stay as placeholders until roads exist |
| `test_sim_terrain` | 13 | **Rewrite.** Block tests go; damaged data, checksum and ocean cell tests stay |
| `test_sim_island` | 8 | **Rewrite** as rules checked over many seeds |
| `test_voxel_mesh` | 10 | **Keep** |
| `test_voxel_ray` | 15 | **Rewrite** for heights. Keep the fast walk agreeing with the simple one |
| `test_attachment` | 20 | **Keep most**, on handles |
| `test_voxel_file` | 23 | **Rewrite, about half.** New format; keep damaged file and whole-tree tests |
| `test_entity_manager` | 14 | **Keep most.** Drop scaling vehicles to a block |
| `test_sim_convert` | 6 | **Keep** |
| `test_transform` | 14 | **Drop most.** glam covers it; keep moving between parents |
| `test_frustum` | 7 | **Rewrite**, fewer |
| `test_terrain_voxels` | 17 | **Drop most.** Block edges, trims and the noise comparison go |
| `test_water` | 22 | **Drop most.** The water is new; keep culling and coverage where they apply |

New kinds of test:

- **Random input** for commands, saves and models: damaged bytes never panic.
- **Native against WebAssembly** checksums.
- **Shader against Rust**: the terrain shadow march runs on the GPU and is
  compared with its Rust twin, which C++ could not do.
- **Screenshots** of a few fixed scenes. They are for people to look at, not an
  automatic pass or fail, as GPUs differ slightly.

## Phases

Each phase ends with something to run and a point to stop and change direction.

**0. Setup.** Work happens on a `rust` branch. The C++ moves to `cpp/` for
reference, and the Rust workspace goes at the root. CI, lints and a rewritten
`CLAUDE.md`, including permission to build and run the Rust version.
*Done when:* an empty window opens natively and in a browser.

**1. One island.** Heights, a first island generator, terrain meshes, the sun,
terrain shadows and a camera. A car, a house and trees as props.
*Done when:* it runs in both places, we have measured frame time and memory in
the browser, and tile and cell size are settled. **This is the main go or no-go
point.**

**2. Simulation core.** Ticks, commands, players, saves, checksums, placeholder
routes and vehicles, `Session`, and the several-machines test.
*Done when:* simulated machines agree on every tick, natively and in WebAssembly.

**3. Command line.** `run`, `sweep`, `replay`, `diff`, `bench` and `screenshot`.
*Done when:* a 500-seed sweep produces a useful CSV.

**4. The look.** HDR, sky, materials, object shadows, better islands and plants,
distant terrain, then wind, water and clouds.
*Done when:* Iulia likes it. Expect the most back and forth here.

**5. The interface.** egui menus, island placement, saves on both platforms, and
the model tools.
*Done when:* everything the C++ game could do that we want to keep works.

**6. Finish.** Go through the remaining tests, update the docs, tag the last C++
version, delete `cpp/` and merge to `main`.

Gameplay starts after this: economy, roads, goods and sail boats.

## Risks

| Risk | What we do about it |
|---|---|
| Browser performance is not good enough | Measured in phase 1, before most of the work |
| Terrain shadows from heights look wrong or cost too much | Fall back to shadow maps for everything |
| Natural terrain makes too many triangles | Coarser distant terrain; measured in phase 1 |
| A desync that is hard to find | Per-section checksums and `bg diff`, from phase 2 |
| egui, wgpu and winit versions drift apart | Upgrade them together, only between phases |
| The look takes longer than planned | Phases 2 and 3 do not depend on it |

## Results

Measured on 2026-12-25 on an M4 Max.

| What | Result |
|---|---|
| A frame, native | 4.3 ms at 2422 x 1816 |
| A frame, browser | 1.7 ms of processor time. The GPU was done 14 ms after being asked, at 2048 x 1536 |
| Browser memory | 28 MB of WebAssembly memory with one island, 40 MB with eleven small ones, 88 MB after growing a x3. GPU memory is not measured |
| The web program | 5 MB |
| Growing an island | x1 takes about 75 ms of work natively, x3 about 0.8 s, and 2.1 s in the browser, spread over many frames. The slowest browser frame while a x3 grows and appears is 40 ms, where all frames took 33 ms in that pane, and the game itself never worked longer than 10 ms in one |
| Far plants | One quad each. 829 snowy trees were 31,000 quads as coarse models and would be 581,000 as whole ones |
| A tick with 10,000 vehicles | 0.013 ms |
| 500 seeds, a minute of game each | 3.2 s |

The browser's GPU time was taken in a pane that was mostly throttled, where a GPU
slows its clock, so it is an upper guess. It needs measuring again on an ordinary
laptop, which will be a good deal slower than this machine.

**Settled:** build tiles stay at 8 voxels and cells at 256.

**World size:** 32 x 32 cells, the most there can be, as a WebGPU texture is only
sure to go up to 8192 across. Empty sea costs no time, and memory only on the GPU:
by calculation about 250 MB for the height and material textures. Going past
this, or using less, means textures that only cover the land.

**Island sizes:** x1, x2 and x3 multiply each side, so an island covers 4, 16 or 36
cells. Twice the cells exactly cannot keep the shape on a grid.

**Left out from C++:** attaching one model to another by a pair of connector
voxels. Structure blocks and modules do this instead, and within a model a part hangs
on another part.

**Changed from the plan:** the sea is worked out per pixel in the same pass as the
sky and fog, instead of being a mesh. Shadow rays start a little above the
ground, as otherwise every step of a slope shades the next.

## Open questions

1. **Changing terrain.** Should players be able to raise and lower land freely,
   or only level it by building? Free editing is possible but makes joining a
   game slower, as edited cells have to be sent whole.
2. **Multiplayer style.** Separate competing companies, one shared company, or
   both? The design allows both, but it affects the first gameplay systems.
