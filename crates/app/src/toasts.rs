use egui::{Align2, Color32, RichText};
use web_time::Instant;

/// Short messages at the top of the window that go away by themselves.
#[derive(Default)]
pub struct Toasts(Vec<(String, Color32, Instant)>);

impl Toasts {
    pub fn tell(&mut self, text: impl Into<String>, colour: Color32) {
        self.0.push((text.into(), colour, Instant::now()));
        if self.0.len() > 5 {
            self.0.remove(0);
        }
    }

    pub fn show(&mut self, context: &egui::Context) {
        self.0.retain(|m| m.2.elapsed().as_secs_f32() < 5.0);
        if self.0.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("messages")).anchor(Align2::CENTER_TOP, [0.0, 56.0]).show(context, |ui| {
            for (text, colour, _) in &self.0 {
                egui::Frame::window(ui.style()).show(ui, |ui| ui.label(RichText::new(text).color(*colour)));
            }
        });
    }
}
