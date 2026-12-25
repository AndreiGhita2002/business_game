//! What is over and beside the studio.

use egui::{
    Align2, Button, Color32, ComboBox, DragValue, FontId, Pos2, RichText, ScrollArea, Sense, Shape as Drawn, Slider,
    Stroke, TextEdit, pos2, vec2,
};
use glam::{EulerRot, Quat, Vec3};
use sim::{Biome, TILE_SIZE};
use voxel::{Figure, MAX_WEIGHT, Module, VOXEL_SIZES};

use super::work::{DEEPEST, Mode, Shape, Span, Work};
use super::{Builder, MARKER, Wish};
use crate::storage::Storage;
use crate::theme;

/// The most voxels that are marked one by one
const MARKED: usize = 3000;

const MODES: [(Mode, &str, &str); 6] = [
    (Mode::Add, "Add", "1"),
    (Mode::Remove, "Remove", "2, or hold Shift"),
    (Mode::Paint, "Paint", "3"),
    (Mode::Pick, "Pick", "4, or hold Alt: takes the material that is clicked on"),
    (Mode::Block, "Structure block", "5: a place where one of several modules goes"),
    (Mode::Joint, "Joint", "6: which voxel of a module goes where the structure block was"),
];
const SHAPES: [(Shape, &str, &str); 3] = [
    (Shape::Voxel, "Voxel", "V: drag to draw"),
    (Shape::Box, "Box", "B: drag from corner to corner"),
    (Shape::Face, "Face", "N: everything joined to it that is alike"),
];

fn quiet(text: impl Into<String>) -> RichText {
    RichText::new(text).small().color(theme::QUIET)
}

/// Draws on the picture, at places in the studio.
struct Pen<'a> {
    painter: &'a egui::Painter,
    matrix: glam::Mat4,
    screen: egui::Vec2,
}

impl Pen<'_> {
    fn at(&self, p: Vec3) -> Option<Pos2> {
        let q = self.matrix * p.extend(1.0);
        // Not what is behind the camera
        (q.w > 0.1).then(|| pos2((q.x / q.w * 0.5 + 0.5) * self.screen.x, (0.5 - q.y / q.w * 0.5) * self.screen.y))
    }

    fn line(&self, a: Vec3, b: Vec3, stroke: Stroke) {
        if let (Some(a), Some(b)) = (self.at(a), self.at(b)) {
            self.painter.line_segment([a, b], stroke);
        }
    }

    /// The edges of a box whose corners are found by `place`.
    fn edges(&self, low: Vec3, high: Vec3, place: &impl Fn(Vec3) -> Vec3, stroke: Stroke) {
        let corner = |i: usize| {
            place(Vec3::new(
                if i & 1 == 0 { low.x } else { high.x },
                if i & 2 == 0 { low.y } else { high.y },
                if i & 4 == 0 { low.z } else { high.z },
            ))
        };
        for i in 0..8 {
            for bit in [1, 2, 4].into_iter().filter(|b| i & b == 0) {
                self.line(corner(i), corner(i | bit), stroke);
            }
        }
    }

    fn words(&self, p: Vec3, text: &str, colour: Color32) {
        let Some(p) = self.at(p) else { return };
        let text = self.painter.layout_no_wrap(text.into(), FontId::proportional(12.5), colour);
        let rect = Align2::CENTER_BOTTOM.anchor_size(p - vec2(0.0, 10.0), text.size());
        self.painter.rect_filled(rect.expand2(vec2(5.0, 2.0)), 4.0, theme::SHADE);
        self.painter.galley(rect.min, text, colour);
    }
}

impl Builder {
    /// What cannot be a voxel: names, the joint, and what a click would do.
    pub(super) fn marks(&self, ui: &egui::Ui) {
        let screen = vec2(self.size.x, self.size.y) / ui.ctx().pixels_per_point();
        let pen = Pen { painter: ui.painter(), matrix: self.orbit.camera().matrix(self.size.x / self.size.y), screen };
        let work = self.work();
        for (part, i, at, turn) in work.figure.blocks() {
            let chosen = (part, Some(i)) == (work.part, work.block);
            let colour = if chosen { theme::ACCENT } else { theme::BLOCK };
            let stroke = Stroke::new(if chosen { 2.0 } else { 1.0 }, colour);
            pen.edges(Vec3::splat(-0.5), Vec3::splat(0.5), &|p| at + turn * p, stroke);
            // The way the module's x goes
            if let (Some(a), Some(b)) = (pen.at(at), pen.at(at + turn * Vec3::X * 1.8)) {
                pen.painter.arrow(a, b - a, Stroke::new(2.0, colour));
            }
            pen.words(at + Vec3::Z * 0.5, &work.figure.parts()[part].blocks[i].name, colour);
        }
        if let Some(m) = &work.figure.module {
            let at = Vec3::from(m.joint);
            pen.edges(Vec3::splat(-0.5), Vec3::splat(0.5), &|p| at + p, Stroke::new(2.0, theme::BLOCK));
            pen.words(at + Vec3::Z * 0.5, &format!("joins {}", m.block), theme::BLOCK);
        }

        let idle = !self.turning && !self.sliding;
        if !idle || work.is_drawing() || ui.ctx().egui_wants_pointer_input() || !ui.input(|i| i.pointer.has_pointer()) {
            return;
        }
        let (origin, way) = self.ray(self.mouse);
        let Some(aim) = work.aim(origin, way) else { return };
        let (at, turn) = work.figure.poses(0.0)[aim.part];
        let pivot = work.figure.parts()[aim.part].pivot;
        let place = |p: Vec3| at + turn * (p - pivot);
        let mode = self.mode();
        let spans = work.spans(&self.tools, mode, aim, origin, way);
        let colour = if mode == Mode::Remove { theme::BAD } else { theme::ACCENT };
        let corners = |s: &Span| (Vec3::from(s.low.map(|v| v as f32)), Vec3::from(s.high.map(|v| v as f32 + 1.0)));
        if spans.len() <= 4 {
            for (low, high) in spans.iter().map(corners) {
                pen.edges(low, high, &place, Stroke::new(1.5, colour));
            }
            return;
        }
        // Too many for lines: the face itself instead
        let axis = (0..3).find(|a| aim.outward[*a] != 0).unwrap_or(2);
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for (low, high) in spans.iter().take(MARKED).map(corners) {
            // Whichever end is at the face that was pointed at
            let at_face = (aim.voxel[axis] + (aim.outward[axis] > 0) as i32) as f32;
            let four = [(low[u], low[v]), (high[u], low[v]), (high[u], high[v]), (low[u], high[v])].map(|(a, b)| {
                let mut p = Vec3::ZERO;
                (p[axis], p[u], p[v]) = (at_face, a, b);
                pen.at(place(p))
            });
            if let [Some(a), Some(b), Some(c), Some(d)] = four {
                pen.painter.add(Drawn::convex_polygon(vec![a, b, c, d], theme::TOUCHED, Stroke::NONE));
            }
        }
    }

    pub(super) fn panels(&mut self, ui: &mut egui::Ui, wishes: &mut Vec<Wish>) {
        egui::Panel::top("builder bar").show(ui, |ui| self.bar(ui, wishes));
        egui::Panel::left("models").default_size(270.0).size_range(230.0..=420.0).show(ui, |ui| {
            ui.add_space(6.0);
            let room = ui.available_height();
            ScrollArea::vertical().id_salt("list").max_height(room * 0.42).auto_shrink([false, true]).show(ui, |ui| {
                self.list(ui, wishes);
            });
            ui.separator();
            ScrollArea::vertical().id_salt("making").auto_shrink([false; 2]).show(ui, |ui| {
                self.colours(ui);
                ui.separator();
                self.parts(ui);
            });
        });
        egui::Panel::right("structure").default_size(380.0).size_range(300.0..=900.0).show(ui, |ui| {
            ui.add_space(6.0);
            self.small_world(ui);
            ui.separator();
            ScrollArea::vertical().id_salt("structure").auto_shrink([false; 2]).show(ui, |ui| {
                self.purpose(ui);
                ui.separator();
                self.mixing(ui, wishes);
            });
        });
    }

    fn bar(&mut self, ui: &mut egui::Ui, wishes: &mut Vec<Wish>) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("To the world").clicked() {
                wishes.push(Wish::Leave);
            }
            ui.separator();
            for (mode, name, tip) in MODES {
                ui.selectable_value(&mut self.tools.mode, mode, name).on_hover_text(tip);
            }
            ui.separator();
            let shaped = matches!(self.tools.mode, Mode::Add | Mode::Remove | Mode::Paint);
            ui.add_enabled_ui(shaped, |ui| {
                for (shape, name, tip) in SHAPES {
                    ui.selectable_value(&mut self.tools.shape, shape, name).on_hover_text(tip);
                }
                ui.add_enabled_ui(self.tools.shape != Shape::Voxel, |ui| {
                    ui.add(DragValue::new(&mut self.tools.depth).range(1..=DEEPEST).speed(0.1).suffix(" thick"))
                        .on_hover_text("How many layers of voxels a box or a face is");
                });
                ui.label("Mirror");
                for (on, name) in self.tools.mirror.iter_mut().zip(["x", "y"]) {
                    ui.toggle_value(on, name).on_hover_text("The same on the other side of the part's pivot");
                }
            });
            if self.tools.mode == Mode::Block {
                ui.separator();
                let names = self.block_names();
                named(ui, "next block", &mut self.tools.block, &names);
            }
            ui.separator();
            let work = self.work_mut();
            if ui.add_enabled(work.can_undo(), Button::new("Undo")).clicked() {
                work.undo();
            }
            if ui.add_enabled(work.can_redo(), Button::new("Redo")).clicked() {
                work.redo();
            }
            if ui.button("Look at all").on_hover_text("F").clicked() {
                self.look_at_all();
            }
        });
    }

    /// Every name on a structure block or a module, in order.
    fn block_names(&self) -> Vec<String> {
        let figures = || self.library().iter().map(|(_, f)| f);
        let blocks = figures().flat_map(|f| f.parts()).flat_map(|p| &p.blocks).map(|b| &b.name);
        let modules = figures().filter_map(|f| f.module.as_ref()).map(|m| &m.block);
        let all: std::collections::BTreeSet<&String> = blocks.chain(modules).collect();
        all.into_iter().cloned().collect()
    }

    fn list(&mut self, ui: &mut egui::Ui, wishes: &mut Vec<Wish>) {
        ui.horizontal(|ui| {
            let field = ui.add(TextEdit::singleline(&mut self.name).desired_width(ui.available_width() - 60.0));
            if field.lost_focus() && self.name != self.current {
                wishes.push(Wish::Rename(self.name.clone()));
            }
            let field = field.on_hover_text("Type another name and press Enter to rename it");
            drop(field);
            if ui.button("Save").on_hover_text("Command or Ctrl and S").clicked() {
                wishes.push(Wish::Save);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("New").clicked() {
                wishes.push(Wish::New(None));
            }
            if ui.button("Copy").clicked() {
                wishes.push(Wish::Duplicate);
            }
            ui.menu_button("More", |ui| self.more(ui, wishes));
            let unsaved = self.works.values().filter(|w| w.unsaved).count();
            if unsaved > 1 && ui.button(format!("Save all {unsaved}")).clicked() {
                wishes.push(Wish::SaveAll);
            }
        });
        // Those that stand by themselves, and then the modules by what for
        let mut groups = std::collections::BTreeMap::<Option<&str>, Vec<&str>>::new();
        for (name, figure) in self.library().iter().filter(|(n, _)| *n != MARKER) {
            groups.entry(figure.module.as_ref().map(|m| m.block.as_str())).or_default().push(name);
        }
        for (block, names) in groups {
            ui.label(match block {
                Some(b) => RichText::new(format!("For {b}")).color(theme::BLOCK),
                None => RichText::new("Whole models").color(theme::QUIET),
            });
            for name in names {
                let unsaved = self.works.get(name).is_some_and(|w| w.unsaved);
                let text = if unsaved { format!("{name}  (not saved)") } else { name.to_string() };
                let text = if unsaved { RichText::new(text).color(theme::ACCENT) } else { RichText::new(text) };
                if ui.selectable_label(name == self.current, text).clicked() {
                    wishes.push(Wish::Open(name.into()));
                }
            }
        }
    }

    fn more(&mut self, ui: &mut egui::Ui, wishes: &mut Vec<Wish>) {
        let saved = self.saved.get(&self.current).is_some();
        let own = self.own.contains(&self.current);
        if ui.add_enabled(saved && self.work().unsaved, Button::new("Back to how it was saved")).clicked() {
            wishes.push(Wish::Revert);
            ui.close();
        }
        if Storage::has_source() {
            let tip = "Written to content/models, to be part of the game for everyone";
            if ui.button("Save with the game's own models").on_hover_text(tip).clicked() {
                wishes.push(Wish::SaveInSource);
                ui.close();
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            if ui.button("Download").clicked() {
                wishes.push(Wish::Download);
                ui.close();
            }
            if ui.button("Open a file").clicked() {
                wishes.push(Wish::Upload);
                ui.close();
            }
        }
        // Its own menu, so that one click is never enough
        let asks = ui.add_enabled_ui(own || !saved, |ui| {
            ui.menu_button("Delete", |ui| {
                if ui.button(RichText::new("Really delete it").color(theme::BAD)).clicked() {
                    wishes.push(Wish::Delete);
                    ui.close();
                }
            });
        });
        if !own && saved {
            asks.response.on_hover_text("It comes with the game");
        }
    }

    fn colours(&mut self, ui: &mut egui::Ui) {
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            for (id, m) in self.palette() {
                let [r, g, b] = m.colour;
                let colour = Color32::from(egui::Rgba::from_rgb(r, g, b));
                let edge = if id == self.tools.material { theme::ACCENT } else { Color32::TRANSPARENT };
                let button = Button::new("").fill(colour).stroke((2.0, edge)).min_size(vec2(24.0, 24.0));
                if ui.add(button).on_hover_text(&m.name).clicked() {
                    picked = Some(id);
                }
            }
        });
        if let Some(id) = picked {
            self.tools.material = id;
            if !matches!(self.tools.mode, Mode::Add | Mode::Paint) {
                self.tools.mode = Mode::Add;
            }
        }
        if let Some((_, m)) = self.palette().find(|(id, _)| *id == self.tools.material) {
            ui.label(&m.name);
        }
    }

    fn parts(&mut self, ui: &mut egui::Ui) {
        let work = self.work_mut();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Parts").color(theme::QUIET));
            if ui.button("Add").clicked() {
                work.add_part();
            }
            if ui.add_enabled(work.can_remove_part(), Button::new("Remove")).clicked() {
                work.remove_part();
            }
            if ui.button("Trim").on_hover_text("Shrink the part's box to its voxels").clicked() {
                work.trim();
            }
            if ui.button("Turn").on_hover_text("The whole model, a quarter to the left").clicked() {
                work.turn();
            }
        });
        let mut depth: Vec<usize> = Vec::new();
        let mut chosen = None;
        for (i, p) in work.figure.parts().iter().enumerate() {
            depth.push(p.parent().map_or(0, |q| depth[q] + 1));
            let name = format!("{}{}", "    ".repeat(depth[i]), p.name);
            if ui.selectable_label(i == work.part, name).clicked() {
                chosen = Some(i);
            }
        }
        if let Some(i) = chosen {
            (work.part, work.block) = (i, None);
        }

        // The fields are on a copy, which goes back if anything was changed
        let index = work.part;
        let own = &work.figure.parts()[index];
        let mut name = own.name.clone();
        let (mut at, mut turn, mut pivot, mut wheel) = (own.at, own.turn, own.pivot, own.wheel);
        let [w, d, h] = own.model.size();
        let mut on = own.parent();
        egui::Grid::new("part").num_columns(2).show(ui, |ui| {
            ui.label("Name");
            ui.add(TextEdit::singleline(&mut name).desired_width(130.0));
            ui.end_row();
            ui.label("Place");
            triple(ui, &mut at, 0.1, "");
            ui.end_row();
            ui.label("Turn");
            let (z, y, x) = turn.to_euler(EulerRot::ZYX);
            // The nought makes one out of a -0
            let mut degrees = Vec3::new(x, y, z).map(|v| (v.to_degrees() * 100.0).round() / 100.0 + 0.0);
            if triple(ui, &mut degrees, 1.0, "°") {
                let r = degrees.map(f32::to_radians);
                turn = Quat::from_euler(EulerRot::ZYX, r.z, r.y, r.x);
            }
            ui.end_row();
            ui.label("Pivot");
            triple(ui, &mut pivot, 0.1, "");
            ui.end_row();
            ui.label("Hangs on");
            hangs_on(ui, &work.figure, index, &mut on);
            ui.end_row();
            ui.label("Wheel");
            ui.checkbox(&mut wheel, "rolls as it drives");
            ui.end_row();
            ui.label("Box");
            ui.label(format!("{w} x {d} x {h}"));
            ui.end_row();
        });
        let own = &work.figure.parts()[index];
        if on != own.parent() {
            work.hang(on);
        } else if (&name, at, turn, pivot, wheel) != (&own.name, own.at, own.turn, own.pivot, own.wheel) {
            work.change("part", |f| {
                let part = f.part_mut(index).expect("the chosen part");
                (part.name, part.at, part.turn, part.pivot, part.wheel) = (name, at, turn, pivot, wheel);
            });
        }
    }

    fn small_world(&mut self, ui: &mut egui::Ui) {
        let wide = ui.available_width();
        let size = vec2(wide, (wide * 0.72).min(ui.available_height() * 0.5));
        let dots = ui.ctx().pixels_per_point();
        self.preview.wanted = [(size.x * dots) as u32, (size.y * dots) as u32];
        let picture = self.preview.picture.as_ref().map(|p| p.id);
        let (rect, held) = ui.allocate_exact_size(size, Sense::click_and_drag());
        if let Some(id) = picture {
            let whole = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(id, rect, whole, Color32::WHITE);
        }
        let by = held.drag_delta();
        if held.dragged_by(egui::PointerButton::Middle) || (held.dragged() && self.shift) {
            self.preview.orbit.slide(by.x, by.y);
        } else {
            self.preview.orbit.turn(by.x, by.y);
        }
        // Not under the ground
        let floor = self.preview.world.middle().z;
        self.preview.orbit.focus.z = self.preview.orbit.focus.z.clamp(floor, floor + 200.0);
        if held.hovered() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            self.preview.orbit.zoom(scroll / 40.0 + (pinch - 1.0) * 8.0);
        }
        held.on_hover_cursor(egui::CursorIcon::Grab);

        ui.horizontal_wrapped(|ui| {
            if ui.button("Shuffle").on_hover_text("Another pick of modules").clicked() {
                self.preview.seed = self.preview.seed.wrapping_add(if self.preview.several { 9 } else { 1 });
            }
            if ui.checkbox(&mut self.preview.several, "Nine of them").changed() {
                self.preview.reframe = true;
            }
            if ui.button("Look at all").clicked() {
                self.preview.reframe = true;
            }
            let mut biome = self.preview.world.biome;
            ComboBox::from_id_salt("climate").selected_text(biome.name()).width(90.0).show_ui(ui, |ui| {
                for b in Biome::ALL {
                    ui.selectable_value(&mut biome, b, b.name());
                }
            });
            if biome != self.preview.world.biome {
                self.new_climate = Some(biome);
            }
        });
        self.voxel_size(ui);
    }

    /// Of the structure that is shown, as a module takes on the size of what
    /// it is put in.
    fn voxel_size(&mut self, ui: &mut egui::Ui) {
        let root = self.preview.root.clone();
        let Some(figure) = self.library().get(&root) else { return };
        let mut size = figure.voxel_size;
        let pieces = self.library().assemble(&root, self.preview.seed, &self.preview.pins);
        let (low, high) = self.library().bounds(&pieces);
        ui.horizontal(|ui| {
            ui.label("Voxel size");
            ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(60.0);
            let slider = Slider::new(&mut size, VOXEL_SIZES).step_by(0.125).logarithmic(true).max_decimals(3);
            let tip = "How big its voxels are in the world, where the ground's are 1";
            if ui.add(slider).on_hover_text(tip).changed() {
                self.open_work(&root).change("voxel size", |f| f.voxel_size = size);
                self.preview.reframe = false;
            }
        });
        let real = (high - low) * size;
        let tiles = (real / TILE_SIZE as f32).ceil();
        let whose = if root == self.current { String::new() } else { format!("{root}: ") };
        ui.label(quiet(format!(
            "{whose}{:.0} x {:.0} and {:.0} high in the world, on {} x {} tiles",
            real.x, real.y, real.z, tiles.x, tiles.y
        )));
    }

    /// A model to change something about without going to it.
    fn open_work(&mut self, name: &str) -> &mut Work {
        if !self.works.contains_key(name) {
            let figure = self.library().get(name).cloned().unwrap_or_default();
            self.works.insert(name.into(), Work::new(figure));
        }
        self.works.get_mut(name).expect("opened above")
    }

    /// What the model is for, and the structure block that is chosen in it.
    fn purpose(&mut self, ui: &mut egui::Ui) {
        let names = self.block_names();
        let next = self.tools.block.clone();
        let work = self.work_mut();
        let mut module = work.figure.module.clone();
        ui.horizontal(|ui| {
            if ui.radio(module.is_none(), "A whole model").clicked() {
                module = None;
            }
            if ui.radio(module.is_some(), "A module").on_hover_text("Goes in place of a structure block").clicked()
                && module.is_none()
            {
                module = Some(Module::new(&next));
            }
        });
        if let Some(m) = &mut module {
            egui::Grid::new("module").num_columns(2).show(ui, |ui| {
                ui.label("Goes in place of");
                named(ui, "module for", &mut m.block, &names);
                ui.end_row();
                ui.label("Joint");
                let mut joint = Vec3::from(m.joint);
                let tip = "The middle of the voxel that lands where the structure block was. \
                           Or click on it with the Joint tool.";
                ui.scope(|ui| triple(ui, &mut joint, 0.05, "")).response.on_hover_text(tip);
                m.joint = joint.to_array();
                ui.end_row();
            });
        }
        // An empty name would not be read again
        if module != work.figure.module && module.as_ref().is_none_or(|m| !m.block.is_empty()) {
            work.change("module", |f| f.module = module);
        }

        let (part, index) = (work.part, work.block);
        let Some(block) = work.chosen_block() else {
            if work.figure.blocks().next().is_some() {
                ui.label(quiet("Click on a structure block to change it"));
            }
            return;
        };
        let mut new = block.clone();
        let mut gone = false;
        ui.separator();
        egui::Grid::new("block").num_columns(2).show(ui, |ui| {
            ui.label("Structure block");
            named(ui, "block", &mut new.name, &names);
            ui.end_row();
            ui.label("Voxel");
            ui.horizontal(|ui| {
                for v in &mut new.at {
                    ui.add(DragValue::new(v).range(-256..=512).speed(0.1));
                }
            });
            ui.end_row();
            ui.label("Turned");
            ui.horizontal(|ui| {
                for turn in 0..4 {
                    ui.selectable_value(&mut new.turn, turn, format!("{}°", turn as u32 * 90)).on_hover_text("R");
                }
            });
            ui.end_row();
            ui.label("Left empty");
            weight(ui, &mut new.nothing).on_hover_text("How often nothing goes here, against the modules' weights");
            ui.end_row();
        });
        if ui.button("Remove it").clicked() {
            gone = true;
        }
        if gone {
            work.remove_block();
        } else if new != *block && !new.name.is_empty() {
            let index = index.expect("one is chosen");
            work.change("block", |f| f.part_mut(part).expect("the chosen part").blocks[index] = new);
        }
    }

    /// What goes in each structure block there is in the structure, and how
    /// often.
    fn mixing(&mut self, ui: &mut egui::Ui, wishes: &mut Vec<Wish>) {
        let root = self.preview.root.clone();
        let blocks: Vec<String> = self.library().blocks_in(&root).into_iter().map(String::from).collect();
        let count = self.library().combinations(&root);
        ui.horizontal(|ui| {
            ui.heading(&root);
            ui.label(
                RichText::new(match count {
                    1 => "always the same".into(),
                    n if n > 1_000_000 => "over a million combinations".into(),
                    n => format!("{n} combinations"),
                })
                .color(theme::QUIET),
            );
        });
        ui.checkbox(&mut self.around, "Show the rest of it in the studio")
            .on_hover_text("With what goes in its structure blocks, or round a module, as it is in the small world");
        if blocks.is_empty() {
            ui.label(quiet(
                "Nothing in it changes. Put down a structure block, name it, and make a few modules \
                 for that name: each time this is built, one of them is picked.",
            ));
        }
        for block in blocks {
            self.block_mix(ui, &block, wishes);
        }
    }

    fn block_mix(&mut self, ui: &mut egui::Ui, block: &str, wishes: &mut Vec<Wish>) {
        let modules: Vec<(String, u32)> =
            self.library().modules(block).map(|(n, m)| (n.to_string(), m.weight)).collect();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(block).color(theme::BLOCK));
            if ui.button("New").on_hover_text("Another module for this").clicked() {
                wishes.push(Wish::New(Some(block.into())));
            }
        });
        if modules.is_empty() {
            ui.label(RichText::new("Nothing fits here yet").small().color(theme::BAD));
            return;
        }
        let all: u32 = modules.iter().map(|m| m.1).sum();
        let pinned = self.preview.pins.get(block).cloned();
        egui::Grid::new(("mix", block)).num_columns(4).show(ui, |ui| {
            if ui.radio(pinned.is_none(), "Any").on_hover_text("Picked at random, as in the game").clicked() {
                self.preview.pins.remove(block);
            }
            ui.label("");
            ui.label(quiet("weight"));
            ui.end_row();
            for (name, was) in modules {
                let tip = "Always show this one here. Changes nothing in the game.";
                if ui.radio(pinned.as_ref() == Some(&name), &name).on_hover_text(tip).clicked() {
                    self.preview.pins.insert(block.into(), name.clone());
                }
                if ui.button("Edit").clicked() {
                    wishes.push(Wish::Open(name.clone()));
                }
                let mut now = was;
                weight(ui, &mut now).on_hover_text("How often it is picked, against the others. At 0 never.");
                if now != was {
                    self.open_work(&name).change("weight", |f| {
                        f.module.iter_mut().for_each(|m| m.weight = now);
                    });
                }
                ui.label(quiet(if all > 0 {
                    format!("{:.0}%", was as f32 * 100.0 / all as f32)
                } else {
                    "never".into()
                }));
                ui.end_row();
            }
        });
    }
}

fn weight(ui: &mut egui::Ui, v: &mut u32) -> egui::Response {
    ui.add(DragValue::new(v).range(0..=MAX_WEIGHT).speed(0.05))
}

/// A name to type, or to take from those there are.
fn named(ui: &mut egui::Ui, id: &str, name: &mut String, names: &[String]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.add(TextEdit::singleline(name).id_salt(id).hint_text("house_roof").char_limit(60).desired_width(120.0));
        ui.add_enabled_ui(!names.is_empty(), |ui| {
            ui.menu_button("...", |ui| {
                for n in names {
                    if ui.button(n).clicked() {
                        *name = n.clone();
                        ui.close();
                    }
                }
            });
        });
    });
}

fn hangs_on(ui: &mut egui::Ui, figure: &Figure, part: usize, on: &mut Option<usize>) {
    let parts = figure.parts();
    let name = |p: Option<usize>| p.map_or("nothing".to_string(), |p| parts[p].name.clone());
    ComboBox::from_id_salt("hangs on").selected_text(name(*on)).show_ui(ui, |ui| {
        for p in std::iter::once(None).chain((0..parts.len()).map(Some)) {
            if p.is_none_or(|p| !figure.hangs_on(p, part)) {
                ui.selectable_value(on, p, name(p));
            }
        }
    });
}

fn triple(ui: &mut egui::Ui, v: &mut Vec3, speed: f32, suffix: &str) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let mut changed = false;
        for a in 0..3 {
            let field = DragValue::new(&mut v[a]).speed(speed).max_decimals(2).range(-999.0..=999.0).suffix(suffix);
            changed |= ui.add(field).changed();
        }
        changed
    })
    .inner
}
