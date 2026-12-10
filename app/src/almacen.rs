//! Dónde se guardan el proyecto y las grabaciones.

use obs_core::proyecto::Proyecto;
use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

pub fn ruta_proyecto() -> PathBuf {
    home()
        .join("Library/Application Support")
        .join(obs_core::NOMBRE_TECNICO)
        .join("proyecto.json")
}

pub fn cargar() -> Proyecto {
    match std::fs::read_to_string(ruta_proyecto()) {
        Ok(s) => Proyecto::de_json(&s),
        Err(_) => Proyecto::default(),
    }
}

/// Guarda de forma atómica (archivo temporal + rename): nunca queda a medias.
pub fn guardar(p: &Proyecto) {
    let ruta = ruta_proyecto();
    if let Some(d) = ruta.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = ruta.with_extension("json.tmp");
    if std::fs::write(&tmp, p.a_json()).is_ok() {
        let _ = std::fs::rename(&tmp, &ruta);
    }
}

pub fn carpeta_grabaciones(p: &Proyecto) -> PathBuf {
    p.ajustes
        .carpeta_grabaciones
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("Movies").join(obs_core::NOMBRE_APP))
}

fn fecha() -> String {
    std::process::Command::new("date")
        .arg("+%Y-%m-%d %H.%M.%S")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let s = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            s.to_string()
        })
}

/// Archivo nuevo en la carpeta de grabaciones: "<prefijo> <fecha>.<ext>".
pub fn archivo_nuevo(p: &Proyecto, prefijo: &str, ext: &str) -> PathBuf {
    carpeta_grabaciones(p).join(format!("{prefijo} {}.{ext}", fecha()))
}

pub fn nueva_grabacion(p: &Proyecto) -> PathBuf {
    carpeta_grabaciones(p).join(format!("Grabación {}.mp4", fecha()))
}
