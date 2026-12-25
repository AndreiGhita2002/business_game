//! The two views there are, the world and the model builder. Each is only made
//! when it is first asked for, and waits while the other has the window.

use render::Gpu;
use winit::event::WindowEvent;

use crate::builder::Builder;
use crate::game::Game;
use crate::theme;

pub struct App {
    format: wgpu::TextureFormat,
    game: Option<Game>,
    builder: Option<Builder>,
    building: bool,
}

/// Whether to start in the model builder: `business_game --builder`, or
/// `#builder` after the address in a browser.
fn starts_building() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return std::env::args().skip(1).any(|a| a == "--builder");
    #[cfg(target_arch = "wasm32")]
    return web_sys::window().and_then(|w| w.location().hash().ok()).is_some_and(|h| h == "#builder");
}

impl App {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, context: &egui::Context) -> App {
        theme::apply(context);
        let building = starts_building();
        let mut app = App { format, game: None, builder: None, building };
        app.need(gpu);
        app
    }

    /// Makes the view that is wanted, if this is the first time.
    fn need(&mut self, gpu: &Gpu) {
        if self.building {
            self.builder.get_or_insert_with(|| Builder::new(gpu, self.format));
        } else {
            self.game.get_or_insert_with(|| Game::new(gpu, self.format));
        }
    }

    pub fn window_event(&mut self, event: &WindowEvent, consumed: bool) {
        match (self.building, &mut self.game, &mut self.builder) {
            (true, _, Some(b)) => b.window_event(event, consumed),
            (false, Some(g), _) => g.window_event(event, consumed),
            _ => {}
        }
    }

    pub fn mouse_motion(&mut self, x: f32, y: f32) {
        if let Some(g) = self.game.as_mut().filter(|_| !self.building) {
            g.mouse_motion(x, y);
        }
    }

    pub fn ui(&mut self, gpu: &Gpu, painter: &mut egui_wgpu::Renderer, ui: &mut egui::Ui, size: [u32; 2]) {
        self.need(gpu);
        if self.building {
            let builder = self.builder.as_mut().expect("made above");
            builder.ui(gpu, painter, ui, size);
            if builder.is_leaving() {
                self.building = false;
                let models = builder.saved().clone();
                self.need(gpu);
                self.game.as_mut().expect("made above").come_back(gpu, models);
            }
        } else {
            let game = self.game.as_mut().expect("made above");
            game.ui(gpu, ui, size);
            if game.is_leaving() {
                game.leave();
                self.building = true;
            }
        }
        self.need(gpu);
    }

    pub fn draw(&mut self, gpu: &Gpu, view: &wgpu::TextureView, size: [u32; 2]) {
        match (self.building, &mut self.game, &mut self.builder) {
            (true, _, Some(b)) => b.draw(gpu, view, size),
            (false, Some(g), _) => g.draw(gpu, view, size),
            _ => {}
        }
    }
}
