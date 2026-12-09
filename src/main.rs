// Sem janela de console no build release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod config;
mod launcher;
mod render;
mod window;

fn main() {
    if window::already_running() {
        return;
    }
    let config = config::Config::load();
    window::run(app::App::new(config));
}
