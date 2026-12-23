//! MaterialCraft on Android (arm64-v8a): the real node-based 3D procedural material designer
//! and egui/wgpu interface running on winit's NativeActivity backend.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use craft_automation::control::ControlChannel;
use craft_automation::server;
use craft_ui::runtime::windows::WindowHost;
use materialcraft_ui_egui::MaterialCraftApp;

/// Default loopback port for MaterialCraft AI Control Server.
/// (VectorCraft = 7979, PhotoCraft = 7980, LightCraft = 7981, FilmCraft = 7982,
///  WordCraft = 7983, PdfCraft = 7984, EffectCraft = 7985, SoundCraft = 7986,
///  TextureCraft = 7987, MaterialCraft = 7988.)
pub const CONTROL_PORT: u16 = 7988;

/// Static loopback-only 64-hex token for local AntiGem MCP authentication on 127.0.0.1.
const CONTROL_TOKEN: &str = "6d6174657269616c63726166742d616e64726f69642d6c6f63616c2d37393838";

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

struct FileLogger {
    sink: Mutex<Option<std::fs::File>>,
}

impl log::Log for FileLogger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        if let Ok(mut guard) = self.sink.lock()
            && let Some(f) = guard.as_mut()
        {
            use std::io::Write;
            let _ = writeln!(f, "[{}] {} {}", record.level(), record.target(), record.args());
        }
    }
    fn flush(&self) {
        if let Ok(mut guard) = self.sink.lock()
            && let Some(f) = guard.as_mut()
        {
            use std::io::Write;
            let _ = f.flush();
        }
    }
}

static LOGGER: OnceLock<FileLogger> = OnceLock::new();

fn init_logging(dir: &Path) {
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("materialcraft.log"))
    else {
        return;
    };
    let logger = LOGGER.get_or_init(|| FileLogger { sink: Mutex::new(None) });
    if let Ok(mut guard) = logger.sink.lock() {
        *guard = Some(file);
    }
    if log::set_logger(logger).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let data_dir = app.internal_data_path().unwrap_or_else(|| PathBuf::from("."));
    let _ = std::fs::create_dir_all(&data_dir);
    let _ = DATA_DIR.set(data_dir.clone());
    unsafe { std::env::set_var("HOME", &data_dir) };
    if let Some(ext) = app.external_data_path() {
        let _ = std::fs::create_dir_all(&ext);
    }
    init_logging(&data_dir);
    log::info!("MaterialCraft {} starting on Android; data dir {}", env!("CARGO_PKG_VERSION"), data_dir.display());

    let mut options = eframe::NativeOptions::default();
    options.android_app = Some(app);

    let result = eframe::run_native(
        "MaterialCraft",
        options,
        Box::new(|cc| {
            let session = materialcraft_engine::new_session();
            let mut app = MaterialCraftApp::new(cc, session, Default::default());
            app.build_version = env!("CARGO_PKG_VERSION").to_owned();
            app.set_startup_update_check(false);

            match TcpListener::bind(("127.0.0.1", CONTROL_PORT)) {
                Ok(listener) => {
                    match server::serve(listener, CONTROL_TOKEN.to_string(), WindowHost::of(&cc.egui_ctx)) {
                        Ok((requests, listening)) => {
                            log::info!("AI Control Server ready on {}", listening.addr);
                            app.control = Some(ControlChannel::new(requests));
                            app.control_listener = Some(listening);
                        }
                        Err(e) => log::error!("control server failed: {e}"),
                    }
                }
                Err(e) => log::error!("control server failed to bind 127.0.0.1:{CONTROL_PORT}: {e}"),
            }

            if let Some(rs) = &cc.wgpu_render_state {
                log::info!("wgpu adapter: {:?}", rs.adapter.get_info());
            } else {
                log::warn!("no wgpu render state");
            }
            Ok(Box::new(app))
        }),
    );

    match result {
        Ok(()) => log::info!("MaterialCraft exited normally"),
        Err(e) => log::error!("MaterialCraft stopped: {e}"),
    }
}
