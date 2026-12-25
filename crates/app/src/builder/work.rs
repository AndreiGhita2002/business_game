//! One model being worked on: what the tools do to it, and undoing that.
//! Knows nothing of windows.

use content::MaterialId;
use glam::{Quat, Vec3};
use voxel::{Figure, FigurePart, MAX_BLOCKS, Module, StructureBlock, VoxelModel};

/// What a click does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Add,
    Remove,
    Paint,
    Pick,
    /// Puts down a structure block
    Block,
    /// Says which voxel of a module goes where the structure block was
    Joint,
}

/// How much of the model it does it to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Voxel,
    /// From where the button goes down to where it is let go
    Box,
    /// Every voxel beside it with the same material and an open side the same way
    Face,
}

/// Shared by every model that is open.
#[derive(Clone, Debug)]
pub struct Tools {
    pub mode: Mode,
    pub shape: Shape,
    pub material: MaterialId,
    /// How many layers a box or a face is
    pub depth: i32,
    /// Do the same on the other side of the part's pivot, along x and along y
    pub mirror: [bool; 2],
    /// The name the next structure block gets
    pub block: String,
}

/// The longest side a part can have.
const LONGEST: i32 = 256;
pub const DEEPEST: i32 = 64;
/// How far from the middle the floor can be built on
const FLOOR_REACH: f32 = 128.0;
/// The most changes that can be undone
const REMEMBERED: usize = 200;

/// Where the mouse points at a part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub part: usize,
    pub voxel: [i32; 3],
    /// The way out through the face that is pointed at
    pub outward: [i32; 3],
}

/// Voxels of a part, both corners included.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub low: [i32; 3],
    pub high: [i32; 3],
}

impl Span {
    fn between(a: [i32; 3], b: [i32; 3]) -> Span {
        Span { low: std::array::from_fn(|i| a[i].min(b[i])), high: std::array::from_fn(|i| a[i].max(b[i])) }
    }

    fn around(self, other: Span) -> Span {
        Span {
            low: std::array::from_fn(|i| self.low[i].min(other.low[i])),
            high: std::array::from_fn(|i| self.high[i].max(other.high[i])),
        }
    }

    /// The same number of voxels past `twice / 2` as this is before it.
    fn mirrored(self, axis: usize, twice: i32) -> Span {
        let mut out = self;
        out.low[axis] = twice - 1 - self.high[axis];
        out.high[axis] = twice - 1 - self.low[axis];
        out
    }
}

/// From the button going down until it is let go. All of it is one change.
struct Stroke {
    /// What the model was. Aiming goes by this, or adding voxels would climb up
    /// the ones just added.
    base: Figure,
    start: Aim,
    mode: Mode,
    done: Vec<Span>,
}

pub struct Work {
    pub figure: Figure,
    /// The part that the fields in the panel are about
    pub part: usize,
    /// The structure block that is, in that part
    pub block: Option<usize>,
    /// The renderer has not seen it like this yet
    pub changed: bool,
    pub unsaved: bool,
    before: Vec<Figure>,
    after: Vec<Figure>,
    stroke: Option<Stroke>,
    /// The field or slider that the last change came from, while it still may
    /// change more
    field: Option<&'static str>,
    /// Something to tell the user
    pub message: Option<String>,
}

pub fn plate() -> VoxelModel {
    let mut m = VoxelModel::new(8, 8, 1);
    m.fill([0; 3], [7, 7, 0], MaterialId(1));
    m
}

impl Work {
    pub fn new(figure: Figure) -> Work {
        Work {
            figure,
            part: 0,
            block: None,
            changed: true,
            unsaved: false,
            before: vec![],
            after: vec![],
            stroke: None,
            field: None,
            message: None,
        }
    }

    /// Something to start from. For a structure block of this name, or to stand
    /// by itself.
    pub fn fresh(block: Option<&str>) -> Work {
        let mut figure = Figure::default();
        figure.module = block.map(Module::new);
        figure.add(FigurePart::new("body", plate(), Vec3::new(4.0, 4.0, 0.0)), None).expect("room for one part");
        Work::unsaved(figure)
    }

    /// One that has no file yet.
    pub fn unsaved(figure: Figure) -> Work {
        Work { unsaved: true, ..Work::new(figure) }
    }

    /// Before every change, so that it can be undone.
    pub fn note(&mut self) {
        self.note_as(self.figure.clone());
    }

    fn note_as(&mut self, was: Figure) {
        self.before.push(was);
        if self.before.len() > REMEMBERED {
            self.before.remove(0);
        }
        self.after.clear();
        self.field = None;
        (self.changed, self.unsaved) = (true, true);
    }

    /// For a slider or a field, which changes a little every frame while it is
    /// dragged. All of that is one change, until [`Self::settle`].
    pub fn change(&mut self, field: &'static str, change: impl FnOnce(&mut Figure)) {
        if self.field != Some(field) {
            self.note();
            self.field = Some(field);
        }
        change(&mut self.figure);
        (self.changed, self.unsaved) = (true, true);
    }

    /// Nothing is held or being typed in any more.
    pub fn settle(&mut self) {
        self.field = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.before.is_empty() && self.stroke.is_none()
    }

    pub fn can_redo(&self) -> bool {
        !self.after.is_empty() && self.stroke.is_none()
    }

    pub fn undo(&mut self) {
        if self.can_undo() {
            let was = self.before.pop().expect("something to undo");
            self.after.push(std::mem::replace(&mut self.figure, was));
            self.went_back();
        }
    }

    pub fn redo(&mut self) {
        if self.can_redo() {
            let next = self.after.pop().expect("something to do again");
            self.before.push(std::mem::replace(&mut self.figure, next));
            self.went_back();
        }
    }

    fn went_back(&mut self) {
        self.field = None;
        (self.changed, self.unsaved) = (true, true);
        self.keep_choice();
    }

    /// What was chosen may be gone.
    fn keep_choice(&mut self) {
        self.part = self.part.min(self.figure.parts().len() - 1);
        self.block = self.block.filter(|b| *b < self.figure.parts()[self.part].blocks.len());
    }

    pub fn chosen_block(&self) -> Option<&StructureBlock> {
        self.figure.parts()[self.part].blocks.get(self.block?)
    }

    /// What a ray from the camera points at: the model, or the floor it stands
    /// on, or nothing.
    pub fn aim(&self, origin: Vec3, direction: Vec3) -> Option<Aim> {
        let figure = self.stroke.as_ref().map_or(&self.figure, |s| &s.base);
        if let Some((part, hit)) = figure.cast(origin, direction) {
            return Some(Aim { part, voxel: hit.voxel, outward: hit.outward });
        }
        if origin.z <= 0.0 || direction.z >= -1e-4 {
            return None;
        }
        let floor = origin - direction * (origin.z / direction.z);
        if floor.truncate().abs().max_element() > FLOOR_REACH {
            return None;
        }
        let part = self.part;
        let (at, turn) = figure.poses(0.0)[part];
        let back = turn.inverse();
        let inside = |p: Vec3| back * (p - at) + figure.parts()[part].pivot;
        let up = back * Vec3::Z;
        let axis = up.abs().max_position();
        let mut outward = [0; 3];
        outward[axis] = up[axis].signum() as i32;
        let over = inside(floor + Vec3::Z * 0.01).floor().as_ivec3().to_array();
        Some(Aim { part, voxel: std::array::from_fn(|a| over[a] - outward[a]), outward })
    }

    /// The structure block a ray goes through before it meets the model.
    fn block_at(&self, origin: Vec3, direction: Vec3) -> Option<(usize, usize)> {
        let solid = self.figure.cast(origin, direction).map_or(f32::INFINITY, |h| h.1.t);
        let mut cube = VoxelModel::new(1, 1, 1);
        cube.set([0; 3], MaterialId(1));
        let hits = self.figure.blocks().filter_map(|(part, i, at, turn)| {
            let back = turn.inverse();
            let hit = cube.cast(back * (origin - at) + 0.5, back * direction)?;
            (hit.t < solid + 1e-3).then_some((hit.t, (part, i)))
        });
        hits.min_by(|a, b| a.0.total_cmp(&b.0)).map(|h| h.1)
    }

    /// The voxels a tool would change, from where the button went down and
    /// along the ray the mouse is on now.
    pub fn spans(&self, tools: &Tools, mode: Mode, start: Aim, origin: Vec3, direction: Vec3) -> Vec<Span> {
        let figure = self.stroke.as_ref().map_or(&self.figure, |s| &s.base);
        let Some(part) = figure.parts().get(start.part) else { return vec![] };
        let axis = (0..3).find(|a| start.outward[*a] != 0).unwrap_or(2);
        let adding = matches!(mode, Mode::Add | Mode::Block);
        // Outwards from the face, or into the model
        let way = if adding { start.outward[axis] } else { -start.outward[axis] };
        let layers = |low: [i32; 3], high: [i32; 3]| {
            let (mut a, mut b) = (low, high);
            if adding {
                a[axis] += start.outward[axis];
                b[axis] = a[axis];
            }
            b[axis] += way * (tools.depth.clamp(1, DEEPEST) - 1);
            Span::between(a, b)
        };
        let shape = if matches!(mode, Mode::Add | Mode::Remove | Mode::Paint) { tools.shape } else { Shape::Voxel };
        let mut spans = match shape {
            Shape::Voxel => {
                let step = if adding { start.outward } else { [0; 3] };
                let at = std::array::from_fn(|a| start.voxel[a] + step[a]);
                vec![Span::between(at, at)]
            }
            Shape::Box => {
                let (at, turn) = figure.poses(0.0)[start.part];
                let back = turn.inverse();
                let (o, d) = (back * (origin - at) + part.pivot, back * direction);
                let face = (start.voxel[axis] + (start.outward[axis] > 0) as i32) as f32;
                let t = (face - o[axis]) / d[axis];
                let mut end = start.voxel;
                if t.is_finite() && t > 0.0 {
                    let p = (o + d * t).floor();
                    for a in (0..3).filter(|a| *a != axis) {
                        // No longer than a part can be, and as an integer sound
                        let most = (LONGEST - 1) as f32;
                        end[a] = start.voxel[a] + (p[a] - start.voxel[a] as f32).clamp(-most, most) as i32;
                    }
                }
                vec![layers(start.voxel, end)]
            }
            Shape::Face => face_of(&part.model, start, axis).into_iter().map(|v| layers(v, v)).collect(),
        };
        if mode != Mode::Block {
            for a in (0..2).filter(|a| tools.mirror[*a]) {
                let twice = (part.pivot[a] * 2.0).round() as i32;
                let others: Vec<Span> = spans.iter().map(|s| s.mirrored(a, twice)).collect();
                spans.extend(others);
            }
        }
        spans
    }

    /// The button goes down. `mode` may differ from the tools' own while a key
    /// is held.
    pub fn press(&mut self, tools: &mut Tools, mode: Mode, origin: Vec3, direction: Vec3) {
        self.release();
        if let Some((part, block)) = self.block_at(origin, direction) {
            (self.part, self.block) = (part, Some(block));
            if mode == Mode::Remove {
                self.remove_block();
            }
            return;
        }
        let Some(start) = self.aim(origin, direction) else { return };
        self.part = start.part;
        self.block = None;
        let model = &self.figure.parts()[start.part].model;
        match mode {
            Mode::Pick => {
                let found = model.get(start.voxel);
                if !found.is_air() {
                    (tools.material, tools.mode) = (found, Mode::Paint);
                }
            }
            Mode::Block => {
                let at = std::array::from_fn(|a| start.voxel[a] + start.outward[a]);
                self.add_block(&tools.block, at);
            }
            Mode::Joint => self.put_joint(start),
            Mode::Add | Mode::Remove | Mode::Paint => {
                self.stroke = Some(Stroke { base: self.figure.clone(), start, mode, done: vec![] });
                self.drag(tools, origin, direction);
            }
        }
    }

    /// The mouse has moved with the button down.
    pub fn drag(&mut self, tools: &Tools, origin: Vec3, direction: Vec3) {
        let Some(stroke) = &self.stroke else { return };
        let (start, mode) = (stroke.start, stroke.mode);
        let spans = match tools.shape {
            Shape::Voxel => {
                let Some(aim) = self.aim(origin, direction).filter(|a| a.part == start.part) else { return };
                self.spans(tools, mode, aim, origin, direction)
            }
            _ => self.spans(tools, mode, start, origin, direction),
        };
        let stroke = self.stroke.as_mut().expect("looked at above");
        if tools.shape == Shape::Voxel {
            // Whatever the mouse went over stays
            let new: Vec<Span> = spans.into_iter().filter(|s| !stroke.done.contains(s)).collect();
            if new.is_empty() {
                return;
            }
            stroke.done.extend(new);
        } else if spans == stroke.done {
            return;
        } else {
            stroke.done = spans;
        }
        let mut figure = stroke.base.clone();
        let part = figure.part_mut(start.part).expect("the part that was aimed at");
        match apply(part, mode, tools.material, &stroke.done) {
            Ok(()) => {
                self.figure = figure;
                self.changed = true;
            }
            Err(why) => self.message = Some(why),
        }
    }

    /// The button is let go.
    pub fn release(&mut self) {
        if let Some(stroke) = self.stroke.take()
            && stroke.base != self.figure
        {
            self.note_as(stroke.base);
        }
    }

    pub fn is_drawing(&self) -> bool {
        self.stroke.is_some()
    }

    fn add_block(&mut self, name: &str, at: [i32; 3]) {
        let blocks = &self.figure.parts()[self.part].blocks;
        if name.is_empty() {
            self.message = Some("Give the structure block a name first.".into());
            return;
        }
        if blocks.len() >= MAX_BLOCKS {
            self.message = Some(format!("A part has at most {MAX_BLOCKS} structure blocks."));
            return;
        }
        self.block = Some(blocks.len());
        self.note();
        let block = StructureBlock { name: name.into(), at, turn: 0, nothing: 0 };
        self.figure.part_mut(self.part).expect("the chosen part").blocks.push(block);
    }

    pub fn remove_block(&mut self) {
        if let Some(b) = self.block.take()
            && b < self.figure.parts()[self.part].blocks.len()
        {
            self.note();
            self.figure.part_mut(self.part).expect("the chosen part").blocks.remove(b);
        }
    }

    fn put_joint(&mut self, aim: Aim) {
        if self.figure.module.is_none() {
            self.message = Some("Say which structure block this goes in place of first.".into());
            return;
        }
        let (at, turn) = self.figure.poses(0.0)[aim.part];
        let middle = Vec3::from(aim.voxel.map(|v| v as f32 + 0.5));
        let joint = at + turn * (middle - self.figure.parts()[aim.part].pivot);
        self.note();
        if let Some(m) = &mut self.figure.module {
            // Off the turns' rounding, where it is on a voxel anyway
            m.joint = joint.to_array().map(|v| (v * 1000.0).round() / 1000.0);
        }
    }

    pub fn add_part(&mut self) {
        let mut part = FigurePart::new("part", plate(), Vec3::new(4.0, 4.0, 0.0));
        let on = &self.figure.parts()[self.part];
        part.at = Vec3::new(0.0, 0.0, on.model.size()[2] as f32 - on.pivot.z);
        let was = self.figure.clone();
        match self.figure.add(part, Some(self.part)) {
            Ok(i) => {
                (self.part, self.block) = (i, None);
                self.note_as(was);
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Something has to be left.
    pub fn can_remove_part(&self) -> bool {
        !(0..self.figure.parts().len()).all(|i| self.figure.hangs_on(i, self.part))
    }

    pub fn remove_part(&mut self) {
        if self.can_remove_part() {
            self.note();
            self.figure.remove(self.part);
            (self.part, self.block) = (0, None);
        }
    }

    pub fn hang(&mut self, on: Option<usize>) {
        let was = self.figure.clone();
        match self.figure.hang(self.part, on) {
            Ok(i) => {
                self.part = i;
                self.note_as(was);
            }
            Err(e) => self.message = Some(e.to_string()),
        }
    }

    /// Makes the part's box as small as its voxels allow.
    pub fn trim(&mut self) {
        let model = &self.figure.parts()[self.part].model;
        let solid = model.positions().filter(|p| !model.get(*p).is_air()).map(|p| Span::between(p, p));
        let Some(all) = solid.reduce(Span::around) else { return };
        if all.low == [0; 3] && all.high == model.size().map(|s| s - 1) {
            return;
        }
        self.note();
        let size = std::array::from_fn(|a| all.high[a] - all.low[a] + 1);
        self.figure.part_mut(self.part).expect("the chosen part").rebox(size, all.low.map(|v| -v));
    }

    /// A quarter turn to the left of the whole model about its origin.
    pub fn turn(&mut self) {
        self.note();
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        for i in 0..self.figure.parts().len() {
            let part = self.figure.part_mut(i).expect("counted above");
            if part.parent().is_none() {
                // Exact numbers rather than nearly so, as they go in a file
                part.at = (quarter * part.at * 1000.0).round() / 1000.0;
                part.turn = (quarter * part.turn).normalize();
            }
        }
        if let Some(m) = &mut self.figure.module {
            m.joint = [-m.joint[1], m.joint[0], m.joint[2]];
        }
    }
}

/// The voxels joined to this one along its face, of the same material and with
/// nothing in front of them.
fn face_of(model: &VoxelModel, aim: Aim, axis: usize) -> Vec<[i32; 3]> {
    let material = model.get(aim.voxel);
    if material.is_air() {
        return vec![];
    }
    let open =
        |p: [i32; 3]| model.get(p) == material && model.get(std::array::from_fn(|a| p[a] + aim.outward[a])).is_air();
    let mut found = std::collections::BTreeSet::from([aim.voxel]);
    let mut left = vec![aim.voxel];
    while let Some(p) = left.pop() {
        for a in (0..3).filter(|a| *a != axis) {
            for step in [-1, 1] {
                let mut next = p;
                next[a] += step;
                if open(next) && found.insert(next) {
                    left.push(next);
                }
            }
        }
    }
    found.into_iter().collect()
}

/// Makes the box bigger if it has to be.
fn apply(part: &mut FigurePart, mode: Mode, material: MaterialId, spans: &[Span]) -> Result<(), String> {
    let mut by = [0; 3];
    if mode == Mode::Add {
        let Some(all) = spans.iter().copied().reduce(Span::around) else { return Ok(()) };
        let size = part.model.size();
        by = all.low.map(|v| (-v).max(0));
        let grown: [i32; 3] = std::array::from_fn(|a| (size[a] + by[a]).max(all.high[a] + by[a] + 1));
        if grown.iter().any(|s| *s > LONGEST) {
            return Err(format!("A part is at most {LONGEST} voxels along each side."));
        }
        if grown != size {
            part.rebox(grown, by);
        }
    }
    let size = part.model.size();
    for s in spans {
        // Nothing is outside the box, however big the span
        let low: [i32; 3] = std::array::from_fn(|a| (s.low[a] + by[a]).max(0));
        let high: [i32; 3] = std::array::from_fn(|a| (s.high[a] + by[a]).min(size[a] - 1));
        for z in low[2]..=high[2] {
            for y in low[1]..=high[1] {
                for x in low[0]..=high[0] {
                    let air = part.model.get([x, y, z]).is_air();
                    match mode {
                        Mode::Add if air => part.model.set([x, y, z], material),
                        Mode::Paint if !air => part.model.set([x, y, z], material),
                        Mode::Remove => part.model.set([x, y, z], MaterialId::AIR),
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools(mode: Mode, shape: Shape) -> Tools {
        Tools { mode, shape, material: MaterialId(2), depth: 1, mirror: [false; 2], block: "roof".into() }
    }

    /// Straight down onto a place on the floor.
    fn down(x: f32, y: f32) -> (Vec3, Vec3) {
        (Vec3::new(x, y, 50.0), -Vec3::Z)
    }

    fn stroke(w: &mut Work, t: &mut Tools, from: (f32, f32), to: (f32, f32)) {
        let ((o, d), (o2, d2)) = (down(from.0, from.1), down(to.0, to.1));
        w.press(t, t.mode, o, d);
        w.drag(t, o2, d2);
        w.release();
    }

    fn click(w: &mut Work, t: &mut Tools, x: f32, y: f32) {
        stroke(w, t, (x, y), (x, y));
    }

    fn count(w: &Work) -> usize {
        w.figure.parts().iter().map(|p| p.model.volume()).sum()
    }

    fn top(w: &Work, x: f32, y: f32) -> f32 {
        let (o, d) = down(x, y);
        w.figure.cast(o, d).map_or(0.0, |h| 50.0 - h.1.t)
    }

    #[test]
    fn voxels_are_added_removed_and_undone() {
        let (mut w, mut add) = (Work::fresh(None), tools(Mode::Add, Shape::Voxel));
        click(&mut w, &mut add, 0.5, 0.5);
        click(&mut w, &mut add, 0.5, 0.5);
        assert_eq!((count(&w), top(&w, 0.5, 0.5)), (66, 3.0));
        click(&mut w, &mut tools(Mode::Remove, Shape::Voxel), 0.5, 0.5);
        assert_eq!(count(&w), 65);
        w.undo();
        w.undo();
        assert_eq!(count(&w), 65);
        w.redo();
        assert_eq!(count(&w), 66);
        click(&mut w, &mut add, 500.0, 0.5);
        assert_eq!(count(&w), 66, "a miss");
        assert!(w.can_redo(), "a miss is no change");
    }

    #[test]
    fn dragging_lays_one_layer_and_is_one_change() {
        let (mut w, mut add) = (Work::fresh(None), tools(Mode::Add, Shape::Voxel));
        let (o, d) = down(-3.5, 0.5);
        w.press(&mut add, Mode::Add, o, d);
        for x in -3..4 {
            for _ in 0..3 {
                let (o, d) = down(x as f32 + 0.5, 0.5);
                w.drag(&add, o, d);
            }
        }
        w.release();
        assert_eq!((count(&w), top(&w, 0.5, 0.5)), (72, 2.0));
        w.undo();
        assert_eq!(count(&w), 64);
        assert!(!w.can_undo());
    }

    #[test]
    fn building_past_the_edge_moves_nothing() {
        let (mut w, mut add) = (Work::fresh(None), tools(Mode::Add, Shape::Voxel));
        click(&mut w, &mut tools(Mode::Block, Shape::Voxel), 3.5, 3.5);
        let before = w.figure.blocks().next().unwrap().2;
        // On the floor beside it
        click(&mut w, &mut add, -9.5, 0.5);
        assert_eq!((count(&w), top(&w, -9.5, 0.5), top(&w, 0.5, 0.5)), (65, 1.0, 1.0));
        assert_eq!(top(&w, -8.5, 0.5), 0.0);
        assert_eq!(w.figure.blocks().next().unwrap().2, before);
        click(&mut w, &mut tools(Mode::Remove, Shape::Voxel), -9.5, 0.5);
        w.trim();
        assert_eq!(w.figure.parts()[0].model.size(), [8, 8, 1]);
        assert_eq!((top(&w, -3.5, -3.5), w.figure.blocks().next().unwrap().2), (1.0, before));
    }

    #[test]
    fn a_box_goes_from_corner_to_corner() {
        let mut w = Work::fresh(None);
        let mut add = Tools { depth: 5, ..tools(Mode::Add, Shape::Box) };
        stroke(&mut w, &mut add, (3.5, -3.5), (-3.5, -2.5));
        assert_eq!((count(&w), top(&w, 0.5, -3.5), top(&w, 0.5, -1.5)), (64 + 16 * 5, 6.0, 1.0));
        // Into the model when it takes away, and past the edge there is nothing
        let mut remove = Tools { depth: 3, ..tools(Mode::Remove, Shape::Box) };
        stroke(&mut w, &mut remove, (0.5, -3.5), (20.5, -2.5));
        assert_eq!((top(&w, 0.5, -3.5), top(&w, -0.5, -3.5)), (3.0, 6.0));
        w.undo();
        w.undo();
        assert_eq!(count(&w), 64);
    }

    #[test]
    fn a_box_too_long_for_a_part_is_refused() {
        let mut w = Work::fresh(None);
        w.figure.part_mut(0).unwrap().rebox([200, 8, 1], [0; 3]);
        stroke(&mut w, &mut tools(Mode::Add, Shape::Box), (-60.5, 0.5), (100.5, 0.5));
        assert!(w.message.is_some());
        assert_eq!(count(&w), 64);
    }

    #[test]
    fn a_face_is_what_is_joined_and_alike() {
        let (mut w, mut add) = (Work::fresh(None), tools(Mode::Add, Shape::Face));
        stroke(&mut w, &mut tools(Mode::Paint, Shape::Box), (-3.5, -3.5), (-0.5, 3.5));
        add.depth = 4;
        click(&mut w, &mut add, -2.5, 0.5);
        assert_eq!((top(&w, -0.5, 0.5), top(&w, 0.5, 0.5)), (5.0, 1.0));
        assert_eq!(count(&w), 64 + 32 * 4);
    }

    #[test]
    fn mirrored_about_the_pivot() {
        let mut w = Work::fresh(None);
        let mut add = Tools { mirror: [true, true], ..tools(Mode::Add, Shape::Voxel) };
        click(&mut w, &mut add, 2.5, 1.5);
        for (x, y) in [(2.5, 1.5), (-2.5, 1.5), (2.5, -1.5), (-2.5, -1.5)] {
            assert_eq!(top(&w, x, y), 2.0);
        }
        // Past the edge as well, where the box grows on both sides
        click(&mut w, &mut add, 9.5, 1.5);
        assert!(top(&w, 9.5, -1.5) == 1.0 && top(&w, -9.5, 1.5) == 1.0);
        assert_eq!(count(&w), 64 + 8);
    }

    #[test]
    fn everything_can_go_and_the_floor_is_still_there() {
        let mut w = Work::fresh(None);
        click(&mut w, &mut tools(Mode::Remove, Shape::Face), 0.5, 0.5);
        assert_eq!(count(&w), 0);
        click(&mut w, &mut tools(Mode::Add, Shape::Voxel), 1.5, -2.5);
        assert_eq!((count(&w), top(&w, 1.5, -2.5)), (1, 1.0));
    }

    #[test]
    fn structure_blocks_are_put_down_chosen_and_removed() {
        let (mut w, mut block) = (Work::fresh(None), tools(Mode::Block, Shape::Voxel));
        click(&mut w, &mut block, 0.5, 0.5);
        assert_eq!(w.chosen_block().unwrap().at, [4, 4, 1]);
        click(&mut w, &mut block, 2.5, 0.5);
        assert_eq!(w.block, Some(1));
        // On one that is there it is chosen, whatever the tool
        click(&mut w, &mut tools(Mode::Add, Shape::Voxel), 0.5, 0.5);
        assert_eq!((w.block, count(&w)), (Some(0), 64));
        click(&mut w, &mut tools(Mode::Remove, Shape::Voxel), 0.5, 0.5);
        assert_eq!((w.block, w.figure.parts()[0].blocks.len(), count(&w)), (None, 1, 64));
        block.block.clear();
        click(&mut w, &mut block, -2.5, 0.5);
        assert!(w.message.is_some() && w.figure.parts()[0].blocks.len() == 1);
    }

    #[test]
    fn a_joint_is_the_middle_of_the_voxel() {
        let mut joint = tools(Mode::Joint, Shape::Voxel);
        let mut w = Work::fresh(None);
        click(&mut w, &mut joint, 1.5, 2.5);
        assert!(w.message.is_some());
        let mut w = Work::fresh(Some("roof"));
        click(&mut w, &mut joint, 1.5, 2.5);
        assert_eq!(w.figure.module.as_ref().unwrap().joint, [1.5, 2.5, 0.5]);
        w.turn();
        assert_eq!(w.figure.module.as_ref().unwrap().joint, [-2.5, 1.5, 0.5]);
    }

    #[test]
    fn a_dragged_slider_is_one_change() {
        let mut w = Work::fresh(None);
        for size in [0.9, 0.8, 0.7] {
            w.change("size", |f| f.voxel_size = size);
        }
        w.settle();
        w.change("size", |f| f.voxel_size = 0.5);
        w.undo();
        assert_eq!(w.figure.voxel_size, 0.7);
        w.undo();
        assert_eq!(w.figure.voxel_size, 1.0);
    }
}
