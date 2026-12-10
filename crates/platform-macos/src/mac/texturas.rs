#![allow(deprecated)]
//! Imágenes y texto rasterizados en CPU una sola vez (al cambiar), en BGRA premultiplicado.

use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFRetained, CFString, CFType, CGFloat, CGPoint, CGRect,
    CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapInfo, CGColor, CGColorSpace, CGContext, CGImage,
    CGImageAlphaInfo,
};
use objc2_core_text::{
    kCTFontAttributeName, kCTForegroundColorAttributeName, CTFont, CTFontUIFontType, CTLine,
};
use std::ptr;

pub struct ImagenCpu {
    pub ancho: usize,
    pub alto: usize,
    pub bgra: Vec<u8>,
}

/// BGRA premultiplicado (little-endian, alfa primero) = kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little.
fn info_bgra() -> u32 {
    CGImageAlphaInfo::PremultipliedFirst.0 | CGBitmapInfo::ByteOrder32Little.0
}

/// Contexto de CoreGraphics que dibuja en `datos` (BGRA premultiplicado).
pub fn contexto_bgra(ancho: usize, alto: usize, datos: &mut [u8]) -> Option<CFRetained<CGContext>> {
    contexto(ancho, alto, datos)
}

fn contexto(ancho: usize, alto: usize, datos: &mut [u8]) -> Option<CFRetained<CGContext>> {
    let espacio = CGColorSpace::new_device_rgb()?;
    unsafe {
        CGBitmapContextCreate(
            datos.as_mut_ptr().cast(),
            ancho,
            alto,
            8,
            ancho * 4,
            Some(&espacio),
            info_bgra(),
        )
    }
}

pub fn color(rgba: u32) -> CFRetained<CGColor> {
    let r = ((rgba >> 24) & 0xFF) as CGFloat / 255.0;
    let g = ((rgba >> 16) & 0xFF) as CGFloat / 255.0;
    let b = ((rgba >> 8) & 0xFF) as CGFloat / 255.0;
    let a = (rgba & 0xFF) as CGFloat / 255.0;
    CGColor::new_srgb(r, g, b, a)
}

/// Carga una imagen (PNG, JPEG, HEIC…) con ImageIO a través de NSImage.
pub fn cargar_imagen(ruta: &str) -> Result<ImagenCpu, String> {
    use objc2::AllocAnyThread;
    use objc2_app_kit::NSImage;
    use objc2_foundation::NSString;
    let img = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(ruta))
        .ok_or_else(|| format!("no se pudo abrir {ruta}"))?;
    let cg = unsafe { img.CGImageForProposedRect_context_hints(ptr::null_mut(), None, None) }
        .ok_or("formato de imagen no soportado")?;
    de_cgimage(&cg, 4096).ok_or_else(|| "no se pudo crear el contexto".to_string())
}

/// Rasteriza una CGImage en BGRA premultiplicado, reducida si pasa de `max` píxeles por lado.
pub fn de_cgimage(cg: &CGImage, max: usize) -> Option<ImagenCpu> {
    let (mut w, mut h) = (CGImage::width(Some(cg)), CGImage::height(Some(cg)));
    if w == 0 || h == 0 {
        return None;
    }
    if w > max || h > max {
        let f = max as f64 / w.max(h) as f64;
        w = ((w as f64 * f) as usize).max(1);
        h = ((h as f64 * f) as usize).max(1);
    }
    let mut datos = vec![0u8; w * h * 4];
    let ctx = contexto(w, h, &mut datos)?;
    CGContext::draw_image(
        Some(&ctx),
        CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: w as f64,
                height: h as f64,
            },
        },
        Some(cg),
    );
    drop(ctx);
    Some(ImagenCpu {
        ancho: w,
        alto: h,
        bgra: datos,
    })
}

/// Dibuja texto (varias líneas) con la fuente del sistema.
pub fn renderizar_texto(
    texto: &str,
    tamano: f32,
    color_rgba: u32,
    fondo: Option<u32>,
) -> Result<ImagenCpu, String> {
    let tamano = tamano.clamp(8.0, 400.0) as CGFloat;
    let fuente = unsafe {
        CTFont::new_ui_font_for_language(CTFontUIFontType::EmphasizedSystem, tamano, None)
    }
    .ok_or("no hay fuente del sistema")?;
    let col = color(color_rgba);
    let atributos = {
        let claves: [&CFString; 2] =
            unsafe { [kCTFontAttributeName, kCTForegroundColorAttributeName] };
        let valores: [&CFType; 2] = [fuente.as_ref(), col.as_ref()];
        CFDictionary::<CFString, CFType>::from_slices(&claves, &valores)
    };
    let lineas: Vec<&str> = if texto.is_empty() {
        vec![" "]
    } else {
        texto.lines().collect()
    };
    let mut ctlineas = Vec::new();
    let mut ancho: CGFloat = 1.0;
    let (mut asc, mut desc, mut lead) = (0.0 as CGFloat, 0.0 as CGFloat, 0.0 as CGFloat);
    for l in &lineas {
        let s = CFString::from_str(if l.is_empty() { " " } else { l });
        let at = unsafe { CFAttributedString::new(None, Some(&s), Some(atributos.as_opaque())) }
            .ok_or("texto inválido")?;
        let linea = unsafe { CTLine::with_attributed_string(&at) };
        let (mut a, mut d, mut le) = (0.0, 0.0, 0.0);
        let w = unsafe { linea.typographic_bounds(&mut a, &mut d, &mut le) };
        ancho = ancho.max(w);
        asc = asc.max(a);
        desc = desc.max(d);
        lead = lead.max(le);
        ctlineas.push(linea);
    }
    let alto_linea = (asc + desc + lead).max(tamano);
    let margen = (tamano * 0.35).ceil();
    let w = (ancho + 2.0 * margen).ceil() as usize;
    let h = (alto_linea * ctlineas.len() as CGFloat + 2.0 * margen).ceil() as usize;
    let (w, h) = (w.clamp(2, 8192), h.clamp(2, 8192));
    let mut datos = vec![0u8; w * h * 4];
    let ctx = contexto(w, h, &mut datos).ok_or("no se pudo crear el contexto")?;
    if let Some(f) = fondo {
        CGContext::set_fill_color_with_color(Some(&ctx), Some(&color(f)));
        CGContext::fill_rect(
            Some(&ctx),
            CGRect {
                origin: CGPoint { x: 0.0, y: 0.0 },
                size: CGSize {
                    width: w as f64,
                    height: h as f64,
                },
            },
        );
    }
    for (i, linea) in ctlineas.iter().enumerate() {
        // CoreGraphics tiene el origen abajo.
        let y = h as CGFloat - margen - asc - alto_linea * i as CGFloat;
        CGContext::set_text_position(Some(&ctx), margen, y);
        unsafe { linea.draw(&ctx) };
    }
    drop(ctx);
    Ok(ImagenCpu {
        ancho: w,
        alto: h,
        bgra: datos,
    })
}

/// Duración de un cuadro de GIF en segundos (como los navegadores: muy corto = 0,1 s).
fn retraso_gif(src: &objc2_image_io::CGImageSource, i: usize) -> f32 {
    use objc2_core_foundation::CFNumber;
    use objc2_image_io::{
        kCGImagePropertyGIFDelayTime, kCGImagePropertyGIFDictionary,
        kCGImagePropertyGIFUnclampedDelayTime,
    };
    let leer = || -> Option<f32> {
        let props = unsafe { src.properties_at_index(i, None) }?;
        let gif = unsafe { props.value((kCGImagePropertyGIFDictionary as *const CFString).cast()) };
        let gif = unsafe { (gif as *const CFType).as_ref() }?.downcast_ref::<CFDictionary>()?;
        for clave in [unsafe { kCGImagePropertyGIFUnclampedDelayTime }, unsafe {
            kCGImagePropertyGIFDelayTime
        }] {
            let v = unsafe { gif.value((clave as *const CFString).cast()) };
            if let Some(n) =
                unsafe { (v as *const CFType).as_ref() }.and_then(|v| v.downcast_ref::<CFNumber>())
            {
                if let Some(s) = n.as_f64() {
                    return Some(s as f32);
                }
            }
        }
        None
    };
    match leer() {
        Some(s) if s >= 0.02 => s,
        _ => 0.1,
    }
}

/// Cuadros de una imagen animada (GIF) con su duración. Una imagen fija da un solo cuadro.
/// Se limita la memoria total a unos 200 MB reduciendo el tamaño si hace falta.
pub fn cargar_animacion(ruta: &str) -> Result<Vec<(ImagenCpu, f32)>, String> {
    use objc2_core_foundation::CFURL;
    use objc2_image_io::CGImageSource;
    let url = CFURL::from_file_path(ruta).ok_or("ruta no válida")?;
    let src = unsafe { CGImageSource::with_url(&url, None) }
        .ok_or_else(|| format!("no se pudo abrir {ruta}"))?;
    let n = unsafe { src.count() }.min(500);
    if n == 0 {
        return Err("la imagen está vacía".into());
    }
    let primera = unsafe { src.image_at_index(0, None) }.ok_or("formato no soportado")?;
    let (w, h) = (
        CGImage::width(Some(&primera)).max(1),
        CGImage::height(Some(&primera)).max(1),
    );
    let presupuesto = 200.0 * 1024.0 * 1024.0;
    let por_cuadro = presupuesto / n as f64;
    let escala = (por_cuadro / (w * h * 4) as f64).sqrt().min(1.0);
    let max = (((w.max(h)) as f64 * escala) as usize).clamp(64, 1920);
    let mut cuadros = Vec::with_capacity(n);
    for i in 0..n {
        let Some(img) = (unsafe { src.image_at_index(i, None) }) else {
            continue;
        };
        if let Some(c) = de_cgimage(&img, max) {
            cuadros.push((c, retraso_gif(&src, i)));
        }
    }
    if cuadros.is_empty() {
        return Err("no se pudo leer ningún cuadro".into());
    }
    Ok(cuadros)
}
