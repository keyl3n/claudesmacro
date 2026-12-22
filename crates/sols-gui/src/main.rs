#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)]

//! ClaudesMacro GUI entry point.
//!
//! Startup order matters: DPI awareness first; the elevated helpers (`--hosts`, `--input-access`)
//! exit before the single-instance mutex, logging and the window are created.

mod app;
mod diff;
mod menu;
mod tabs;
mod theme;
mod tutorial;
mod update;
mod widgets;
mod windows;

use std::sync::Arc;

use sols_core::engine::Engine;

/// Tell the user that the macro is already open (a second copy would fight it for the mouse).
#[cfg(windows)]
fn already_running() {
    use ::windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    use ::windows::core::w;
    unsafe {
        MessageBoxW(None, w!("ClaudesMacro is already running."), w!("ClaudesMacro"), MB_OK | MB_ICONINFORMATION);
    }
}

#[cfg(not(windows))]
fn already_running() {
    eprintln!("ClaudesMacro is already running.");
}

fn init_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let dir = sols_core::util::data_subdir("logs");
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("macro")
        .filename_suffix("log")
        .max_log_files(14)
        .build(dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_env_filter(tracing_subscriber::EnvFilter::new("info,reqwest=warn,eframe=warn,egui_glow=warn"))
        .init();
    Some(guard)
}

fn main() {
    sols_core::platform::dpi::set_per_monitor_v2();

    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--hosts" {
        std::process::exit(sols_core::engine::run_hosts_helper(&args[2]));
    }
    if args.len() >= 3 && args[1] == "--input-access" {
        std::process::exit(sols_core::platform::setup::run_input_access_helper(&args[2]));
    }

    let Some(instance) = sols_core::platform::single_instance::acquire("Local\\ClaudesMacro") else {
        already_running();
        return;
    };
    let _log_guard = init_logging();
    std::panic::set_hook(Box::new(|info| {
        tracing::error!("panic: {info}");
    }));

    let engine = match Engine::start() {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("engine failed to start: {e:#}");
            return;
        }
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ClaudesMacro")
            .with_inner_size([1040.0, 720.0])
            .with_min_inner_size([780.0, 500.0])
            .with_drag_and_drop(false)
            // No custom icon (eframe would otherwise show its logo).
            .with_icon(Arc::new(egui::IconData::default())),
        ..Default::default()
    };
    let engine_for_app = engine.clone();
    let result = eframe::run_native(
        "ClaudesMacro",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            engine_for_app.set_repaint(Arc::new(move || ctx.request_repaint()));
            Ok(Box::new(app::App::new(engine_for_app)))
        }),
    );
    if let Err(e) = result {
        tracing::error!("GUI error: {e}");
    }
    engine.shutdown();
    let new_version = engine.shared().restart_with.lock().take();
    if let Some(new_version) = new_version {
        // It refuses to start while this one counts as running.
        drop(instance);
        new_version.restart();
    }
}
