//! Colores de los dos temas: oscuro (por defecto) y crema.

use gpui::{rgb, Rgba};
use obs_core::proyecto::Tema as TemaProyecto;

#[derive(Clone, Copy)]
pub struct Tema {
    pub fondo: Rgba,
    pub panel: Rgba,
    pub panel2: Rgba,
    pub borde: Rgba,
    pub texto: Rgba,
    pub tenue: Rgba,
    pub acento: Rgba,
    pub sobre_acento: Rgba,
    pub vivo: Rgba,
    pub ok: Rgba,
    pub aviso: Rgba,
    pub lienzo: Rgba,
    /// Fondo de lo seleccionado (acento suave).
    pub seleccion: Rgba,
}

pub fn de(t: TemaProyecto) -> Tema {
    match t {
        TemaProyecto::Oscuro => Tema {
            fondo: rgb(0x0B0B0F),
            panel: rgb(0x0D0D12),
            panel2: rgb(0x1A1A22),
            borde: rgb(0x1F1F28),
            texto: rgb(0xEDEDF2),
            tenue: rgb(0x8A8A98),
            acento: rgb(0x7066F5),
            sobre_acento: rgb(0xFFFFFF),
            vivo: rgb(0xEF4444),
            ok: rgb(0x34C77B),
            aviso: rgb(0xE8A23A),
            lienzo: rgb(0x000000),
            seleccion: rgb(0x24204A),
        },
        TemaProyecto::Crema => Tema {
            fondo: rgb(0xF3ECDF),
            panel: rgb(0xFBF7EF),
            panel2: rgb(0xEDE4D3),
            borde: rgb(0xDCCFB8),
            texto: rgb(0x2A241C),
            tenue: rgb(0x7E7262),
            acento: rgb(0xB8692A),
            sobre_acento: rgb(0xFFF8EE),
            vivo: rgb(0xD2443A),
            ok: rgb(0x3E9A65),
            aviso: rgb(0xC07A1E),
            lienzo: rgb(0x1C1915),
            seleccion: rgb(0xEAD7BD),
        },
    }
}
