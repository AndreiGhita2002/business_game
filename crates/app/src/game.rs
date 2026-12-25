//! The game as the window sees it.

use render::Gpu;
use winit::event::WindowEvent;

pub struct Game;

impl Game {
    pub fn new(_: &Gpu, _: wgpu::TextureFormat, _: &egui::Context) -> Game {
        Game
    }

    pub fn window_event(&mut self, _: &WindowEvent, _consumed: bool) {}

    pub fn mouse_motion(&mut self, _: f32, _: f32) {}

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        egui::Window::new("Business Game").show(ui.ctx(), |ui| ui.label("Hello from Rust"));
    }

    pub fn draw(&mut self, gpu: &Gpu, view: &wgpu::TextureView, _: [u32; 2]) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.56, g: 0.7, b: 0.8, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        gpu.queue.submit([encoder.finish()]);
    }
}
