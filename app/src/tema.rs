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
}

pub fn de(t: TemaProyecto) -> Tema {
    match t {
        TemaProyecto::Oscuro => Tema {
            fondo: rgb(0x111113),
            panel: rgb(0x19191C),
            panel2: rgb(0x222227),
            borde: rgb(0x2C2C33),
            texto: rgb(0xECEAE6),
            tenue: rgb(0x8C8A93),
            acento: rgb(0xE9B15A),
            sobre_acento: rgb(0x1A1408),
            vivo: rgb(0xF0504A),
            ok: rgb(0x58C48A),
            aviso: rgb(0xE8A23A),
            lienzo: rgb(0x050506),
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
        },
    }
}
