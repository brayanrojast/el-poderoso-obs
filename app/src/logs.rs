//! Logs en ~/Library/Logs/el-poderoso-obs/app.log (macOS) o
//! %LOCALAPPDATA%\el-poderoso-obs\logs\app.log (Windows).

use simplelog::{ConfigBuilder, LevelFilter, WriteLogger};
use std::fs::{self, OpenOptions};
use std::path::PathBuf;

/// Tamaño máximo antes de rotar (app.log → app.1.log).
const MAX_BYTES: u64 = 5 * 1024 * 1024;

pub fn carpeta() -> PathBuf {
    if cfg!(target_os = "macos") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library/Logs")
                .join(obs_core::NOMBRE_TECNICO);
        }
    }
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local)
                .join(obs_core::NOMBRE_TECNICO)
                .join("logs");
        }
    }
    std::env::temp_dir().join(obs_core::NOMBRE_TECNICO)
}

pub fn archivo() -> PathBuf {
    carpeta().join("app.log")
}

pub fn iniciar() {
    let dir = carpeta();
    let _ = fs::create_dir_all(&dir);
    let ruta = archivo();
    if fs::metadata(&ruta)
        .map(|m| m.len() > MAX_BYTES)
        .unwrap_or(false)
    {
        let _ = fs::rename(&ruta, dir.join("app.1.log"));
    }
    let Ok(f) = OpenOptions::new().create(true).append(true).open(&ruta) else {
        return;
    };
    let config = ConfigBuilder::new()
        .set_time_offset_to_local()
        .unwrap_or_else(|c| c)
        .add_filter_ignore_str("gpui")
        .add_filter_ignore_str("blade")
        .add_filter_ignore_str("naga")
        .build();
    let _ = WriteLogger::init(LevelFilter::Info, config, f);
    std::panic::set_hook(Box::new(|info| {
        log::error!("PANIC: {info}");
    }));
}

/// Contenido actual del log (para el diagnóstico).
pub fn leer() -> String {
    fs::read_to_string(archivo()).unwrap_or_default()
}
