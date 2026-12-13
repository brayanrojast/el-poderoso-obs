//! Letra de macOS para los gráficos de noticiero: CoreText mide y pinta lo que diseña
//! `obs_core::graficos` (Avenir Next condensada, con respaldo a la del sistema).

use super::texturas::{color, contexto_bgra};
use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFRetained, CFString, CFType, CGFloat, CGPoint, CGRect,
    CGSize,
};
use objc2_core_graphics::CGContext;
use objc2_core_text::{kCTFontAttributeName, kCTForegroundColorAttributeName, CTFont, CTLine};
use obs_core::graficos::{Graficos, ImagenCpu, Letra, Medida, Trazo};

pub use obs_core::graficos::{
    fondo_cintillo, fondo_cuenta, formato_tiempo, ALTO_CINTILLO, ALTO_SUBTITULOS, ANCHO_CINTILLO,
    ANCHO_SUBTITULOS,
};

/// CoreText.
pub struct LetraMac;

/// Los gráficos dibujados con CoreText.
pub const G: Graficos<LetraMac> = Graficos(LetraMac);

/// Fuente condensada y gruesa, de noticiero (con respaldo a la del sistema).
fn fuente(gruesa: bool, tamano: f32) -> CFRetained<CTFont> {
    let nombre = if gruesa {
        "AvenirNextCondensed-Bold"
    } else {
        "AvenirNextCondensed-DemiBold"
    };
    unsafe {
        CTFont::with_name(
            &CFString::from_str(nombre),
            tamano as CGFloat,
            std::ptr::null(),
        )
    }
}

/// Línea de CoreText con su ancho, subida y bajada.
fn linea(texto: &str, gruesa: bool, tamano: f32, col: u32) -> Option<(CFRetained<CTLine>, Medida)> {
    let f = fuente(gruesa, tamano);
    let c = color(col);
    let claves: [&CFString; 2] = unsafe { [kCTFontAttributeName, kCTForegroundColorAttributeName] };
    let valores: [&CFType; 2] = [f.as_ref(), c.as_ref()];
    let at = CFDictionary::<CFString, CFType>::from_slices(&claves, &valores);
    let s = CFString::from_str(if texto.is_empty() { " " } else { texto });
    let a = unsafe { CFAttributedString::new(None, Some(&s), Some(at.as_opaque())) }?;
    let linea = unsafe { CTLine::with_attributed_string(&a) };
    let (mut asc, mut desc, mut lead) = (0.0, 0.0, 0.0);
    let ancho = unsafe { linea.typographic_bounds(&mut asc, &mut desc, &mut lead) };
    Some((linea, Medida { ancho, asc, desc }))
}

impl Letra for LetraMac {
    fn medir(&self, texto: &str, gruesa: bool, tamano: f32) -> Option<Medida> {
        linea(texto, gruesa, tamano, 0xFFFFFFFF).map(|l| l.1)
    }

    fn pintar(&self, w: usize, h: usize, trazos: &[Trazo]) -> ImagenCpu {
        let mut datos = vec![0u8; w * h * 4];
        if let Some(ctx) = contexto_bgra(w, h, &mut datos) {
            // CoreGraphics mide `y` desde abajo.
            let alto = h as f64;
            for t in trazos {
                match t {
                    Trazo::Caja {
                        x,
                        y,
                        w,
                        h,
                        color: c,
                    } => {
                        CGContext::set_fill_color_with_color(Some(&ctx), Some(&color(*c)));
                        CGContext::fill_rect(
                            Some(&ctx),
                            CGRect {
                                origin: CGPoint {
                                    x: *x,
                                    y: alto - y - h,
                                },
                                size: CGSize {
                                    width: *w,
                                    height: *h,
                                },
                            },
                        );
                    }
                    Trazo::Texto {
                        texto,
                        gruesa,
                        tamano,
                        color: c,
                        x,
                        base,
                    } => {
                        if let Some((l, _)) = linea(texto, *gruesa, *tamano, *c) {
                            CGContext::set_text_position(Some(&ctx), *x, alto - base);
                            unsafe { l.draw(&ctx) };
                        }
                    }
                }
            }
        }
        ImagenCpu {
            ancho: w,
            alto: h,
            bgra: datos,
        }
    }
}
