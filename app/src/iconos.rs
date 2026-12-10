//! Iconos de la interfaz: SVG de Lucide (licencia ISC, ver assets/LICENCIA-LUCIDE.txt)
//! incrustados en el ejecutable. gpui los pide como "iconos/<nombre>.svg".

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

macro_rules! iconos {
    ($($n:literal,)*) => {
        &[$(($n, include_bytes!(concat!("../assets/iconos/", $n, ".svg")) as &[u8]),)*]
    };
}

static ICONOS: &[(&str, &[u8])] = iconos!(
    "activity",
    "alerta",
    "app-window",
    "arrow-down",
    "arrow-up",
    "bookmark",
    "check",
    "cast",
    "timer",
    "play",
    "pause",
    "repeat",
    "rotate-ccw",
    "film",
    "headphones",
    "hourglass",
    "chart-column",
    "captions",
    "newspaper",
    "id-card",
    "users",
    "message-square",
    "chevron-right",
    "chevron-left",
    "presentation",
    "chevron-down",
    "circle-dot",
    "clipboard-copy",
    "coffee",
    "copy-plus",
    "espejo",
    "eye-off",
    "eye",
    "globe",
    "folder-open",
    "image",
    "layers",
    "lock-open",
    "lock",
    "mic-off",
    "mic",
    "minus",
    "monitor",
    "moon",
    "pencil",
    "plus",
    "radio",
    "rectangle-horizontal",
    "rectangle-vertical",
    "redo-2",
    "settings",
    "sliders-horizontal",
    "square",
    "sun",
    "trash-2",
    "type",
    "undo-2",
    "video",
    "volume-2",
    "volume-x",
);

/// Aviso de licencia de los iconos (se muestra en «Acerca de»).
pub const LICENCIA: &str = include_str!("../assets/LICENCIA-LUCIDE.txt");

pub struct Recursos;

impl AssetSource for Recursos {
    fn load(&self, ruta: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let nombre = ruta
            .strip_prefix("iconos/")
            .and_then(|r| r.strip_suffix(".svg"));
        Ok(nombre
            .and_then(|n| ICONOS.iter().find(|(k, _)| *k == n))
            .map(|(_, b)| Cow::Borrowed(*b)))
    }

    fn list(&self, ruta: &str) -> Result<Vec<SharedString>> {
        Ok(ICONOS
            .iter()
            .map(|(k, _)| format!("iconos/{k}.svg"))
            .filter(|p| p.starts_with(ruta))
            .map(SharedString::from)
            .collect())
    }
}
