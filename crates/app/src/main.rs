//! The game's window, native and in the browser.

mod app;
mod builder;
mod game;
mod panels;
mod prefs;
mod rig;
mod shell;
mod storage;
mod theme;
mod toasts;
#[cfg(not(target_arch = "wasm32"))]
mod watched;

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,business_game=info")).init();
    #[cfg(target_arch = "wasm32")]
    {
        console_error_panic_hook::set_once();
        let _ = console_log::init_with_level(log::Level::Info);
    }
    shell::run();
}
