//! The model tool: a figure standing in the world, to be built voxel by voxel
//! in the light it will be seen in. For making the game rather than playing it.

use content::{MaterialId, Materials};
use egui::{Color32, DragValue, RichText};
use glam::{EulerRot, Quat, Vec3};
use voxel::{Figure, FigurePart, VoxelHit, VoxelModel};

use crate::theme;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Brush {
    Add,
    Remove,
    Paint,
    Pick,
}

/// What the editor wants done that it cannot do itself.
pub enum Wish {
    Open(String),
    Save { name: String, text: String },
    Close,
}

pub struct Editor {
    pub name: String,
    pub figure: Figure,
    /// Where it stands
    pub at: Vec3,
    part: usize,
    material: MaterialId,
    brush: Brush,
    /// The figure has changed since it was last given to the renderer
    pub changed: bool,
    unsaved: bool,
    before: Vec<Figure>,
    after: Vec<Figure>,
    message: Option<String>,
}

/// The name it has in the renderer while it is being worked on, so that the
/// real one stays as it is until it is saved.
pub const SHOWN_AS: &str = "(in the editor)";

fn block() -> VoxelModel {
    let mut m = VoxelModel::new(8, 8, 8);
    m.fill([0; 3], [7, 7, 0], MaterialId(1));
    m
}

impl Editor {
    pub fn new(at: Vec3) -> Editor {
        let mut figure = Figure::default();
        figure.add(FigurePart::new("body", block(), Vec3::new(4.0, 4.0, 0.0)), None).expect("room for one part");
        Editor::open("new model", figure, at)
    }

    pub fn open(name: &str, figure: Figure, at: Vec3) -> Editor {
        Editor {
            name: name.into(),
            figure,
            at,
            part: 0,
            material: MaterialId(1),
            brush: Brush::Add,
            changed: true,
            unsaved: false,
            before: vec![],
            after: vec![],
            message: None,
        }
    }

    /// Before every change, so that it can be undone.
    fn note(&mut self) {
        self.before.push(self.figure.clone());
        if self.before.len() > 200 {
            self.before.remove(0);
        }
        self.after.clear();
        (self.changed, self.unsaved) = (true, true);
    }

    pub fn undo(&mut self) {
        if let Some(f) = self.before.pop() {
            self.after.push(std::mem::replace(&mut self.figure, f));
            self.went_back();
        }
    }

    pub fn redo(&mut self) {
        if let Some(f) = self.after.pop() {
            self.before.push(std::mem::replace(&mut self.figure, f));
            self.went_back();
        }
    }

    fn went_back(&mut self) {
        self.part = self.part.min(self.figure.parts().len() - 1);
        (self.changed, self.unsaved) = (true, true);
    }

    pub fn saved(&mut self) {
        self.unsaved = false;
    }

    /// A click on the world, along this ray. `other` is with the shift key
    /// held, which takes away whatever the brush.
    pub fn click(&mut self, origin: Vec3, direction: Vec3, other: bool) {
        let Some((part, hit)) = self.figure.cast(origin - self.at, direction) else { return };
        self.part = part;
        match if other { Brush::Remove } else { self.brush } {
            Brush::Add => self.put(hit),
            Brush::Remove => self.set(hit.voxel, MaterialId::AIR),
            Brush::Paint => self.set(hit.voxel, self.material),
            Brush::Pick => {
                self.material = self.figure.parts()[part].model.get(hit.voxel);
                self.brush = Brush::Paint;
            }
        }
    }

    fn set(&mut self, voxel: [i32; 3], m: MaterialId) {
        // The last voxel has to stay, or there is nothing left to click on
        let model = &self.figure.parts()[self.part].model;
        if m.is_air() && model.positions().filter(|p| !model.get(*p).is_air()).count() <= 1 {
            self.message = Some("The last voxel of a part cannot go. Remove the part instead.".into());
            return;
        }
        self.note();
        self.figure.part_mut(self.part).expect("the chosen part").model.set(voxel, m);
    }

    /// Adds a voxel against a face, making the box bigger if it has to be.
    fn put(&mut self, hit: VoxelHit) {
        let to: [i32; 3] = std::array::from_fn(|a| hit.voxel[a] + hit.outward[a]);
        let size = self.figure.parts()[self.part].model.size();
        let by = to.map(|v| (-v).max(0));
        let grown: [i32; 3] = std::array::from_fn(|a| (size[a] + by[a]).max(to[a] + 1));
        if grown.iter().any(|s| *s > 256) {
            self.message = Some("A part is at most 256 voxels along each side.".into());
            return;
        }
        self.note();
        let part = self.figure.part_mut(self.part).expect("the chosen part");
        if grown != size {
            part.model = part.model.resized(grown, by);
            part.pivot += Vec3::from(by.map(|v| v as f32));
        }
        part.model.set(std::array::from_fn(|a| to[a] + by[a]), self.material);
    }

    /// Makes the box as small as its voxels allow.
    fn trim(&mut self) {
        self.note();
        let part = self.figure.part_mut(self.part).expect("the chosen part");
        let solid: Vec<_> = part.model.positions().filter(|p| !part.model.get(*p).is_air()).collect();
        let low: [i32; 3] = std::array::from_fn(|a| solid.iter().map(|p| p[a]).min().unwrap_or(0));
        let high: [i32; 3] = std::array::from_fn(|a| solid.iter().map(|p| p[a]).max().unwrap_or(0));
        part.model = part.model.resized(std::array::from_fn(|a| high[a] - low[a] + 1), low.map(|v| -v));
        part.pivot -= Vec3::from(low.map(|v| v as f32));
    }

    pub fn panel(&mut self, ui: &mut egui::Ui, materials: &Materials, names: &[String]) -> Option<Wish> {
        let mut wish = None;
        ui.horizontal(|ui| {
            ui.heading("Model tool");
            if self.unsaved {
                ui.label(RichText::new("not saved").color(theme::ACCENT));
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(130.0));
            if ui.button("Save").clicked() {
                wish = Some(Wish::Save { name: self.name.clone(), text: self.figure.write(materials) });
            }
            ui.menu_button("Open", |ui| {
                for name in names {
                    if ui.button(name).clicked() {
                        wish = Some(Wish::Open(name.clone()));
                        ui.close();
                    }
                }
            });
            if ui.button("Close").clicked() {
                wish = Some(Wish::Close);
            }
        });
        if let Some(m) = &self.message {
            ui.label(RichText::new(m).color(theme::BAD));
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.before.is_empty(), egui::Button::new("Undo")).clicked() {
                self.undo();
            }
            if ui.add_enabled(!self.after.is_empty(), egui::Button::new("Redo")).clicked() {
                self.redo();
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            for b in [Brush::Add, Brush::Remove, Brush::Paint, Brush::Pick] {
                ui.selectable_value(&mut self.brush, b, format!("{b:?}"));
            }
        });
        ui.label(RichText::new("Shift and click removes, whatever the brush").small().color(theme::QUIET));
        self.palette(ui, materials);
        ui.separator();
        self.parts(ui);
        wish
    }

    fn palette(&mut self, ui: &mut egui::Ui, materials: &Materials) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
            for (id, m) in materials.iter() {
                let [r, g, b] = m.colour;
                let colour = Color32::from(egui::Rgba::from_rgb(r, g, b));
                let edge = if id == self.material { theme::ACCENT } else { Color32::TRANSPARENT };
                let button = egui::Button::new("").fill(colour).stroke((2.0, edge)).min_size(egui::vec2(24.0, 24.0));
                if ui.add(button).on_hover_text(&m.name).clicked() {
                    self.material = id;
                    if self.brush == Brush::Remove {
                        self.brush = Brush::Add;
                    }
                }
            }
        });
        if let Some((_, m)) = materials.iter().find(|(id, _)| *id == self.material) {
            ui.label(&m.name);
        }
    }

    fn parts(&mut self, ui: &mut egui::Ui) {
        let mut depth: Vec<usize> = Vec::new();
        for (i, p) in self.figure.parts().iter().enumerate() {
            depth.push(p.parent().map_or(0, |q| depth[q] + 1));
            let name = format!("{}{}", "    ".repeat(depth[i]), p.name);
            if ui.selectable_label(i == self.part, name).clicked() {
                self.part = i;
            }
        }
        ui.horizontal(|ui| {
            if ui.button("Add part").clicked() {
                self.note();
                let mut part = FigurePart::new("part", block(), Vec3::new(4.0, 4.0, 0.0));
                part.at = Vec3::new(0.0, 0.0, self.figure.parts()[self.part].model.size()[2] as f32);
                match self.figure.add(part, Some(self.part)) {
                    Ok(i) => self.part = i,
                    Err(e) => self.message = Some(e.to_string()),
                }
            }
            // Something has to be left
            let all = (0..self.figure.parts().len()).all(|i| self.figure.hangs_on(i, self.part));
            if ui.add_enabled(!all, egui::Button::new("Remove part")).clicked() {
                self.note();
                self.figure.remove(self.part);
                self.part = 0;
            }
            if ui.button("Trim").on_hover_text("Shrink the part's box to its voxels").clicked() {
                self.trim();
            }
        });

        // The fields are on a copy, which goes back if anything was changed
        let mut part = self.figure.parts()[self.part].clone();
        egui::Grid::new("part").num_columns(2).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut part.name).desired_width(130.0));
            ui.end_row();
            ui.label("Place");
            triple(ui, &mut part.at, 0.1, "");
            ui.end_row();
            ui.label("Turn");
            let (z, y, x) = part.turn.to_euler(EulerRot::ZYX);
            let mut degrees = Vec3::new(x, y, z).map(|v| (v.to_degrees() * 100.0).round() / 100.0);
            if triple(ui, &mut degrees, 1.0, "°") {
                let r = degrees.map(f32::to_radians);
                part.turn = Quat::from_euler(EulerRot::ZYX, r.z, r.y, r.x);
            }
            ui.end_row();
            ui.label("Pivot");
            triple(ui, &mut part.pivot, 0.1, "");
            ui.end_row();
            ui.label("Hangs on");
            ui.horizontal(|ui| self.hangs_on(ui));
            ui.end_row();
            ui.label("Wheel");
            ui.checkbox(&mut part.wheel, "rolls as it drives");
            ui.end_row();
        });
        // Hanging it elsewhere above may have moved it in the list
        if let Some(own) =
            self.figure.parts().get(self.part).filter(|p| p.model == part.model && p.parent() == part.parent())
            && *own != part
        {
            self.note();
            *self.figure.part_mut(self.part).expect("the chosen part") = part;
        }
    }

    fn hangs_on(&mut self, ui: &mut egui::Ui) {
        let parts = self.figure.parts();
        let parent = parts[self.part].parent();
        let name = |p: Option<usize>| p.map_or("nothing".to_string(), |p| parts[p].name.clone());
        let mut wanted = parent;
        egui::ComboBox::from_id_salt("hangs on").selected_text(name(parent)).show_ui(ui, |ui| {
            for p in std::iter::once(None).chain((0..parts.len()).map(Some)) {
                if p.is_none_or(|p| !self.figure.hangs_on(p, self.part)) {
                    ui.selectable_value(&mut wanted, p, name(p));
                }
            }
        });
        if wanted != parent {
            self.note();
            match self.figure.hang(self.part, wanted) {
                Ok(i) => self.part = i,
                Err(e) => self.message = Some(e.to_string()),
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Straight down onto a column of the new model's plate.
    fn click(e: &mut Editor, x: f32, y: f32, other: bool) {
        e.click(e.at + Vec3::new(x, y, 50.0), -Vec3::Z, other);
    }

    fn count(e: &Editor) -> usize {
        let m = &e.figure.parts()[0].model;
        m.positions().filter(|p| !m.get(*p).is_air()).count()
    }

    #[test]
    fn voxels_are_added_removed_and_undone() {
        let mut e = Editor::new(Vec3::new(100.0, 50.0, 30.0));
        assert_eq!(count(&e), 64);
        click(&mut e, 0.5, 0.5, false);
        click(&mut e, 0.5, 0.5, false);
        assert_eq!(count(&e), 66);
        assert!(!e.figure.parts()[0].model.get([4, 4, 2]).is_air());
        click(&mut e, 0.5, 0.5, true);
        assert_eq!(count(&e), 65);
        e.undo();
        e.undo();
        assert_eq!(count(&e), 65);
        e.redo();
        assert_eq!(count(&e), 66);
        click(&mut e, 40.0, 0.5, false);
        assert_eq!(count(&e), 66, "a miss");
    }

    #[test]
    fn building_past_the_edge_grows_the_part_and_moves_nothing() {
        let mut e = Editor::new(Vec3::ZERO);
        let ray = (Vec3::new(-20.0, 0.5, 0.5), Vec3::X);
        let near = |e: &Editor| e.figure.cast(ray.0, ray.1).unwrap().1.t;
        assert_eq!(near(&e), 16.0);
        e.click(ray.0, ray.1, false);
        assert_eq!(near(&e), 15.0);
        assert_eq!(e.figure.parts()[0].model.size(), [9, 8, 8]);
        // The other side is where it was
        assert_eq!(e.figure.cast(Vec3::new(20.0, 0.5, 0.5), -Vec3::X).unwrap().1.t, 16.0);
        e.trim();
        assert_eq!(e.figure.parts()[0].model.size(), [9, 8, 1]);
        assert_eq!(near(&e), 15.0);
    }

    #[test]
    fn a_part_always_keeps_a_voxel() {
        let mut e = Editor::new(Vec3::ZERO);
        for x in 0..8 {
            for y in 0..8 {
                click(&mut e, x as f32 - 3.5, y as f32 - 3.5, true);
            }
        }
        assert_eq!(count(&e), 1);
    }
}
