//! The window, the GPU surface and the event loop. Knows nothing about the
//! game beyond the handful of calls it makes on [`App`].

use std::sync::Arc;

use render::Gpu;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::app::App;

struct Ready {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
}

/// Sent to the event loop when the GPU is up. On the web that happens some
/// time after the window exists, as the browser answers asynchronously.
enum Wake {
    Ready(Box<Ready>),
    Failed(String),
}

struct Shell {
    proxy: EventLoopProxy<Wake>,
    window: Option<Arc<Window>>,
    running: Option<Running>,
}

struct Running {
    ready: Ready,
    egui: egui_winit::State,
    painter: egui_wgpu::Renderer,
    app: App,
}

pub fn run() {
    let event_loop = EventLoop::with_user_event().build().expect("an event loop");
    let proxy = event_loop.create_proxy();
    let shell = Shell { proxy, window: None, running: None };
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut shell = shell;
        event_loop.run_app(&mut shell).expect("the event loop to run");
    }
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        event_loop.spawn_app(shell);
    }
}

async fn start(window: Arc<Window>) -> Result<Ready, String> {
    let instance = Gpu::instance();
    let surface = instance
        .create_surface(window.clone())
        .map_err(|e| format!("This browser or system cannot draw the game ({e})."))?;
    let (adapter, gpu) = Gpu::request(&instance, Some(&surface)).await?;
    let size = window.inner_size();
    let mut config = surface
        .get_default_config(&adapter, size.width.max(1), size.height.max(1))
        .ok_or("The GPU cannot draw to this window.")?;
    // The game encodes its own output, and egui prefers it too, so the surface
    // must not convert to sRGB a second time.
    config.format = config.format.remove_srgb_suffix();
    config.present_mode = wgpu::PresentMode::AutoVsync;
    surface.configure(&gpu.device, &config);
    log::info!("drawing with {}", gpu.adapter_name);
    Ok(Ready { window, surface, config, gpu })
}

#[cfg(target_arch = "wasm32")]
fn canvas() -> web_sys::HtmlCanvasElement {
    use wasm_bindgen::JsCast;
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("game"))
        .and_then(|e| e.dyn_into().ok())
        .expect("the page to have a canvas called game")
}

/// The line of text over the page. Empty hides it.
#[cfg(target_arch = "wasm32")]
fn page_message(text: &str) {
    if let Some(e) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("message")) {
        e.set_text_content(Some(text));
        if text.is_empty() {
            e.remove();
        }
    }
}

impl ApplicationHandler<Wake> for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let attributes = Window::default_attributes()
            .with_title("Business Game")
            .with_inner_size(winit::dpi::LogicalSize::new(1600.0, 900.0));
        #[cfg(target_arch = "wasm32")]
        let attributes = {
            use winit::platform::web::WindowAttributesExtWebSys;
            Window::default_attributes().with_canvas(Some(canvas()))
        };
        let window = Arc::new(event_loop.create_window(attributes).expect("a window"));
        self.window = Some(window.clone());

        let proxy = self.proxy.clone();
        let task = async move {
            let wake = match start(window).await {
                Ok(ready) => Wake::Ready(Box::new(ready)),
                Err(e) => Wake::Failed(e),
            };
            let _ = proxy.send_event(wake);
        };
        #[cfg(not(target_arch = "wasm32"))]
        pollster::block_on(task);
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(task);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Ready(ready) => {
                #[cfg(target_arch = "wasm32")]
                page_message("");
                let context = egui::Context::default();
                let max_side = ready.gpu.device.limits().max_texture_dimension_2d as usize;
                let egui = egui_winit::State::new(
                    context,
                    egui::ViewportId::ROOT,
                    &ready.window,
                    Some(ready.window.scale_factor() as f32),
                    None,
                    Some(max_side),
                );
                let painter = egui_wgpu::Renderer::new(
                    &ready.gpu.device,
                    ready.config.format,
                    egui_wgpu::RendererOptions::default(),
                );
                let app = App::new(&ready.gpu, ready.config.format, egui.egui_ctx());
                ready.window.request_redraw();
                self.running = Some(Running { ready: *ready, egui, painter, app });
            }
            Wake::Failed(message) => {
                log::error!("{message}");
                #[cfg(target_arch = "wasm32")]
                page_message(&format!("{message} The game needs a browser with WebGPU."));
                #[cfg(not(target_arch = "wasm32"))]
                event_loop.exit();
                #[cfg(target_arch = "wasm32")]
                let _ = event_loop;
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(running) = &mut self.running else { return };
        let response = running.egui.on_window_event(&running.ready.window, &event);
        match &event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => running.ready.resize(size.width, size.height),
            WindowEvent::RedrawRequested => {
                running.frame();
                running.ready.window.request_redraw();
            }
            _ => running.app.window_event(&event, response.consumed),
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let (Some(running), DeviceEvent::MouseMotion { delta }) = (&mut self.running, event) {
            running.app.mouse_motion(delta.0 as f32, delta.1 as f32);
        }
    }
}

impl Ready {
    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        let limit = self.gpu.device.limits().max_texture_dimension_2d;
        self.config.width = width.min(limit);
        self.config.height = height.min(limit);
        self.surface.configure(&self.gpu.device, &self.config);
    }
}

impl Running {
    fn frame(&mut self) {
        use wgpu::CurrentSurfaceTexture as Current;
        let ready = &mut self.ready;
        let texture = match ready.surface.get_current_texture() {
            Current::Success(t) | Current::Suboptimal(t) => t,
            Current::Outdated | Current::Lost => {
                ready.surface.configure(&ready.gpu.device, &ready.config);
                return;
            }
            Current::Timeout | Current::Occluded | Current::Validation => return,
        };
        let view = texture.texture.create_view(&Default::default());
        let size = [ready.config.width, ready.config.height];

        let input = self.egui.take_egui_input(&ready.window);
        let context = self.egui.egui_ctx().clone();
        let mut output = context.run_ui(input, |ui| self.app.ui(&ready.gpu, &mut self.painter, ui, size));
        self.egui.handle_platform_output(&ready.window, output.platform_output);
        let paint_jobs = context.tessellate(output.shapes, output.pixels_per_point);

        self.app.draw(&ready.gpu, &view, size);

        let gpu = &ready.gpu;
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                self.painter.update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: output.pixels_per_point };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let mut commands = self.painter.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &paint_jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            self.painter.render(&mut pass, &paint_jobs, &screen);
        }
        commands.push(encoder.finish());
        gpu.queue.submit(commands);
        for id in &output.textures_delta.free {
            self.painter.free_texture(id);
        }
        // egui wants to be told that they were dealt with
        output.textures_delta.clear();
        ready.window.pre_present_notify();
        gpu.queue.present(texture);
    }
}
