//! Every window and bar but the model tool. They change nothing themselves:
//! they say what the player wants, and the game sees to it.

use egui::{Align2, RichText, Slider};
use render::Stats;
use session::Session;
use sim::{
    Biome, CitySize, CitySpec, Elevation, Fixed, IslandShape, IslandSize, IslandSpec, TICKS_PER_SECOND, VehicleId,
};

use crate::prefs::Prefs;
use crate::theme;

/// What a player can ask for with a button.
pub enum Wish {
    Send(sim::Command),
    Speed(f64),
    NewGame {
        seed: u64,
    },
    Save(String),
    Load(String),
    Delete(String),
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Download,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Upload,
    OpenEditor,
    AddCars(u32),
    Settle(u32),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Window {
    Islands,
    Cities,
    Games,
    World,
    Graphics,
    Developer,
}

const WINDOWS: [(Window, &str); 6] = [
    (Window::Islands, "Islands"),
    (Window::Cities, "Cities"),
    (Window::Games, "Games"),
    (Window::World, "World"),
    (Window::Graphics, "Graphics"),
    (Window::Developer, "Developer"),
];

#[derive(Default)]
pub struct Panels {
    pub open: Option<Window>,
    /// The island that will be placed with the next click
    pub island: Option<IslandSpec>,
    /// The same for a city
    pub city: Option<CitySpec>,
    pub vehicle: Option<VehicleId>,
    pub saves: Vec<String>,
    pub save_name: String,
    pub delete: Option<String>,
    pub seed: String,
    pub delay: u32,
    pub grid: bool,
    pub stats: Stats,
    pub passes: Vec<(&'static str, f32)>,
    /// Milliseconds between frames, smoothed
    pub frame_ms: f32,
    pub messages: Vec<(String, egui::Color32, web_time::Instant)>,
}

impl Panels {
    pub fn tell(&mut self, text: impl Into<String>, colour: egui::Color32) {
        self.messages.push((text.into(), colour, web_time::Instant::now()));
        if self.messages.len() > 5 {
            self.messages.remove(0);
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, session: &Session, prefs: &mut Prefs, wind: glam::Vec2) -> Vec<Wish> {
        let mut wishes = Vec::new();
        self.bar(ui, session, wind, &mut wishes);
        let context = ui.ctx().clone();
        let mut open = true;
        if let Some((window, title)) = WINDOWS.iter().find(|w| Some(w.0) == self.open) {
            egui::Window::new(*title)
                .open(&mut open)
                .anchor(Align2::LEFT_TOP, [12.0, 52.0])
                .resizable(false)
                .collapsible(false)
                .show(&context, |ui| match window {
                    Window::Islands => self.islands(ui, session),
                    Window::Cities => self.cities(ui, session),
                    Window::Games => self.games(ui, &mut wishes),
                    Window::World => self.world(ui, session, prefs, &mut wishes),
                    Window::Graphics => graphics(ui, prefs),
                    Window::Developer => self.developer(ui, session, &mut wishes),
                });
        }
        if !open {
            self.open = None;
        }
        if self.open != Some(Window::Islands) {
            self.island = None;
        }
        if self.open != Some(Window::Cities) {
            self.city = None;
        }
        self.vehicle(&context, session, &mut wishes);
        self.toasts(&context);
        wishes
    }

    fn bar(&mut self, ui: &mut egui::Ui, session: &Session, wind: glam::Vec2, wishes: &mut Vec<Wish>) {
        egui::Panel::top("bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                for (window, title) in WINDOWS {
                    if ui.selectable_label(self.open == Some(window), title).clicked() {
                        self.open = if self.open == Some(window) { None } else { Some(window) };
                    }
                }
                ui.separator();
                for (speed, name, tip) in [(0.0, "Pause", "Space"), (1.0, "1x", ""), (4.0, "4x", ""), (16.0, "16x", "")]
                {
                    let button = ui.selectable_label(session.speed() == speed, name);
                    let button = if tip.is_empty() { button } else { button.on_hover_text(tip) };
                    if button.clicked() {
                        wishes.push(Wish::Speed(speed));
                    }
                }
                ui.separator();
                let seconds = session.sim().tick() / TICKS_PER_SECOND as u64;
                ui.label(format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60));
                ui.separator();
                compass(ui, wind);
                ui.label(format!("Wind {:.0}", wind.length())).on_hover_text("voxels a second");
                let waiting = session.pending().count();
                if waiting > 0 {
                    ui.separator();
                    ui.label(RichText::new(format!("{waiting} waiting")).color(theme::ACCENT));
                }
            });
        });
    }

    fn islands(&mut self, ui: &mut egui::Ui, session: &Session) {
        let next = || IslandSpec::random(session.sim().tick() ^ session.sim().seed().rotate_left(20));
        let mut spec = *self.island.get_or_insert_with(next);
        egui::Grid::new("island").num_columns(2).show(ui, |ui| {
            choice(ui, "Shape", &IslandShape::ALL, &mut spec.shape, IslandShape::name);
            choice(ui, "Size", &IslandSize::ALL, &mut spec.size, IslandSize::name);
            choice(ui, "Height", &Elevation::ALL, &mut spec.elevation, Elevation::name);
            choice(ui, "Climate", &Biome::ALL, &mut spec.biome, Biome::name);
        });
        ui.horizontal(|ui| {
            if ui.button("Turn").on_hover_text("R").clicked() {
                spec.rotation = (spec.rotation + 1) % 4;
            }
            if ui.button("Surprise me").clicked() {
                let seed = web_time::UNIX_EPOCH.elapsed().map_or(1, |t| t.as_nanos() as u64);
                spec = IslandSpec { size: spec.size, ..IslandSpec::random(seed) };
            }
        });
        ui.label(RichText::new("Click on the sea to place it. Right click or Escape to stop.").color(theme::QUIET));
        self.island = Some(spec);
    }

    fn cities(&mut self, ui: &mut egui::Ui, session: &Session) {
        let next = || CitySpec { size: CitySize::Town, seed: session.sim().tick() as u32 };
        let mut spec = *self.city.get_or_insert_with(next);
        egui::Grid::new("city").num_columns(2).show(ui, |ui| {
            choice(ui, "Size", &CitySize::ALL, &mut spec.size, CitySize::name);
        });
        let help = "Click on land to place it. Right click or Escape to stop.";
        ui.label(RichText::new(help).color(theme::QUIET));
        self.city = Some(spec);
    }

    fn games(&mut self, ui: &mut egui::Ui, wishes: &mut Vec<Wish>) {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.save_name).hint_text("Name").desired_width(170.0));
            if ui.button("Save").on_hover_text("F5 saves under this name").clicked() {
                wishes.push(Wish::Save(self.save_name.clone()));
            }
        });
        #[cfg(target_arch = "wasm32")]
        ui.horizontal(|ui| {
            if ui.button("Download").clicked() {
                wishes.push(Wish::Download);
            }
            if ui.button("Open a file").clicked() {
                wishes.push(Wish::Upload);
            }
        });
        ui.separator();
        if self.saves.is_empty() {
            ui.label(RichText::new("Nothing saved yet").color(theme::QUIET));
        }
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for name in &self.saves {
                ui.horizontal(|ui| {
                    if ui.button("Load").clicked() {
                        wishes.push(Wish::Load(name.clone()));
                    }
                    // Asks again before it does
                    let sure = self.delete.as_ref() == Some(name);
                    let text = if sure { RichText::new("Really?").color(theme::BAD) } else { "Delete".into() };
                    if ui.button(text).clicked() {
                        if sure {
                            wishes.push(Wish::Delete(name.clone()));
                        }
                        self.delete = (!sure).then(|| name.clone());
                    }
                    ui.label(name);
                });
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.seed).hint_text("Seed").desired_width(170.0));
            if ui.button("New game").clicked() {
                let text = self.seed.trim();
                // Words work as seeds too, and nothing at all is a surprise
                let seed = match text.parse() {
                    Ok(n) => n,
                    Err(_) if text.is_empty() => web_time::UNIX_EPOCH.elapsed().map_or(1, |t| t.as_millis() as u64),
                    Err(_) => sim::Fnv::of(text.as_bytes()),
                };
                wishes.push(Wish::NewGame { seed });
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        ui.label(RichText::new(crate::storage::Storage::place()).small().color(theme::QUIET));
    }

    fn world(&mut self, ui: &mut egui::Ui, session: &Session, prefs: &mut Prefs, wishes: &mut Vec<Wish>) {
        let mut level = session.sim().water_level();
        if ui.add(Slider::new(&mut level, sim::SEA_FLOOR + 2..=120).text("Water level")).changed() {
            wishes.push(Wish::Send(sim::Command::SetWaterLevel { level }));
        }
        if level != sim::DEFAULT_WATER_LEVEL && ui.button("Back to normal").clicked() {
            wishes.push(Wish::Send(sim::Command::SetWaterLevel { level: sim::DEFAULT_WATER_LEVEL }));
        }
        ui.separator();
        ui.add(Slider::new(&mut prefs.hour, 0.0..=24.0).text("Time of day"));
        ui.add(Slider::new(&mut prefs.day_minutes, 0.0..=60.0).text("Minutes in a day").integer());
        ui.add(Slider::new(&mut prefs.look.cloud_cover, 0.0..=1.0).text("Clouds"));
        ui.label(RichText::new("The seed of this world is").color(theme::QUIET));
        ui.monospace(session.sim().seed().to_string());
    }

    fn developer(&mut self, ui: &mut egui::Ui, session: &Session, wishes: &mut Vec<Wish>) {
        ui.label(format!("{:.1} ms a frame, {:.0} a second", self.frame_ms, 1000.0 / self.frame_ms.max(0.1)));
        if !self.passes.is_empty() {
            let times: Vec<_> = self.passes.iter().map(|(n, ms)| format!("{n} {ms:.1}")).collect();
            ui.label(RichText::new(times.join(", ")).small().color(theme::QUIET));
        }
        let s = &self.stats;
        ui.label(format!("ground: {} pieces, {} k quads", s.ground_pieces, s.ground_quads / 1000));
        ui.label(format!("models: {}, {} k quads", s.models, s.model_quads / 1000));
        ui.label(format!("billboards: {}", s.billboards));
        ui.label(format!("shadows: {} k quads", s.shadow_quads / 1000));
        ui.label(format!("meshes to make: {}", s.waiting));
        ui.label(format!("tick {}, {} vehicles", session.sim().tick(), session.sim().vehicles().len()));
        ui.separator();
        ui.checkbox(&mut self.grid, "Show the build grid");
        ui.add(Slider::new(&mut self.delay, 0..=20).text("Delay commands, ticks"))
            .on_hover_text("What playing over a slow network would feel like");
        ui.horizontal(|ui| {
            if ui.button("Add 12 cars").clicked() {
                wishes.push(Wish::AddCars(12));
            }
            if ui.button("Add 5 islands").clicked() {
                wishes.push(Wish::Settle(5));
            }
        });
        if ui.button("Model tool").clicked() {
            wishes.push(Wish::OpenEditor);
        }
    }

    fn vehicle(&mut self, context: &egui::Context, session: &Session, wishes: &mut Vec<Wish>) {
        let Some(id) = self.vehicle else { return };
        let sim = session.sim();
        let Some(v) = sim.vehicles().get(id) else {
            self.vehicle = None;
            return;
        };
        let mut open = true;
        egui::Window::new("Vehicle")
            .open(&mut open)
            .anchor(Align2::RIGHT_BOTTOM, [-12.0, -12.0])
            .resizable(false)
            .collapsible(false)
            .show(context, |ui| {
                ui.label(&v.model);
                let second = TICKS_PER_SECOND as f32;
                ui.label(format!("{:.1} voxels a second", render::number(v.speed) * second));
                if let Some(route) = sim.routes().get(v.route) {
                    let (at, whole) = (render::number(v.distance), render::number(route.length()));
                    ui.add(egui::ProgressBar::new(at / whole).text(format!("{at:.0} of {whole:.0}")));
                }
                if let Some(owner) = sim.companies().get(v.owner) {
                    ui.label(RichText::new(&owner.name).color(theme::QUIET));
                }
                let step = Fixed::ratio(1, 10);
                let faster = |by: Fixed| {
                    // Slowing down never turns it round
                    let way = if v.speed < Fixed::ZERO { -1 } else { 1 };
                    let speed = (v.speed * way + by).clamp(Fixed::ZERO, Fixed::int(8)) * way;
                    Wish::Send(sim::Command::SetVehicleSpeed { vehicle: id, speed })
                };
                ui.horizontal(|ui| {
                    if ui.button("Slower").clicked() {
                        wishes.push(faster(-step));
                    }
                    if ui.button("Faster").clicked() {
                        wishes.push(faster(step));
                    }
                    if ui.button("Reverse").clicked() {
                        wishes.push(Wish::Send(sim::Command::SetVehicleSpeed { vehicle: id, speed: -v.speed }));
                    }
                    if ui.button("Remove").clicked() {
                        wishes.push(Wish::Send(sim::Command::RemoveVehicle { vehicle: id }));
                    }
                });
            });
        if !open {
            self.vehicle = None;
        }
    }

    fn toasts(&mut self, context: &egui::Context) {
        self.messages.retain(|m| m.2.elapsed().as_secs_f32() < 5.0);
        if self.messages.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("messages")).anchor(Align2::CENTER_TOP, [0.0, 56.0]).show(context, |ui| {
            for (text, colour, _) in &self.messages {
                egui::Frame::window(ui.style()).show(ui, |ui| ui.label(RichText::new(text).color(*colour)));
            }
        });
    }
}

fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    all: &[T],
    value: &mut T,
    name: impl Fn(T) -> &'static str,
) {
    ui.label(label);
    ui.horizontal(|ui| {
        for v in all {
            ui.selectable_value(value, *v, name(*v));
        }
    });
    ui.end_row();
}

fn graphics(ui: &mut egui::Ui, prefs: &mut Prefs) {
    ui.add(Slider::new(&mut prefs.look.resolution, 0.4..=1.0).text("Resolution"))
        .on_hover_text("Lower is faster and blurrier");
    ui.checkbox(&mut prefs.look.clouds, "Clouds");
    ui.add(Slider::new(&mut prefs.look.exposure, 0.4..=1.6).text("Brightness"));
    ui.add(Slider::new(&mut prefs.look.fog_density, 0.0..=0.0015).text("Haze"));
    ui.add(Slider::new(&mut prefs.scale, 0.7..=2.0).text("Interface size"));
    if ui.button("Back to normal").clicked() {
        *prefs = Prefs { hour: prefs.hour, ..Prefs::default() };
    }
}

/// An arrow the way the wind blows, seen from above with +y up.
fn compass(ui: &mut egui::Ui, wind: glam::Vec2) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
    let way = wind.normalize_or(glam::Vec2::X);
    let way = egui::vec2(way.x, -way.y) * 16.0;
    ui.painter().arrow(rect.center() - way / 2.0, way, egui::Stroke::new(2.0, theme::ACCENT));
}
