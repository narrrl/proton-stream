//! `proton-stream` — the desktop application.
//!
//! Everything is in the library beside this file; what is here is the process:
//! logging, the tokio runtime, the window, and the app inside it. See
//! [`pstr_app`] for how the three threads divide the work.

// A GUI binary linked against the Windows *console* subsystem gets a console
// allocated for it, so launching from the Start menu flashes up a cmd window
// that lives as long as the app. Only release builds are switched: with the
// windows subsystem there is no stdout for `tracing_subscriber` to write to, and
// a developer running `cargo run` on Windows wants the log more than the tidy
// window. `pstr-cli` stays on the console subsystem, which is correct for it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use anyhow::Context;
use pstr_core::config::AppDirs;

// Laptops with an Intel or AMD iGPU beside a discrete GPU (NVIDIA Optimus, AMD
// PowerXpress) start every program on the iGPU unless the exe exports these.
// The window's GL context, and so every video frame, then lands on the iGPU,
// and the discrete GPU's decoder is either idle or copies each frame across:
// 4K HEVC 10-bit stuttered on an RTX 3050 laptop. The drivers read the
// exports, not the values' use, so they only have to exist; build.rs passes
// a .def file that exports them. Windows only, and nothing else reads them.
#[cfg(windows)]
#[used]
#[unsafe(no_mangle)]
pub static NvOptimusEnablement: u32 = 1;
#[cfg(windows)]
#[used]
#[unsafe(no_mangle)]
pub static AmdPowerXpressRequestHighPerformance: u32 = 1;

fn main() -> anyhow::Result<()> {
    // Before anything else: a verification window is a child process of the
    // app, and must not claim the single instance or open a library.
    if let Some(code) = pstr_app::verify::run_if_requested() {
        std::process::exit(code);
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "pstr_app=info,pstr_core=info,pstr_stream=info".into()),
        )
        .init();

    let runtime = std::sync::Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            // A crawl's future nests the SDK's, and a debug build lays each
            // out unoptimised, several times its release size: polled on
            // tokio's default 2 MiB worker stack, `crawl_stale` overflowed
            // it and aborted the process. A larger stack costs address
            // space, not memory, until it is used.
            .thread_stack_size(WORKER_STACK)
            .build()
            .context("build the tokio runtime")?,
    );
    let dirs = AppDirs::ensure().context("resolve app directories")?;

    // Before the window: a second launch hands its request to the first and
    // never opens one.
    let request = pstr_app::instance::Request::from_args(std::env::args().skip(1));
    let instance = match pstr_app::instance::claim(&runtime, &dirs, &request) {
        pstr_app::instance::Claim::First(listener) => listener,
        pstr_app::instance::Claim::Handed => {
            tracing::info!("handed over to the window already open");
            return Ok(());
        }
    };

    let window = pstr_app::window::WindowState::load(&dirs.window_file());
    let mut viewport = egui::ViewportBuilder::default();
    // X11 and Windows take the icon from the window. Wayland ignores this and
    // looks the app id up in the installed desktop entry instead.
    match eframe::icon_data::from_png_bytes(pstr_app::ICON) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(error) => tracing::debug!("window icon: {error}"),
    }
    let mut options = eframe::NativeOptions {
        viewport: viewport
            .with_title(pstr_app::BIN)
            .with_inner_size(window.map_or([1180.0, 780.0], |state| [state.width, state.height]))
            .with_maximized(window.is_some_and(|state| state.maximized))
            .with_min_inner_size([720.0, 480.0])
            .with_app_id(pstr_app::APP_ID),
        ..Default::default()
    };
    // Off on Wayland, where a swap on a window nobody is looking at never
    // returns and the compositor decides the app has hung. `pstr_app::pacing`
    // has the whole of it, and caps the frame rate in vsync's place.
    options.glow_options.vsync = pstr_app::pacing::vsync();

    eframe::run_native(
        pstr_app::BIN,
        options,
        Box::new(move |cc| {
            pstr_app::app::App::new(cc, runtime, dirs, instance, request)
                .map(|app| Box::new(app) as Box<dyn eframe::App>)
                .map_err(|error| error.into())
        }),
    )
    // `eframe::Error` is not `Send + Sync`, which `anyhow` wants of a source.
    .map_err(|error| anyhow::anyhow!("run the window: {error}"))
}

/// Each tokio worker thread's stack: 8 MiB, the size of the main thread's.
const WORKER_STACK: usize = 8 * 1024 * 1024;
