// Sem janela de console no build release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod config;
mod launcher;
mod render;
mod tray;
mod window;

fn main() {
    if window::already_running() {
        return;
    }
    let (config, warning) = match config::Config::read() {
        config::Loaded::Ok(cfg) => {
            // Regrava ao abrir para o arquivo trazer a ajuda (`_ajuda`) da versão atual.
            cfg.save();
            (cfg, None)
        }
        config::Loaded::Missing => (config::Config::default(), None),
        config::Loaded::Invalid { backup } => {
            (config::Config::default(), Some(config::invalid_message(backup.as_deref(), false)))
        }
    };
    window::run(app::App::new(config), warning);
}
