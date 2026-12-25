//! The model builder: a view of its own, with no game behind it. A model is
//! built in an empty studio, and stands in a small world beside it the way it
//! would in the game, put together with whatever goes in its structure blocks.

mod orbit;
mod panels;
mod small_world;
mod work;

use std::collections::{BTreeMap, BTreeSet};

use content::{MaterialId, Materials};
use glam::{Quat, Vec2, Vec3};
use render::{Camera, Frame, Gpu, Look, ModelId, Placed, Renderer, Studio};
use sim::Biome;
use voxel::{Figure, FigurePart, Library, Piece, Pins, VoxelModel};
use web_time::Instant;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

use crate::prefs::{self, Prefs};
use crate::storage::{MODEL_ENDING, Reply, Storage, clean, model_file, model_name};
use crate::theme;
use crate::toasts::Toasts;
#[cfg(not(target_arch = "wasm32"))]
use crate::watched::Watched;

use orbit::Orbit;
use small_world::SmallWorld;
use work::{Mode, Shape, Tools, Work};

/// A cube that stands for a structure block. No model can have this name, as
/// [`clean`] leaves no brackets.
const MARKER: &str = "(structure block)";
/// What the marker is made of
const MARKER_MATERIAL: &str = "structure block";
/// The model to begin with
const FIRST: &str = "house";
/// Pixels between two looks at where a drag went, so that a fast one leaves no
/// gaps
const DRAG_STEP: f32 = 5.0;
/// Between two structures side by side
const APART: f32 = 8.0;

/// What a panel wants done once it is drawn.
enum Wish {
    Open(String),
    /// For a structure block of this name, or to stand by itself
    New(Option<String>),
    Duplicate,
    Rename(String),
    Revert,
    Delete,
    Save,
    SaveAll,
    /// With the models that come with the game
    SaveInSource,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Download,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Upload,
    Leave,
}

/// What the left button did, kept until the panels are laid out: only then is
/// it known whether it was over one.
enum Hand {
    Down(Vec2, Mode),
    Moved(Vec2, Vec2),
    Up,
}

/// The small world and what is in it.
struct Preview {
    world: SmallWorld,
    orbit: Orbit,
    seed: u64,
    /// Nine side by side rather than one
    several: bool,
    /// The structure that a module was last shown in
    root: String,
    pins: Pins,
    models: Vec<(ModelId, Placed)>,
    picture: Option<Picture>,
    /// How big the panel has room for, in pixels
    wanted: [u32; 2],
    /// Look at all of it again
    reframe: bool,
}

/// What the small world is drawn to, and what egui calls it.
struct Picture {
    view: wgpu::TextureView,
    id: egui::TextureId,
    size: [u32; 2],
}

pub struct Builder {
    renderer: Renderer,
    materials: Materials,
    format: wgpu::TextureFormat,
    storage: Storage,
    toasts: Toasts,
    listed: bool,

    /// As the models are in their files. The renderer has them as they are here.
    saved: Library,
    /// The names that have a file of the player's
    own: BTreeSet<String>,
    /// Sent off to be saved, and not there yet
    saving: BTreeMap<String, Figure>,
    /// New names, and the files that go once those are saved
    renamed: BTreeMap<String, String>,
    /// Every model that was opened, with what can be undone in it
    works: BTreeMap<String, Work>,
    current: String,
    /// The name as it is being typed
    name: String,

    tools: Tools,
    orbit: Orbit,
    /// Show what the model would be put together with
    around: bool,
    /// Another climate for the small world was picked
    new_climate: Option<Biome>,
    shown: Vec<(ModelId, Placed)>,
    preview: Preview,

    mouse: Vec2,
    hand: Vec<Hand>,
    size: Vec2,
    /// What the panels leave free, in egui's points
    studio: egui::Rect,
    /// Pixels in a point
    dots: f32,
    turning: bool,
    sliding: bool,
    shift: bool,
    alt: bool,
    command: bool,
    leaving: bool,
    last: Instant,
    time: f32,
    #[cfg(not(target_arch = "wasm32"))]
    watched: Watched,
}

fn marker(materials: &Materials) -> Figure {
    let mut cube = VoxelModel::new(1, 1, 1);
    cube.set([0; 3], materials.need(MARKER_MATERIAL));
    let mut figure = Figure::default();
    figure.add(FigurePart::new("block", cube, Vec3::splat(0.5)), None).expect("room for one part");
    figure
}

impl Builder {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Builder {
        let materials = Materials::built_in();
        let world = SmallWorld::new(Biome::Grassland);
        let mut renderer = Renderer::new(gpu, format, &materials, &world.terrain);
        let saved = Library::built_in(&materials);
        renderer.set_figure(gpu, MARKER, marker(&materials), &materials);
        let storage = Storage::default();
        storage.load(prefs::FILE);
        storage.list();
        let mut builder = Builder {
            tools: Tools {
                mode: Mode::Add,
                shape: Shape::Voxel,
                material: materials.need("stone blocks"),
                depth: 1,
                mirror: [false; 2],
                block: "house_roof".into(),
            },
            renderer,
            materials,
            format,
            storage,
            toasts: Toasts::default(),
            listed: false,
            saved,
            own: BTreeSet::new(),
            saving: BTreeMap::new(),
            renamed: BTreeMap::new(),
            works: BTreeMap::new(),
            current: String::new(),
            name: String::new(),
            orbit: Orbit::all_round(),
            around: false,
            new_climate: None,
            shown: vec![],
            preview: Preview {
                world,
                orbit: Orbit::over_ground(),
                seed: 1,
                several: false,
                root: FIRST.into(),
                pins: Pins::new(),
                models: vec![],
                picture: None,
                wanted: [0; 2],
                reframe: true,
            },
            mouse: Vec2::ZERO,
            hand: vec![],
            size: Vec2::ONE,
            studio: egui::Rect::NOTHING,
            dots: 1.0,
            turning: false,
            sliding: false,
            shift: false,
            alt: false,
            command: false,
            leaving: false,
            last: Instant::now(),
            time: 0.0,
            #[cfg(not(target_arch = "wasm32"))]
            watched: Watched::default(),
        };
        match builder.library().get(FIRST) {
            Some(_) => builder.open(FIRST),
            None => builder.start(gpu, None),
        }
        builder
    }

    /// Every model as it is in its file, for the game to go on with.
    pub fn saved(&self) -> &Library {
        &self.saved
    }

    /// Whether the user wants to go to the world.
    pub fn is_leaving(&mut self) -> bool {
        std::mem::take(&mut self.leaving)
    }

    /// Every model as it is here, changes that are not saved included.
    fn library(&self) -> &Library {
        self.renderer.models.library()
    }

    fn work(&self) -> &Work {
        &self.works[&self.current]
    }

    fn work_mut(&mut self) -> &mut Work {
        self.works.get_mut(&self.current).expect("the current model is open")
    }

    fn open(&mut self, name: &str) {
        if !self.works.contains_key(name) {
            let Some(figure) = self.library().get(name) else { return };
            let work = Work::new(figure.clone());
            self.works.insert(name.into(), work);
        }
        self.current = name.into();
        self.name = name.into();
        // A module is seen in place at once, whatever would have been picked
        match self.work().figure.module.as_ref().map(|m| m.block.clone()) {
            Some(block) => {
                self.preview.pins.insert(block, name.into());
            }
            None => self.preview.pins.clear(),
        }
        self.preview.reframe = true;
        self.look_at_all();
    }

    fn look_at_all(&mut self) {
        let one = [Piece { model: self.current.clone(), block: None, at: Vec3::ZERO, turn: Quat::IDENTITY }];
        // The library may not have it yet
        let mut library = Library::default();
        library.insert(&self.current, self.work().figure.clone());
        let (low, high) = library.bounds(&one);
        self.orbit.frame(low, high);
    }

    fn free_name(&self, wanted: &str) -> String {
        let taken = |n: &str| self.library().get(n).is_some() || self.works.contains_key(n);
        let numbered = (2..).map(|i| format!("{wanted} {i}"));
        std::iter::once(wanted.to_string()).chain(numbered).find(|n| !taken(n)).expect("numbers do not end")
    }

    fn start(&mut self, gpu: &Gpu, block: Option<&str>) {
        let name = self.free_name(&clean(block.unwrap_or("new model")));
        self.works.insert(name.clone(), Work::fresh(block));
        self.send(gpu);
        self.open(&name);
    }

    /// Gives the renderer what has changed.
    fn send(&mut self, gpu: &Gpu) {
        for (name, work) in self.works.iter_mut().filter(|(_, w)| w.changed) {
            work.changed = false;
            self.renderer.set_figure(gpu, name, work.figure.clone(), &self.materials);
        }
    }

    /// The structure to show: the model itself, or one that has a place for it.
    fn find_root(&self) -> String {
        let library = self.library();
        let Some(module) = &self.work().figure.module else { return self.current.clone() };
        let fits = |name: &str| library.blocks_in(name).contains(module.block.as_str());
        if library.get(&self.preview.root).is_some_and(|f| f.module.is_none()) && fits(&self.preview.root) {
            return self.preview.root.clone();
        }
        let whole = library.iter().find(|(n, f)| f.module.is_none() && fits(n));
        whole.map_or(self.current.as_str(), |(n, _)| n).to_string()
    }

    fn ray(&self, at: Vec2) -> (Vec3, Vec3) {
        let camera = self.orbit.camera();
        (camera.position, camera.ray(at / self.size, self.size.x / self.size.y))
    }

    /// What a click does now, with the keys that are held.
    fn mode(&self) -> Mode {
        match self.tools.mode {
            _ if self.alt => Mode::Pick,
            _ if self.shift => Mode::Remove,
            mode => mode,
        }
    }

    pub fn window_event(&mut self, event: &WindowEvent, consumed: bool) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let to = Vec2::new(position.x as f32, position.y as f32);
                self.moved(to);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                // Letting go always counts, wherever the mouse is by then
                let pressed = *state == ElementState::Pressed;
                // What egui says of a press goes by where the mouse was a frame ago
                let down = pressed && self.is_over_studio(self.mouse);
                match button {
                    MouseButton::Left if pressed => self.hand.push(Hand::Down(self.mouse, self.mode())),
                    MouseButton::Left => self.hand.push(Hand::Up),
                    MouseButton::Right => self.turning = down,
                    MouseButton::Middle => self.sliding = down,
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !consumed => self.orbit.zoom(match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
            }),
            WindowEvent::PinchGesture { delta, .. } if !consumed => self.orbit.zoom(*delta as f32 * 8.0),
            WindowEvent::ModifiersChanged(m) => {
                self.shift = m.state().shift_key();
                self.alt = m.state().alt_key();
                self.command = m.state().super_key() || m.state().control_key();
            }
            WindowEvent::Focused(false) => {
                (self.turning, self.sliding) = (false, false);
                self.hand.push(Hand::Up);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key
                    && event.state == ElementState::Pressed
                    && !consumed
                {
                    self.pressed(key, event.repeat);
                }
            }
            _ => {}
        }
    }

    fn is_over_studio(&self, at: Vec2) -> bool {
        self.studio.contains(egui::pos2(at.x, at.y) / self.dots)
    }

    fn moved(&mut self, to: Vec2) {
        let by = to - self.mouse;
        if self.turning && !self.shift {
            self.orbit.turn(by.x, by.y);
        } else if self.turning || self.sliding {
            self.orbit.slide(by.x, by.y);
        } else {
            self.hand.push(Hand::Moved(self.mouse, to));
        }
        self.mouse = to;
    }

    /// Draws with what the left button did since the last frame.
    fn use_hand(&mut self, context: &egui::Context) {
        for did in std::mem::take(&mut self.hand) {
            match did {
                Hand::Down(at, mode) => {
                    let point = egui::pos2(at.x, at.y) / self.dots;
                    // Windows and menus lie in layers over the studio's
                    let covered = context.layer_id_at(point).is_some_and(|l| l.order != egui::Order::Background);
                    if covered || !self.is_over_studio(at) {
                        continue;
                    }
                    let (origin, way) = self.ray(at);
                    let work = self.works.get_mut(&self.current).expect("the current model is open");
                    work.press(&mut self.tools, mode, origin, way);
                }
                Hand::Moved(from, to) if self.work().is_drawing() => {
                    let by = to - from;
                    let steps = (by.length() / DRAG_STEP).ceil().clamp(1.0, 100.0);
                    for i in 1..=steps as i32 {
                        let (origin, way) = self.ray(from + by * (i as f32 / steps));
                        let work = self.works.get_mut(&self.current).expect("the current model is open");
                        work.drag(&self.tools, origin, way);
                    }
                }
                Hand::Moved(..) => {}
                Hand::Up => self.work_mut().release(),
            }
        }
    }

    fn pressed(&mut self, key: KeyCode, again: bool) {
        match key {
            KeyCode::KeyZ if self.command && self.shift => self.work_mut().redo(),
            KeyCode::KeyZ if self.command => self.work_mut().undo(),
            _ if again => {}
            KeyCode::KeyS if self.command => self.save(&self.current.clone()),
            _ if self.command => {}
            KeyCode::Digit1 => self.tools.mode = Mode::Add,
            KeyCode::Digit2 => self.tools.mode = Mode::Remove,
            KeyCode::Digit3 => self.tools.mode = Mode::Paint,
            KeyCode::Digit4 => self.tools.mode = Mode::Pick,
            KeyCode::Digit5 => self.tools.mode = Mode::Block,
            KeyCode::Digit6 => self.tools.mode = Mode::Joint,
            KeyCode::KeyV => self.tools.shape = Shape::Voxel,
            KeyCode::KeyB => self.tools.shape = Shape::Box,
            KeyCode::KeyN => self.tools.shape = Shape::Face,
            KeyCode::KeyF => self.look_at_all(),
            KeyCode::KeyR => {
                if let Some(b) = self.work().block {
                    let work = self.work_mut();
                    let part = work.part;
                    work.change("block turn", |f| {
                        let block = f.part_mut(part).and_then(|p| p.blocks.get_mut(b));
                        block.into_iter().for_each(|b| b.turn = (b.turn + 1) % 4);
                    });
                    work.settle();
                }
            }
            KeyCode::Delete | KeyCode::Backspace => self.work_mut().remove_block(),
            KeyCode::Escape => self.work_mut().block = None,
            _ => {}
        }
    }

    pub fn ui(&mut self, gpu: &Gpu, painter: &mut egui_wgpu::Renderer, ui: &mut egui::Ui, size: [u32; 2]) {
        self.time += self.last.elapsed().as_secs_f32().min(0.25);
        self.last = Instant::now();
        self.size = Vec2::new(size[0] as f32, size[1] as f32).max(Vec2::ONE);
        for reply in self.storage.replies() {
            self.hear(gpu, ui.ctx(), reply);
        }
        #[cfg(not(target_arch = "wasm32"))]
        match self.watched.materials(&self.materials) {
            Some(Ok(m)) => {
                self.renderer.set_materials(gpu, &m);
                self.materials = m;
            }
            Some(Err(e)) => self.toasts.tell(e, theme::BAD),
            None => {}
        }

        // Under the panels, which come after
        self.marks(ui);
        let mut wishes = Vec::new();
        self.panels(ui, &mut wishes);
        (self.studio, self.dots) = (ui.available_rect_before_wrap(), ui.ctx().pixels_per_point());
        self.use_hand(ui.ctx());
        for wish in wishes {
            self.grant(gpu, wish);
        }
        if !ui.ctx().input(|i| i.pointer.any_down()) && !ui.ctx().text_edit_focused() {
            self.works.values_mut().for_each(Work::settle);
        }
        if let Some(why) = self.work_mut().message.take() {
            self.toasts.tell(why, theme::BAD);
        }
        self.toasts.show(ui.ctx());

        if let Some(biome) = self.new_climate.take() {
            self.preview.world = SmallWorld::new(biome);
            self.renderer.set_terrain(gpu, &self.preview.world.terrain);
            self.preview.reframe = true;
        }
        self.send(gpu);
        self.put_together(gpu);
        self.make_picture(gpu, painter);
    }

    /// Works out what stands in the studio and in the small world.
    fn put_together(&mut self, gpu: &Gpu) {
        self.preview.root = self.find_root();
        let models = &self.renderer.models;
        let library = models.library();
        let root = &self.preview.root;
        let size = library.get(root).map_or(1.0, |f| f.voxel_size);
        let assemble = |i: u64| library.assemble(root, self.preview.seed.wrapping_add(i), &self.preview.pins);

        let mut shown: Vec<_> = models.place_as(&self.current, Vec3::ZERO, Quat::IDENTITY, 0.0, 1.0).collect();
        let rest = if self.around { self.rest(&assemble(0)) } else { vec![] };
        if rest.is_empty() {
            for (_, _, at, turn) in self.work().figure.blocks() {
                shown.extend(models.place_as(MARKER, at, turn, 0.0, 1.0));
            }
        }
        shown.extend(models.place_pieces(&rest, Vec3::ZERO, Quat::IDENTITY, 1.0));

        let structures: Vec<Vec<Piece>> = (0..if self.preview.several { 9 } else { 1 }).map(assemble).collect();
        let bounds = structures.iter().map(|s| library.bounds(s));
        let (low, high) = bounds.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).expect("one at least");
        let (low, high) = (low * size, high * size);
        let step = high - low + APART;
        let across = if self.preview.several { 3 } else { 1 };
        let reach = (step * across as f32 / 2.0).truncate().length();
        let moved = self.preview.world.make_room(reach);

        let middle = self.preview.world.middle();
        let centre = ((low + high) / 2.0).truncate().extend(0.0);
        // Whole voxels of the ground, as in the game
        let corner = |i: usize| {
            let (x, y) = ((i % across) as f32, (i / across) as f32);
            let half = (across - 1) as f32 / 2.0;
            (middle - centre + Vec3::new((x - half) * step.x, (y - half) * step.y, 0.0)).round()
        };
        let mut placed = Vec::new();
        for (i, pieces) in structures.iter().enumerate() {
            placed.extend(models.place_pieces(pieces, corner(i), Quat::IDENTITY, size));
        }
        // Something to go by for how big it is
        let beside = middle + Vec3::new(0.0, -step.y * across as f32 / 2.0 - 4.0, 0.0);
        placed.extend(models.place_figure("car.blue", beside.round(), Quat::IDENTITY, 0.0));
        (self.shown, self.preview.models) = (shown, placed);

        if std::mem::take(&mut self.preview.reframe) {
            let half = Vec3::new(step.x, step.y, 0.0) * across as f32 / 2.0;
            let high = Vec3::Z * high.z.max(4.0);
            self.preview.orbit.frame(middle - half, middle + half + high);
        }
        if moved {
            self.renderer.set_terrain(gpu, &self.preview.world.terrain);
        }
    }

    /// Everything of a structure but the model being built, from where that is.
    fn rest(&self, pieces: &[Piece]) -> Vec<Piece> {
        let Some(own) = pieces.iter().position(|p| p.model == self.current) else { return vec![] };
        let (at, back) = (pieces[own].at, pieces[own].turn.inverse());
        let others = pieces.iter().enumerate().filter(|(i, _)| *i != own);
        others.map(|(_, p)| Piece { at: back * (p.at - at), turn: back * p.turn, ..p.clone() }).collect()
    }

    /// The texture for the small world, as big as there is room for.
    fn make_picture(&mut self, gpu: &Gpu, painter: &mut egui_wgpu::Renderer) {
        let limit = gpu.device.limits().max_texture_dimension_2d;
        let size = self.preview.wanted.map(|v| v.clamp(16, limit));
        if self.preview.picture.as_ref().is_some_and(|p| p.size == size) {
            return;
        }
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("small world"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let filter = wgpu::FilterMode::Linear;
        let id = match &self.preview.picture {
            Some(old) => {
                painter.update_egui_texture_from_wgpu_texture(&gpu.device, &view, filter, old.id);
                old.id
            }
            None => painter.register_native_texture(&gpu.device, &view, filter),
        };
        self.preview.picture = Some(Picture { view, id, size });
    }

    pub fn draw(&mut self, gpu: &Gpu, view: &wgpu::TextureView, size: [u32; 2]) {
        let wind = Vec2::new(5.0, 2.0);
        let world = |camera: Camera| Frame {
            camera,
            look: Look { clouds: false, sun_elevation: 42.0, sun_azimuth: 245.0, ..Look::default() },
            time: self.time,
            wind,
            drift: wind * self.time,
            water_level: sim::DEFAULT_WATER_LEVEL,
            models: &self.preview.models,
            highlight: None,
            grid: false,
            mesh_budget: 0.004,
            studio: None,
        };
        let terrain = &self.preview.world.terrain;
        if let Some(p) = &self.preview.picture {
            self.renderer.draw(gpu, terrain, &p.view, p.size, &world(self.preview.orbit.camera()));
        }
        let studio = Some(Studio { backdrop: theme::light(theme::STUDIO) });
        let frame = Frame { models: &self.shown, studio, ..world(self.orbit.camera()) };
        self.renderer.draw(gpu, terrain, view, size, &frame);
    }

    fn save(&mut self, name: &str) {
        let Some(work) = self.works.get(name) else { return };
        let text = work.figure.write(&self.materials);
        self.saving.insert(name.into(), work.figure.clone());
        self.storage.save(&model_file(name), text.into_bytes());
    }

    fn grant(&mut self, gpu: &Gpu, wish: Wish) {
        let current = self.current.clone();
        match wish {
            Wish::Open(name) => self.open(&name),
            Wish::New(block) => self.start(gpu, block.as_deref()),
            Wish::Duplicate => {
                let name = self.free_name(&current);
                let work = Work::unsaved(self.work().figure.clone());
                self.works.insert(name.clone(), work);
                self.send(gpu);
                self.open(&name);
            }
            Wish::Rename(name) => self.rename(gpu, &clean(&name)),
            Wish::Revert => {
                if let Some(figure) = self.saved.get(&current).cloned() {
                    let work = self.work_mut();
                    work.release();
                    work.note();
                    work.figure = figure;
                    (work.unsaved, work.part, work.block) = (false, 0, None);
                }
            }
            Wish::Delete => self.delete(gpu),
            Wish::Save => self.save(&current),
            Wish::SaveAll => {
                let all: Vec<String> = self.works.iter().filter(|(_, w)| w.unsaved).map(|(n, _)| n.clone()).collect();
                all.iter().for_each(|n| self.save(n));
            }
            Wish::SaveInSource => {
                let work = &self.works[&current];
                self.saving.insert(current.clone(), work.figure.clone());
                let text = work.figure.write(&self.materials);
                self.storage.save_in_source(&format!("{current}{MODEL_ENDING}"), text.as_bytes());
            }
            Wish::Download => {
                #[cfg(target_arch = "wasm32")]
                {
                    let text = self.work().figure.write(&self.materials);
                    self.storage.download(&format!("{current}{MODEL_ENDING}"), text.as_bytes());
                }
            }
            Wish::Upload => {
                #[cfg(target_arch = "wasm32")]
                self.storage.pick();
            }
            Wish::Leave => self.leaving = true,
        }
    }

    fn rename(&mut self, gpu: &Gpu, name: &str) {
        let old = self.current.clone();
        self.name = old.clone();
        if name.is_empty() || name == old {
            return;
        }
        if self.library().get(name).is_some() {
            self.toasts.tell(format!("There is a \"{name}\" already."), theme::BAD);
            return;
        }
        let mut work = self.works.remove(&old).expect("the current model is open");
        work.release();
        (work.changed, work.unsaved) = (true, true);
        self.works.insert(name.into(), work);
        // The file goes once there is one under the new name. A name that only
        // was one for a moment has none.
        let file = self.renamed.remove(&old).or_else(|| self.own.contains(&old).then(|| old.clone()));
        if let Some(file) = file.filter(|f| f != name) {
            self.renamed.insert(name.into(), file);
        }
        self.renderer.remove_figure(gpu, &old);
        // One that comes with the game stays, and this is a copy of it
        let built_in = Library::built_in(&self.materials);
        let left = if self.own.contains(&old) { built_in.get(&old) } else { self.saved.get(&old) };
        if let Some(figure) = left {
            self.renderer.set_figure(gpu, &old, figure.clone(), &self.materials);
        }
        self.preview.pins.retain(|_, m| *m != old);
        self.send(gpu);
        self.open(name);
    }

    /// Takes the player's own file away. What comes with the game is as it
    /// was then.
    fn delete(&mut self, gpu: &Gpu) {
        let name = std::mem::take(&mut self.current);
        self.works.remove(&name);
        self.renamed.remove(&name);
        self.saving.remove(&name);
        self.renderer.remove_figure(gpu, &name);
        self.saved.remove(&name);
        if self.own.remove(&name) {
            self.storage.remove(&model_file(&name));
        }
        if let Some(figure) = Library::built_in(&self.materials).get(&name) {
            self.saved.insert(&name, figure.clone());
            self.renderer.set_figure(gpu, &name, figure.clone(), &self.materials);
        }
        self.preview.pins.retain(|_, m| *m != name);
        let next =
            [name.as_str(), self.preview.root.as_str(), FIRST].into_iter().find(|n| self.library().get(n).is_some());
        let next = next.map(String::from);
        match next {
            Some(n) => self.open(&n),
            None => self.start(gpu, None),
        }
    }

    fn hear(&mut self, gpu: &Gpu, context: &egui::Context, reply: Reply) {
        match reply {
            Reply::Listed(names) => {
                let files = names.iter().filter(|n| n.starts_with("models/") && n.ends_with(MODEL_ENDING));
                self.own = files.map(|n| model_name(n).to_string()).collect();
                // Every model, the first time round
                if !std::mem::replace(&mut self.listed, true) {
                    self.own.iter().for_each(|n| self.storage.load(&model_file(n)));
                }
            }
            Reply::Loaded { name, bytes } if name == prefs::FILE => {
                if let Ok(p) = ron::from_str::<Prefs>(&String::from_utf8_lossy(&bytes)) {
                    context.set_zoom_factor(p.scale);
                }
            }
            Reply::Loaded { name, bytes } => {
                let name = model_name(&name).to_string();
                match Figure::read(&String::from_utf8_lossy(&bytes), &self.materials) {
                    Ok(figure) => {
                        self.saved.insert(&name, figure.clone());
                        match self.works.get_mut(&name) {
                            None => self.renderer.set_figure(gpu, &name, figure, &self.materials),
                            // Changed before its file was read, which a browser
                            // takes a moment for
                            Some(work) if work.unsaved => {}
                            Some(work) => {
                                *work = Work::new(figure);
                                if name == self.current {
                                    self.open(&name);
                                }
                            }
                        }
                    }
                    Err(e) => self.toasts.tell(format!("{name}: {e}"), theme::BAD),
                }
            }
            Reply::Picked { name, bytes } => match Figure::read(&String::from_utf8_lossy(&bytes), &self.materials) {
                Ok(figure) => {
                    let name = self.free_name(&clean(model_name(&name)));
                    self.works.insert(name.clone(), Work::unsaved(figure));
                    self.send(gpu);
                    self.open(&name);
                }
                Err(e) => self.toasts.tell(format!("{name}: {e}"), theme::BAD),
            },
            Reply::Saved { name } => {
                let in_source = name.starts_with("content/");
                let name = model_name(&name).to_string();
                let Some(figure) = self.saving.remove(&name) else { return };
                if let Some(work) = self.works.get_mut(&name) {
                    work.unsaved = work.figure != figure;
                }
                self.saved.insert(&name, figure);
                if in_source {
                    // It would hide the one that now comes with the game
                    if self.own.remove(&name) {
                        self.storage.remove(&model_file(&name));
                    }
                    let text =
                        format!("Saved in {}. It is part of the game from the next build.", content::MODELS_FOLDER);
                    self.toasts.tell(text, theme::GOOD);
                } else {
                    self.own.insert(name.clone());
                    self.toasts.tell(format!("Saved {name}."), theme::GOOD);
                }
                // Unless something else has the old name by now
                if let Some(old) = self.renamed.remove(&name).filter(|o| !self.works.contains_key(o)) {
                    self.own.remove(&old);
                    self.saved.remove(&old);
                    if let Some(figure) = Library::built_in(&self.materials).get(&old) {
                        self.saved.insert(&old, figure.clone());
                    }
                    self.storage.remove(&model_file(&old));
                }
            }
            Reply::Failed(why) => self.toasts.tell(why, theme::BAD),
        }
    }

    fn palette(&self) -> impl Iterator<Item = (MaterialId, &content::Material)> {
        self.materials.iter().filter(|(_, m)| m.name != MARKER_MATERIAL)
    }
}
