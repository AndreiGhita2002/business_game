//! The game as the window sees it: a session being played, and everything that
//! shows it.

use content::Materials;
use glam::{Vec2, Vec3};
use render::{
    Camera, Frame, Gpu, Highlight, ModelId, Placed, Renderer, Standing, buildings, number, vehicle_at, vehicles,
};
use session::{Script, Session, Settler, Traffic};
use sim::{
    Building, CELL_SIZE, CellPos, CitySpec, Event, Fixed, IslandSpec, Simulation, TILE_SIZE, TilePos, WorldSettings,
    city_corner, island_footprint,
};
use web_time::Instant;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

use crate::editor::{self, Editor};
use crate::panels::{Panels, Wish};
use crate::prefs::{self, Prefs};
use crate::rig::Rig;
use crate::storage::{Reply, Storage, clean};
use crate::theme;

/// How much of a picture's time may go to growing islands, in seconds
const SPARE_TIME: f32 = 0.007;
/// How many cells of new land are taken in between two pictures
const CELLS_A_FRAME: usize = 2;
const SAVE_ENDING: &str = ".bgsave";
const MODEL_ENDING: &str = ".ron";
/// A frame that took longer than this counts as this long, so that nothing
/// leaps after the window was away
const LONGEST_FRAME: f32 = 0.25;

pub struct Game {
    session: Session,
    scripts: Vec<Box<dyn Script>>,
    materials: Materials,
    renderer: Renderer,
    rig: Rig,
    panels: Panels,
    editor: Option<Editor>,
    storage: Storage,
    prefs: Prefs,
    saved_prefs: Prefs,
    prefs_changed: Option<Instant>,
    /// The player's own models have been asked for
    models_read: bool,

    mouse: Vec2,
    clicked: bool,
    shift: bool,
    command: bool,
    last: Instant,
    /// Seconds that the picture has been moving
    time: f32,
    drift: Vec2,
    wind: Vec2,
    camera: Camera,
    models: Vec<(ModelId, Placed)>,
    /// Every building there is
    buildings: Vec<Standing>,
    highlight: Option<Highlight>,
    /// Cells of new land that are not drawn yet, the first to be last
    fresh: Vec<CellPos>,
    #[cfg(not(target_arch = "wasm32"))]
    watched: Watched,
}

/// The island a command asks for, if that is what it does.
fn placing(command: &sim::Command) -> Option<(CellPos, IslandSpec)> {
    match command {
        sim::Command::PlaceIsland { cell, spec } => Some((*cell, *spec)),
        _ => None,
    }
}

fn standing(sim: &Simulation, all: &[Building]) -> Vec<Standing> {
    all.iter().map(|b| Standing::new(sim.terrain(), b)).collect()
}

fn middle_of_land(sim: &Simulation) -> Vec2 {
    let cells: Vec<CellPos> = sim.terrain().land().map(|(c, _)| c).collect();
    let (w, h) = sim.terrain().size();
    if cells.is_empty() {
        return Vec2::new(w as f32, h as f32) / 2.0;
    }
    let sum: Vec2 = cells.iter().map(|c| Vec2::new(c.x as f32 + 0.5, c.y as f32 + 0.5)).sum();
    sum / cells.len() as f32 * CELL_SIZE as f32
}

/// How high it is somewhere, the sea included.
fn ground(sim: &Simulation, p: Vec2) -> f32 {
    sim.terrain().height(p.x.floor() as i32, p.y.floor() as i32).max(sim.water_level()) as f32
}

impl Game {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, context: &egui::Context) -> Game {
        theme::apply(context);
        let session = Session::single_player(Simulation::new(&WorldSettings::new(8)));
        let materials = Materials::built_in();
        let renderer = Renderer::new(gpu, format, &materials, session.sim().terrain());
        let storage = Storage::default();
        storage.load(prefs::FILE);
        storage.list();
        let rig = Rig::over(middle_of_land(session.sim()));
        let camera = rig.camera(|_| 0.0);
        let mut game = Game {
            session,
            scripts: vec![],
            materials,
            renderer,
            rig,
            panels: Panels { save_name: "My world".into(), ..Panels::default() },
            editor: None,
            storage,
            prefs: Prefs::default(),
            saved_prefs: Prefs::default(),
            prefs_changed: None,
            models_read: false,
            mouse: Vec2::ZERO,
            clicked: false,
            shift: false,
            command: false,
            last: Instant::now(),
            time: 0.0,
            drift: Vec2::ZERO,
            wind: Vec2::ZERO,
            camera,
            models: vec![],
            buildings: vec![],
            highlight: None,
            fresh: vec![],
            #[cfg(not(target_arch = "wasm32"))]
            watched: Watched::default(),
        };
        game.add_cars(12);
        game
    }

    fn add_cars(&mut self, cars: u32) {
        let f = self.rig.focus();
        self.scripts.push(Box::new(Traffic::new(cars, (f.x as i32, f.y as i32))));
    }

    fn play(&mut self, gpu: &Gpu, session: Session) {
        self.session = session;
        self.scripts.clear();
        self.fresh.clear();
        let sim = self.session.sim();
        self.buildings = sim.cities().iter().flat_map(|(_, c)| standing(sim, &c.buildings)).collect();
        self.panels.vehicle = None;
        self.editor = None;
        self.renderer.set_terrain(gpu, self.session.sim().terrain());
        self.rig = Rig::over(middle_of_land(self.session.sim()));
    }

    pub fn window_event(&mut self, event: &WindowEvent, consumed: bool) {
        match event {
            WindowEvent::CursorMoved { position, .. } => self.mouse = Vec2::new(position.x as f32, position.y as f32),
            WindowEvent::MouseInput { state, button, .. } => {
                // Letting go always counts, wherever the mouse is by then
                let down = *state == ElementState::Pressed;
                match button {
                    MouseButton::Left if down && !consumed => self.clicked = true,
                    MouseButton::Right => {
                        self.rig.turning = down && !consumed;
                        if down && !consumed && self.placing() {
                            self.stop_placing();
                        }
                    }
                    MouseButton::Middle => self.rig.sliding = down && !consumed,
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !consumed => self.rig.zoom(match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.0,
            }),
            WindowEvent::PinchGesture { delta, .. } => self.rig.zoom(*delta as f32 * 8.0),
            WindowEvent::ModifiersChanged(m) => {
                self.shift = m.state().shift_key();
                self.command = m.state().super_key() || m.state().control_key();
            }
            WindowEvent::Focused(false) => self.rig.let_go(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    let down = event.state == ElementState::Pressed;
                    // A shortcut's letter is not a step to the side
                    self.rig.key(key, down && !consumed && !self.command);
                    if down && !consumed && !event.repeat {
                        self.pressed(key);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn mouse_motion(&mut self, x: f32, y: f32) {
        self.rig.mouse(x, y);
    }

    /// Whether the next click puts something down.
    fn placing(&self) -> bool {
        self.panels.island.is_some() || self.panels.city.is_some()
    }

    fn stop_placing(&mut self) {
        (self.panels.island, self.panels.city) = (None, None);
        self.panels.open = None;
    }

    fn pressed(&mut self, key: KeyCode) {
        match key {
            KeyCode::Space => {
                let paused = self.session.speed() == 0.0;
                self.session.set_speed(if paused { 1.0 } else { 0.0 });
            }
            KeyCode::KeyR => {
                if let Some(spec) = &mut self.panels.island {
                    spec.rotation = (spec.rotation + 1) % 4;
                }
            }
            KeyCode::KeyZ if self.command => {
                if let Some(e) = &mut self.editor {
                    if self.shift { e.redo() } else { e.undo() }
                }
            }
            KeyCode::Escape if self.placing() => self.stop_placing(),
            KeyCode::Escape => (self.panels.vehicle, self.panels.open) = (None, None),
            KeyCode::F5 => self.save(),
            KeyCode::F9 => self.storage.load(&format!("saves/{}{SAVE_ENDING}", clean(&self.panels.save_name))),
            _ => {}
        }
    }

    fn save(&mut self) {
        let name = clean(&self.panels.save_name);
        if name.is_empty() {
            self.panels.tell("Give it a name first.", theme::BAD);
            return;
        }
        self.storage.save(&format!("saves/{name}{SAVE_ENDING}"), self.session.save());
    }

    /// Everything between two pictures, and the interface over them.
    pub fn ui(&mut self, gpu: &Gpu, ui: &mut egui::Ui, size: [u32; 2]) {
        let whole = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        self.panels.frame_ms += (whole * 1000.0 - self.panels.frame_ms) * 0.05;
        let seconds = whole.min(LONGEST_FRAME);
        self.time += seconds;

        for reply in self.storage.replies() {
            self.hear(gpu, reply);
        }
        self.keep_prefs();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(read) = self.watched.materials() {
            match read {
                Ok(m) if !m.follows(&self.materials) => {
                    let why = "materials were removed or moved about: start the game again to see that";
                    self.panels.tell(why, theme::BAD);
                }
                Ok(m) => {
                    self.renderer.set_materials(gpu, &m);
                    self.materials = m;
                }
                Err(e) => self.panels.tell(e, theme::BAD),
            }
        }
        self.advance(gpu, seconds);

        let sim = self.session.sim();
        let (w, h) = sim.terrain().size();
        self.rig.update(seconds, Vec2::new(w as f32, h as f32), |p| ground(sim, p));
        self.camera = self.rig.camera(|p| ground(sim, p));
        let f = self.rig.focus();
        let wind = sim.wind(Fixed::int(f.x as i64), Fixed::int(f.y as i64));
        let blown = Vec2::new(number(wind.x), number(wind.y));
        // Asked every tick and shown every frame, and jumping when the camera does
        self.wind = self.wind.lerp(blown, 1.0 - (-seconds * 2.0).exp());
        self.drift += self.wind * seconds;
        if self.prefs.day_minutes > 0.0 {
            self.prefs.hour = (self.prefs.hour + seconds * 24.0 / (self.prefs.day_minutes * 60.0)) % 24.0;
        }
        self.prefs.look.set_hour(self.prefs.hour);

        self.models = vehicles(sim, &self.renderer.models, self.session.fraction());
        self.models.extend(buildings(&self.buildings, &self.renderer.models));
        self.point(size);
        self.show_editor(gpu, ui);
        self.panels.stats = self.renderer.stats;
        self.panels.passes = self.renderer.pass_times();
        for wish in self.panels.show(ui, &self.session, &mut self.prefs, self.wind) {
            self.grant(gpu, wish);
        }
        if ui.ctx().zoom_factor() != self.prefs.scale && !ui.ctx().egui_is_using_pointer() {
            ui.ctx().set_zoom_factor(self.prefs.scale);
        }
        self.clicked = false;
    }

    fn advance(&mut self, gpu: &Gpu, seconds: f32) {
        self.session.set_delay(self.panels.delay);
        if self.session.speed() > 0.0 {
            let me = self.session.player();
            let wanted: Vec<_> = self.scripts.iter_mut().flat_map(|s| s.act(self.session.sim(), me)).collect();
            wanted.into_iter().for_each(|c| {
                self.session.send(c);
            });
        }
        let start = Instant::now();
        self.session.tend(|| start.elapsed().as_secs_f32() < SPARE_TIME);
        let mut events = Vec::new();
        self.session.advance(seconds as f64, |sim| events.extend(sim.events().to_vec()));
        for event in events {
            if let Event::CityPlaced { city, .. } = &event
                && let Some(city) = self.session.sim().cities().get(*city)
            {
                self.buildings.extend(standing(self.session.sim(), &city.buildings));
            }
            match event {
                Event::IslandPlaced { cells } | Event::CityPlaced { cells, .. } => {
                    // From the middle of the picture outwards
                    let focus = self.rig.focus() / CELL_SIZE as f32 - 0.5;
                    self.fresh.extend(cells);
                    self.fresh.sort_by_key(|c| {
                        std::cmp::Reverse(c.x.abs_diff(focus.x as i32) + c.y.abs_diff(focus.y as i32))
                    });
                }
                Event::Rejected { player, reason, .. } if player == self.session.player() => {
                    self.panels.tell(reason.message(), theme::BAD);
                }
                _ => {}
            }
        }
        // A few at a time, as there is a lot to copy
        let some = self.fresh.split_off(self.fresh.len().saturating_sub(CELLS_A_FRAME));
        if !some.is_empty() {
            self.renderer.update_cells(gpu, self.session.sim().terrain(), &some);
        }
    }

    /// What is under the mouse, and what a click there does.
    fn point(&mut self, size: [u32; 2]) {
        let size = Vec2::new(size[0] as f32, size[1] as f32).max(Vec2::ONE);
        let (origin, way) = (self.camera.position, self.camera.ray(self.mouse / size, size.x / size.y));
        let sim = self.session.sim();
        self.highlight = None;

        if let Some(spec) = self.panels.island {
            let level = sim.water_level() as f32;
            // On the sea, or past where the sea can be seen, nowhere
            if way.z < 0.0 {
                let p = origin + way * ((level - origin.z) / way.z);
                let f = island_footprint(&spec);
                let corner = |v: f32, cells: i32| (v / CELL_SIZE as f32 - (cells - 1) as f32 / 2.0).floor() as i32;
                let cell = CellPos { x: corner(p.x, f.width), y: corner(p.y, f.height) };
                let fits = sim.room_for(cell, &spec).is_some();
                // Right after a click the mouse is over what is on its way,
                // which should not look like a refusal
                let same = |(at, s): (CellPos, IslandSpec)| at == cell && IslandSpec { seed: s.seed, ..spec } == s;
                let coming = sim.growing().iter().any(|g| same((g.cell, g.spec)))
                    || self.session.pending().filter_map(placing).any(same);
                let colour = match fits {
                    _ if coming => theme::ACCENT,
                    true => theme::GOOD,
                    false => theme::BAD,
                };
                let cells = f.cells.iter().map(|c| CellPos { x: cell.x + c.x, y: cell.y + c.y });
                self.highlight = Some(Highlight::cells(cells, theme::light(colour)));
                if self.clicked && fits {
                    self.session.send(sim::Command::PlaceIsland { cell, spec });
                    // The next one is another, but of the same kind
                    let seed = IslandSpec::random(spec.seed as u64).seed;
                    self.panels.island = Some(IslandSpec { seed, ..spec });
                }
            }
            return;
        }
        if let Some(spec) = self.panels.city {
            if let Some(hit) = self.renderer.heights().cast(origin, way, f32::INFINITY) {
                let p = origin + way * hit.t;
                self.point_city(TilePos::of(p.x.floor() as i32, p.y.floor() as i32), spec);
            }
            return;
        }
        // Islands on their way, from the click until they are there
        let waiting = self.session.pending().find_map(placing);
        if let Some((cell, spec)) = waiting {
            let f = island_footprint(&spec);
            let cells = f.cells.iter().map(|c| CellPos { x: cell.x + c.x, y: cell.y + c.y });
            self.highlight = Some(Highlight::cells(cells, theme::light(theme::ACCENT)));
        } else if !sim.growing().is_empty() {
            let cells = sim.growing().iter().flat_map(|g| g.cells());
            self.highlight = Some(Highlight::cells(cells, theme::light(theme::ACCENT)));
        }
        if !self.clicked {
            return;
        }
        if let Some(e) = &mut self.editor {
            e.click(origin, way, self.shift);
            return;
        }
        let hit = vehicle_at(sim, &self.renderer.models, self.session.fraction(), origin, way);
        // Not one that is behind a hill
        let hill = self.renderer.heights().cast(origin, way, f32::INFINITY).map_or(f32::INFINITY, |h| h.t);
        self.panels.vehicle = hit.filter(|h| h.1 < hill + 1.0).map(|h| h.0);
    }

    /// Shows the city that would go there, its buildings and all, and places it
    /// on a click.
    fn point_city(&mut self, at: TilePos, spec: CitySpec) {
        let sim = self.session.sim();
        let plan = sim.plan_city(at, &spec);
        // Right after a click the mouse is still over what was just placed,
        // which should not look like a refusal
        let coming = |c: &sim::Command| matches!(c, sim::Command::PlaceCity { at: a, .. } if *a == at);
        let waiting = self.session.pending().any(coming);
        if !waiting && sim.cities().iter().any(|(_, c)| c.at == at) {
            return;
        }
        let colour = match &plan {
            _ if waiting => theme::ACCENT,
            Some(_) => theme::GOOD,
            None => theme::BAD,
        };
        let voxels = |x: i32, y: i32| Vec2::new(x as f32, y as f32) * TILE_SIZE as f32;
        let (corner, size) = (city_corner(at, spec.size), spec.size.tiles());
        self.highlight = Some(Highlight {
            areas: vec![(voxels(corner.x, corner.y), voxels(size.0, size.1))],
            colour: theme::light(colour),
        });
        let Some(plan) = plan else { return };
        self.models.extend(buildings(&standing(sim, &plan.buildings), &self.renderer.models));
        if self.clicked && !waiting {
            self.session.send(sim::Command::PlaceCity { at, spec });
            // The next one is another
            let seed = sim::Rng::new(spec.seed as u64, 0).next_u32();
            self.panels.city = Some(CitySpec { seed, ..spec });
        }
    }

    fn show_editor(&mut self, gpu: &Gpu, ui: &mut egui::Ui) {
        let Some(e) = &mut self.editor else { return };
        let names: Vec<String> =
            self.renderer.models.names().filter(|n| *n != editor::SHOWN_AS).map(String::from).collect();
        let mut wish = None;
        let tall = ui.ctx().content_rect().height() - 110.0;
        egui::Window::new("Model")
            .title_bar(false)
            .anchor(egui::Align2::RIGHT_TOP, [-12.0, 52.0])
            .resizable(false)
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical().max_height(tall).min_scrolled_height(tall).show(ui, |ui| {
                    ui.set_width(310.0);
                    wish = e.panel(ui, &self.materials, &names);
                });
            });
        if std::mem::take(&mut e.changed) {
            // Its variants would be shown under their own names, over the real ones
            let mut shown = e.figure.clone();
            shown.variants.clear();
            self.renderer.set_figure(gpu, editor::SHOWN_AS, shown, &self.materials);
        }
        self.models.extend(self.renderer.models.place_figure(editor::SHOWN_AS, e.at, glam::Quat::IDENTITY, 0.0));
        let at = e.at;
        match wish {
            Some(editor::Wish::Close) => self.editor = None,
            Some(editor::Wish::Open(name)) => {
                let figure = self.renderer.models.figure(&name).clone();
                self.editor = Some(Editor::open(&name, figure, at));
            }
            Some(editor::Wish::Save { name, text }) => {
                let name = clean(&name);
                if name.is_empty() {
                    self.panels.tell("Give it a name first.", theme::BAD);
                    return;
                }
                e.name = name.clone();
                self.renderer.set_figure(gpu, &name, e.figure.clone(), &self.materials);
                self.storage.save(&format!("models/{name}{MODEL_ENDING}"), text.clone().into_bytes());
                #[cfg(target_arch = "wasm32")]
                self.storage.download(&format!("{name}{MODEL_ENDING}"), text.as_bytes());
            }
            None => {}
        }
    }

    fn grant(&mut self, gpu: &Gpu, wish: Wish) {
        match wish {
            Wish::Send(c) => {
                self.session.send(c);
            }
            Wish::Speed(s) => self.session.set_speed(s),
            Wish::NewGame { seed } => {
                self.play(gpu, Session::single_player(Simulation::new(&WorldSettings::new(seed))));
            }
            Wish::Save(name) => {
                self.panels.save_name = name;
                self.save();
            }
            Wish::Load(name) => self.storage.load(&format!("saves/{name}{SAVE_ENDING}")),
            Wish::Delete(name) => self.storage.remove(&format!("saves/{name}{SAVE_ENDING}")),
            Wish::Download => {
                #[cfg(target_arch = "wasm32")]
                {
                    let name = clean(&self.panels.save_name);
                    self.storage.download(&format!("{name}{SAVE_ENDING}"), &self.session.save());
                }
            }
            Wish::Upload => {
                #[cfg(target_arch = "wasm32")]
                self.storage.pick();
            }
            Wish::OpenEditor => {
                let f = self.rig.focus();
                let at = Vec3::new(f.x.round(), f.y.round(), ground(self.session.sim(), f.truncate()) + 2.0);
                self.editor = Some(Editor::new(at));
                self.panels.open = None;
                self.rig.look_at(at, 45.0);
            }
            Wish::AddCars(n) => self.add_cars(n),
            Wish::Settle(n) => {
                let seed = self.session.sim().tick() ^ self.session.sim().seed();
                self.scripts.push(Box::new(Settler::new(seed, 10, n)));
            }
        }
    }

    fn hear(&mut self, gpu: &Gpu, reply: Reply) {
        match reply {
            Reply::Listed(names) => {
                let of = |kind: &str, ending: &str| -> Vec<String> {
                    let inside = names.iter().filter_map(|n| n.strip_prefix(kind)?.strip_suffix(ending));
                    inside.map(String::from).collect()
                };
                self.panels.saves = of("saves/", SAVE_ENDING);
                // Every model, the first time round
                if !std::mem::replace(&mut self.models_read, true) {
                    for name in of("models/", MODEL_ENDING) {
                        self.storage.load(&format!("models/{name}{MODEL_ENDING}"));
                    }
                }
            }
            Reply::Saved { name } if name == prefs::FILE => {}
            Reply::Saved { name } => {
                if name.starts_with("models/")
                    && let Some(e) = &mut self.editor
                {
                    e.saved();
                }
                self.panels.tell("Saved.", theme::GOOD);
                self.storage.list();
            }
            Reply::Loaded { name, bytes } if name == prefs::FILE => {
                if let Ok(p) = ron::from_str::<Prefs>(&String::from_utf8_lossy(&bytes)) {
                    (self.prefs, self.saved_prefs) = (p.clone(), p);
                }
            }
            Reply::Loaded { name, bytes } | Reply::Picked { name, bytes } => {
                if name.ends_with(MODEL_ENDING) {
                    self.read_model(gpu, &name, &bytes);
                } else {
                    match Session::load(&bytes) {
                        Ok(session) => {
                            self.play(gpu, session);
                            self.panels.tell("Loaded.", theme::GOOD);
                        }
                        Err(e) => self.panels.tell(e.to_string(), theme::BAD),
                    }
                }
            }
            Reply::Failed(why) => self.panels.tell(why, theme::BAD),
        }
    }

    fn read_model(&mut self, gpu: &Gpu, file: &str, bytes: &[u8]) {
        let name = file.rsplit('/').next().unwrap_or(file).trim_end_matches(MODEL_ENDING);
        match voxel::Figure::read(&String::from_utf8_lossy(bytes), &self.materials) {
            Ok(figure) => self.renderer.set_figure(gpu, name, figure, &self.materials),
            Err(e) => self.panels.tell(format!("{name}: {e}"), theme::BAD),
        }
    }

    /// Writes the settings a moment after they were last touched.
    fn keep_prefs(&mut self) {
        // The hour changes by itself, which is nothing to write a file for
        let comparable = |p: &Prefs| {
            let mut p = p.clone();
            if p.day_minutes > 0.0 {
                p.hour = 0.0;
            }
            p.look.set_hour(0.0);
            p
        };
        if comparable(&self.prefs) == comparable(&self.saved_prefs) {
            self.prefs_changed = None;
        } else if self.prefs_changed.get_or_insert_with(Instant::now).elapsed().as_secs() >= 1 {
            self.saved_prefs = self.prefs.clone();
            if let Ok(text) = ron::ser::to_string_pretty(&self.prefs, Default::default()) {
                self.storage.save(prefs::FILE, text.into_bytes());
            }
        }
    }

    pub fn draw(&mut self, gpu: &Gpu, view: &wgpu::TextureView, size: [u32; 2]) {
        let sim = self.session.sim();
        let frame = Frame {
            camera: self.camera,
            look: self.prefs.look,
            time: self.time,
            wind: self.wind,
            drift: self.drift,
            water_level: sim.water_level(),
            models: &self.models,
            highlight: self.highlight.as_ref(),
            grid: self.panels.grid,
            mesh_budget: 0.004,
        };
        self.renderer.draw(gpu, sim.terrain(), view, size, &frame);
    }
}

/// The materials file, looked at again whenever it is written, when the game
/// was started from its source.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Watched {
    seen: Option<std::time::SystemTime>,
    looked: Option<Instant>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Watched {
    fn materials(&mut self) -> Option<Result<Materials, String>> {
        if self.looked.is_some_and(|l| l.elapsed().as_secs_f32() < 0.5) {
            return None;
        }
        self.looked = Some(Instant::now());
        let written = std::fs::metadata(content::MATERIALS_FILE).and_then(|m| m.modified()).ok()?;
        let new = self.seen.is_some_and(|s| s != written);
        self.seen = Some(written);
        let text = new.then(|| std::fs::read_to_string(content::MATERIALS_FILE).ok()).flatten()?;
        Some(Materials::read(&text).map_err(|e| e.to_string()))
    }
}
