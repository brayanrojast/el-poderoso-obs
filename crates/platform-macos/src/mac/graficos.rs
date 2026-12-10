//! Gráficos de noticiero: zócalo (nombre y cargo), cintillo que se desplaza y temporizador.
//! Todo se dibuja en CPU una vez (o una vez por segundo, el temporizador) y se sube a la GPU.

use super::texturas::{color, contexto_bgra, ImagenCpu};
use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFRetained, CFString, CFType, CGFloat, CGPoint, CGRect,
    CGSize,
};
use objc2_core_graphics::CGContext;
use objc2_core_text::{kCTFontAttributeName, kCTForegroundColorAttributeName, CTFont, CTLine};

/// Alto del cintillo en píxeles (referencia 1080p) y su ancho visible.
pub const ALTO_CINTILLO: f32 = 72.0;
pub const ANCHO_CINTILLO: f32 = 1920.0;
/// Textura más ancha que acepta Metal en esta Mac.
const MAX_TEXTURA: usize = 16000;

pub const BLANCO: u32 = 0xFFFFFFFF;
const OSCURO: u32 = 0x111418F0;
const TINTA: u32 = 0x111418FF;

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

struct Linea {
    linea: CFRetained<CTLine>,
    ancho: f64,
    asc: f64,
    desc: f64,
}

fn linea(texto: &str, gruesa: bool, tamano: f32, col: u32) -> Option<Linea> {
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
    Some(Linea {
        linea,
        ancho,
        asc,
        desc,
    })
}

/// Lienzo de dibujo; `y` crece hacia arriba (CoreGraphics).
struct Hoja {
    w: usize,
    h: usize,
    datos: Vec<u8>,
}

impl Hoja {
    fn nueva(w: usize, h: usize) -> Hoja {
        let (w, h) = (w.clamp(2, MAX_TEXTURA), h.clamp(2, 4096));
        Hoja {
            w,
            h,
            datos: vec![0u8; w * h * 4],
        }
    }

    fn con<F: FnOnce(&CGContext, f64)>(&mut self, f: F) {
        let h = self.h as f64;
        if let Some(ctx) = contexto_bgra(self.w, self.h, &mut self.datos) {
            f(&ctx, h);
        }
    }

    fn fin(self) -> ImagenCpu {
        ImagenCpu {
            ancho: self.w,
            alto: self.h,
            bgra: self.datos,
        }
    }
}

/// Rectángulo con `y` medida desde arriba.
fn caja(ctx: &CGContext, alto: f64, x: f64, y: f64, w: f64, h: f64, col: u32) {
    CGContext::set_fill_color_with_color(Some(ctx), Some(&color(col)));
    CGContext::fill_rect(
        Some(ctx),
        CGRect {
            origin: CGPoint { x, y: alto - y - h },
            size: CGSize {
                width: w,
                height: h,
            },
        },
    );
}

/// Texto centrado verticalmente en la franja [y, y+h] (medida desde arriba).
fn escribir(ctx: &CGContext, alto: f64, l: &Linea, x: f64, y: f64, h: f64) {
    let base = alto - y - h + (h - (l.asc + l.desc)) / 2.0 + l.desc;
    CGContext::set_text_position(Some(ctx), x, base);
    unsafe { l.linea.draw(ctx) };
}

/// Color RGB (0xRRGGBB) a RGBA opaco.
pub fn opaco(rgb: u32) -> u32 {
    (rgb << 8) | 0xFF
}

/// Zócalo: nombre grande sobre una franja de color y el cargo debajo en blanco.
pub fn zocalo(nombre: &str, cargo: &str, rgb: u32) -> Result<ImagenCpu, String> {
    let n = linea(&nombre.to_uppercase(), true, 58.0, BLANCO).ok_or("texto inválido")?;
    let c = if cargo.trim().is_empty() {
        None
    } else {
        Some(linea(cargo, false, 34.0, TINTA).ok_or("texto inválido")?)
    };
    let pad = 28.0;
    let acento = 12.0;
    let (h1, h2) = (84.0, if c.is_some() { 52.0 } else { 0.0 });
    let ancho = n.ancho.max(c.as_ref().map(|c| c.ancho).unwrap_or(0.0)) + 2.0 * pad + acento;
    let ancho = ancho.max(420.0);
    let mut hoja = Hoja::nueva(ancho.ceil() as usize, (h1 + h2) as usize);
    hoja.con(|ctx, alto| {
        caja(ctx, alto, 0.0, 0.0, ancho, h1, opaco(rgb));
        caja(ctx, alto, 0.0, 0.0, acento, h1 + h2, 0xFFFFFFFF);
        caja(ctx, alto, acento, 0.0, 4.0, h1 + h2, 0x00000040);
        escribir(ctx, alto, &n, acento + pad, 0.0, h1);
        if let Some(c) = &c {
            caja(ctx, alto, acento, h1, ancho - acento, h2, 0xF4F5F7FF);
            escribir(ctx, alto, c, acento + pad, h1, h2);
        }
    });
    Ok(hoja.fin())
}

/// Insignia del cintillo ("ÚLTIMA HORA") a la izquierda.
pub fn insignia(titulo: &str, rgb: u32) -> Result<ImagenCpu, String> {
    let t = linea(&titulo.to_uppercase(), true, 36.0, BLANCO).ok_or("texto inválido")?;
    let h = ALTO_CINTILLO as f64;
    let w = (t.ancho + 56.0).ceil();
    let mut hoja = Hoja::nueva(w as usize, h as usize);
    hoja.con(|ctx, alto| {
        caja(ctx, alto, 0.0, 0.0, w, h, opaco(rgb));
        caja(ctx, alto, w - 6.0, 0.0, 6.0, h, 0xFFFFFF55);
        escribir(ctx, alto, &t, 25.0, 0.0, h);
    });
    Ok(hoja.fin())
}

/// Un píxel de color (fondo del cintillo).
pub fn liso(rgba: u32) -> ImagenCpu {
    let a = (rgba & 0xFF) as f32 / 255.0;
    let p = |s: u32| ((((rgba >> s) & 0xFF) as f32) * a).round() as u8;
    ImagenCpu {
        ancho: 1,
        alto: 1,
        bgra: vec![p(8), p(16), p(24), (rgba & 0xFF) as u8],
    }
}

pub fn fondo_cintillo() -> ImagenCpu {
    liso(OSCURO)
}

/// Tira de texto del cintillo, repetida para que se pueda desplazar sin cortes.
/// Devuelve la imagen y el periodo (ancho de una vuelta) en píxeles.
pub fn tira(texto: &str, visible: f32) -> Result<(ImagenCpu, f32), String> {
    let titulares: Vec<&str> = texto
        .split(['\n', '|'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut unido = if titulares.is_empty() {
        " ".to_string()
    } else {
        titulares.join("   ●   ")
    };
    unido.push_str("   ●   ");
    let mut l = linea(&unido, false, 36.0, BLANCO).ok_or("texto inválido")?;
    // Recortar si no cabe en una textura.
    while l.ancho + visible as f64 > MAX_TEXTURA as f64 && unido.chars().count() > 20 {
        let n = unido.chars().count() * 3 / 4;
        unido = unido.chars().take(n).collect::<String>() + "…   ●   ";
        l = linea(&unido, false, 36.0, BLANCO).ok_or("texto inválido")?;
    }
    let periodo = l.ancho.ceil().max(1.0);
    let copias = ((periodo + visible as f64) / periodo).ceil() as usize + 1;
    let w = (periodo * copias as f64).min(MAX_TEXTURA as f64);
    let h = ALTO_CINTILLO as f64;
    let mut hoja = Hoja::nueva(w as usize, h as usize);
    hoja.con(|ctx, alto| {
        for i in 0..copias {
            escribir(ctx, alto, &l, i as f64 * periodo, 0.0, h);
        }
    });
    Ok((hoja.fin(), periodo as f32))
}

/// "m:ss" (o "-m:ss" pasado el tiempo).
pub fn formato_tiempo(ms: i64) -> String {
    let neg = ms < 0;
    // Redondear hacia arriba: se ve 0:01 hasta que de verdad llega a cero.
    let s = if neg { (-ms) / 1000 } else { (ms + 999) / 1000 };
    format!("{}{}:{:02}", if neg { "-" } else { "" }, s / 60, s % 60)
}

/// Temporizador: etiqueta en color y el tiempo en grande. Amarillo en los últimos 10 s, rojo al pasarse.
pub fn temporizador(etiqueta: &str, ms: i64, rgb: u32) -> Result<ImagenCpu, String> {
    let h = 96.0;
    let col_tiempo = if ms <= 0 {
        0xFF4D4DFF
    } else if ms <= 10_000 {
        0xFFD23FFF
    } else {
        BLANCO
    };
    let tiempo = linea(&formato_tiempo(ms), true, 72.0, col_tiempo).ok_or("texto inválido")?;
    // Ancho fijo para que la capa no cambie de tamaño con cada segundo.
    let molde = linea("-88:88", true, 72.0, BLANCO).ok_or("texto inválido")?;
    let caja_t = molde.ancho.ceil() + 48.0;
    let et = if etiqueta.trim().is_empty() {
        None
    } else {
        Some(linea(&etiqueta.to_uppercase(), true, 38.0, BLANCO).ok_or("texto inválido")?)
    };
    let caja_e = et.as_ref().map(|e| e.ancho.ceil() + 48.0).unwrap_or(0.0);
    let w = caja_e + caja_t;
    let mut hoja = Hoja::nueva(w as usize, h as usize);
    hoja.con(|ctx, alto| {
        if let Some(e) = &et {
            caja(ctx, alto, 0.0, 0.0, caja_e, h, opaco(rgb));
            escribir(ctx, alto, e, 24.0, 0.0, h);
        }
        caja(ctx, alto, caja_e, 0.0, caja_t, h, OSCURO);
        let x = caja_e + (caja_t - tiempo.ancho) / 2.0;
        escribir(ctx, alto, &tiempo, x, 0.0, h);
    });
    Ok(hoja.fin())
}

/// Reloj: etiqueta opcional en color («● EN VIVO») y el tiempo sobre fondo oscuro.
/// `molde` fija el ancho para que la capa no cambie de tamaño con cada segundo.
pub fn reloj(etiqueta: &str, tiempo: &str, molde: &str, rgb: u32) -> Result<ImagenCpu, String> {
    let h = 84.0;
    let t = linea(tiempo, true, 60.0, BLANCO).ok_or("texto inválido")?;
    let m = linea(molde, true, 60.0, BLANCO).ok_or("texto inválido")?;
    let caja_t = m.ancho.max(t.ancho).ceil() + 44.0;
    let et = if etiqueta.is_empty() {
        None
    } else {
        Some(linea(etiqueta, true, 34.0, BLANCO).ok_or("texto inválido")?)
    };
    let caja_e = et.as_ref().map(|e| e.ancho.ceil() + 40.0).unwrap_or(10.0);
    let w = caja_e + caja_t;
    let mut hoja = Hoja::nueva(w as usize, h as usize);
    hoja.con(|ctx, alto| {
        caja(ctx, alto, 0.0, 0.0, caja_e, h, opaco(rgb));
        if let Some(e) = &et {
            escribir(ctx, alto, e, 20.0, 0.0, h);
        }
        caja(ctx, alto, caja_e, 0.0, caja_t, h, OSCURO);
        let x = caja_e + (caja_t - t.ancho) / 2.0;
        escribir(ctx, alto, &t, x, 0.0, h);
    });
    Ok(hoja.fin())
}

/// Parte un texto en líneas que entren en `ancho` píxeles (como máximo `max` líneas, con «…»).
fn envolver(texto: &str, gruesa: bool, tamano: f32, ancho: f64, max: usize) -> Vec<String> {
    let mide = |t: &str| {
        linea(t, gruesa, tamano, BLANCO)
            .map(|l| l.ancho)
            .unwrap_or(0.0)
    };
    let mut lineas: Vec<String> = Vec::new();
    let mut actual = String::new();
    for palabra in texto.split_whitespace() {
        let prueba = if actual.is_empty() {
            palabra.to_string()
        } else {
            format!("{actual} {palabra}")
        };
        if mide(&prueba) <= ancho || actual.is_empty() {
            actual = prueba;
        } else {
            lineas.push(std::mem::take(&mut actual));
            actual = palabra.to_string();
        }
    }
    if !actual.is_empty() {
        lineas.push(actual);
    }
    if lineas.len() > max {
        lineas.truncate(max);
        if let Some(u) = lineas.last_mut() {
            while !u.is_empty() && mide(&format!("{u}…")) > ancho {
                u.pop();
            }
            u.push('…');
        }
    }
    // Una palabra sola más ancha que todo (un link largo): se corta.
    for l in lineas.iter_mut() {
        while l.chars().count() > 1 && mide(l) > ancho {
            l.pop();
        }
    }
    lineas
}

/// Comentario del chat en pantalla: el nombre en una franja de color y el mensaje debajo.
pub fn comentario(
    autor: &str,
    texto: &str,
    monto: Option<&str>,
    rgb: u32,
) -> Result<ImagenCpu, String> {
    let w = 1100.0;
    let pad = 36.0;
    let acento = 12.0;
    let a = linea(autor, true, 42.0, BLANCO).ok_or("texto inválido")?;
    let m = match monto {
        Some(m) => Some(linea(m, true, 38.0, TINTA).ok_or("texto inválido")?),
        None => None,
    };
    let ancho_texto = w - 2.0 * pad - acento;
    let lineas = envolver(texto, false, 44.0, ancho_texto, 5);
    let (h1, alto_linea) = (80.0, 58.0);
    let h2 = if lineas.is_empty() {
        0.0
    } else {
        lineas.len() as f64 * alto_linea + 36.0
    };
    let mut hoja = Hoja::nueva(w as usize, (h1 + h2) as usize);
    hoja.con(|ctx, alto| {
        caja(ctx, alto, 0.0, 0.0, w, h1, opaco(rgb));
        caja(ctx, alto, 0.0, 0.0, acento, h1 + h2, BLANCO);
        escribir(ctx, alto, &a, acento + pad, 0.0, h1);
        if let Some(m) = &m {
            let bw = m.ancho + 36.0;
            caja(ctx, alto, w - bw - 18.0, 14.0, bw, h1 - 28.0, 0xFFD23FFF);
            escribir(ctx, alto, m, w - bw, 14.0, h1 - 28.0);
        }
        if h2 > 0.0 {
            caja(ctx, alto, acento, h1, w - acento, h2, 0xFFFFFFF5);
            for (i, l) in lineas.iter().enumerate() {
                if let Some(l) = linea(l, false, 44.0, TINTA) {
                    let y = h1 + 18.0 + i as f64 * alto_linea;
                    escribir(ctx, alto, &l, acento + pad, y, alto_linea);
                }
            }
        }
    });
    Ok(hoja.fin())
}

/// Encuesta: la pregunta arriba y una barra por opción con su porcentaje.
pub fn encuesta(
    pregunta: &str,
    opciones: &[String],
    votos: &[u32],
    rgb: u32,
) -> Result<ImagenCpu, String> {
    let w = 1000.0;
    let pad = 32.0;
    let total: u32 = votos.iter().sum();
    let preg = envolver(pregunta, true, 46.0, w - 2.0 * pad, 2);
    let alto_preg = 60.0;
    let h_cab = preg.len().max(1) as f64 * alto_preg + 32.0;
    let h_op = 84.0;
    let sep = 10.0;
    let h_pie = 64.0;
    let n = opciones.len().max(1);
    let h = h_cab + sep + n as f64 * (h_op + sep) + h_pie;
    let mut hoja = Hoja::nueva(w as usize, h as usize);
    hoja.con(|ctx, alto| {
        caja(ctx, alto, 0.0, 0.0, w, h_cab, opaco(rgb));
        for (i, l) in preg.iter().enumerate() {
            if let Some(l) = linea(l, true, 46.0, BLANCO) {
                escribir(ctx, alto, &l, pad, 16.0 + i as f64 * alto_preg, alto_preg);
            }
        }
        for (i, o) in opciones.iter().enumerate() {
            let y = h_cab + sep + i as f64 * (h_op + sep);
            let v = votos.get(i).copied().unwrap_or(0);
            let frac = if total > 0 {
                v as f64 / total as f64
            } else {
                0.0
            };
            caja(ctx, alto, 0.0, y, w, h_op, OSCURO);
            // Barra del porcentaje (color del canal, más suave).
            let barra = (rgb << 8) | 0xB0;
            caja(ctx, alto, 0.0, y, w * frac, h_op, barra);
            caja(ctx, alto, 0.0, y, 84.0, h_op, opaco(rgb));
            if let Some(num) = linea(&(i + 1).to_string(), true, 48.0, BLANCO) {
                escribir(ctx, alto, &num, (84.0 - num.ancho) / 2.0, y, h_op);
            }
            let pct = format!("{:.0} %  ({v})", frac * 100.0);
            let p = linea(&pct, true, 38.0, BLANCO);
            let ancho_pct = p.as_ref().map(|p| p.ancho).unwrap_or(0.0);
            let nombre = envolver(o, false, 40.0, w - 84.0 - 2.0 * pad - ancho_pct - 20.0, 1);
            if let Some(l) = nombre.first().and_then(|t| linea(t, false, 40.0, BLANCO)) {
                escribir(ctx, alto, &l, 84.0 + pad, y, h_op);
            }
            if let Some(p) = p {
                escribir(ctx, alto, &p, w - pad - p.ancho, y, h_op);
            }
        }
        let y = h - h_pie;
        caja(ctx, alto, 0.0, y, w, h_pie, OSCURO);
        let lista: Vec<String> = (1..=opciones.len()).map(|i| i.to_string()).collect();
        let pie = format!(
            "Escribe {} en el chat · {total} {}",
            lista.join(", "),
            if total == 1 { "voto" } else { "votos" }
        );
        if let Some(l) = linea(&pie, false, 32.0, 0xFFFFFFCC) {
            escribir(ctx, alto, &l, pad, y, h_pie);
        }
    });
    Ok(hoja.fin())
}

/// Ancho y alto fijos de los subtítulos (dos líneas), para que la capa no cambie de tamaño.
pub const ANCHO_SUBTITULOS: f32 = 1600.0;
pub const ALTO_SUBTITULOS: f32 = 190.0;

/// Subtítulos: las dos últimas líneas de lo que se va diciendo, sobre una franja oscura.
pub fn subtitulos(texto: &str) -> Result<ImagenCpu, String> {
    let (w, h) = (ANCHO_SUBTITULOS as f64, ALTO_SUBTITULOS as f64);
    let pad = 36.0;
    // Solo hace falta el final (dos líneas): partir todo el texto acumulado sería lento.
    let total = texto.chars().count();
    let cola: String = if total > 240 {
        let t: String = texto.chars().skip(total - 240).collect();
        // Empezar en una palabra entera.
        t.split_once(' ').map(|x| x.1.to_string()).unwrap_or(t)
    } else {
        texto.to_string()
    };
    let todas = envolver(&cola, true, 58.0, w - 2.0 * pad, 1000);
    let lineas = &todas[todas.len().saturating_sub(2)..];
    let alto_linea = 80.0;
    let mut hoja = Hoja::nueva(w as usize, h as usize);
    hoja.con(|ctx, alto| {
        let n = lineas.len() as f64;
        if n == 0.0 {
            return;
        }
        let bloque = n * alto_linea + 22.0;
        caja(ctx, alto, 0.0, h - bloque, w, bloque, 0x000000B8);
        for (i, l) in lineas.iter().enumerate() {
            if let Some(l) = linea(l, true, 58.0, BLANCO) {
                let y = h - bloque + 11.0 + i as f64 * alto_linea;
                escribir(ctx, alto, &l, (w - l.ancho) / 2.0, y, alto_linea);
            }
        }
    });
    Ok(hoja.fin())
}

/// Tablero de resultados: título, una barra por candidato (de mayor a menor) y una nota abajo.
pub fn resultados(
    titulo: &str,
    nota: &str,
    filas: &[obs_core::resultados::Fila],
    en_porcentaje: bool,
) -> Result<ImagenCpu, String> {
    use obs_core::resultados::{miles, porcentajes};
    let w = 1400.0;
    let pad = 36.0;
    let pct = porcentajes(filas, en_porcentaje);
    let mut orden: Vec<usize> = (0..filas.len()).collect();
    orden.sort_by(|a, b| {
        pct[*b]
            .partial_cmp(&pct[*a])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let h_cab = 104.0;
    let h_fila = 96.0;
    let sep = 10.0;
    let h_nota = if nota.trim().is_empty() { 0.0 } else { 60.0 };
    let n = filas.len().max(1);
    let h = h_cab + sep + n as f64 * (h_fila + sep) + h_nota;
    let t = linea(&titulo.to_uppercase(), true, 52.0, BLANCO).ok_or("texto inválido")?;
    let mut hoja = Hoja::nueva(w as usize, h as usize);
    hoja.con(|ctx, alto| {
        caja(ctx, alto, 0.0, 0.0, w, h_cab, OSCURO);
        caja(ctx, alto, 0.0, h_cab - 8.0, w, 8.0, 0xFFD23FFF);
        escribir(ctx, alto, &t, pad, 0.0, h_cab - 8.0);
        // Las barras ocupan el espacio entre el nombre y la cifra.
        let x_barra = 420.0;
        let ancho_barra = w - x_barra - 300.0;
        for (k, i) in orden.iter().enumerate() {
            let f = &filas[*i];
            let p = pct[*i];
            let y = h_cab + sep + k as f64 * (h_fila + sep);
            caja(ctx, alto, 0.0, y, w, h_fila, OSCURO);
            caja(ctx, alto, 0.0, y, 14.0, h_fila, opaco(f.color));
            let nombre = envolver(&f.nombre, true, 40.0, x_barra - pad - 30.0, 1);
            if let Some(l) = nombre.first().and_then(|t| linea(t, true, 40.0, BLANCO)) {
                escribir(ctx, alto, &l, pad, y, h_fila);
            }
            caja(
                ctx,
                alto,
                x_barra,
                y + 26.0,
                ancho_barra,
                h_fila - 52.0,
                0xFFFFFF22,
            );
            let lleno = ancho_barra * (p / 100.0).clamp(0.0, 1.0);
            caja(
                ctx,
                alto,
                x_barra,
                y + 26.0,
                lleno,
                h_fila - 52.0,
                opaco(f.color),
            );
            let cifra = format!("{:.1} %", p).replace('.', ",");
            if let Some(l) = linea(&cifra, true, 48.0, BLANCO) {
                escribir(ctx, alto, &l, w - pad - l.ancho, y - 12.0, h_fila);
            }
            if !en_porcentaje {
                let votos = format!("{} votos", miles(f.valor));
                if let Some(l) = linea(&votos, false, 28.0, 0xFFFFFFB0) {
                    escribir(ctx, alto, &l, w - pad - l.ancho, y + 30.0, h_fila - 20.0);
                }
            }
        }
        if h_nota > 0.0 {
            let y = h - h_nota;
            caja(ctx, alto, 0.0, y, w, h_nota, 0x000000C8);
            if let Some(l) = linea(nota, false, 32.0, 0xFFFFFFD8) {
                escribir(ctx, alto, &l, pad, y, h_nota);
            }
        }
    });
    Ok(hoja.fin())
}

/// Fondo de la pantalla de espera: degradado vertical del color del canal hacia casi negro.
/// Es chico: la GPU lo estira a pantalla completa y queda suave.
pub fn fondo_cuenta(rgb: u32) -> ImagenCpu {
    let (w, h) = (16usize, 64usize);
    let canal = |s: u32| ((rgb >> s) & 0xFF) as f32;
    let mut bgra = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        // Arriba 45 % del color, abajo 8 %.
        let f = 0.45 - 0.37 * (y as f32 / (h - 1) as f32);
        let px = |s: u32| (canal(s) * f + 10.0 * (1.0 - f)).round().min(255.0) as u8;
        for _ in 0..w {
            bgra.extend_from_slice(&[px(0), px(8), px(16), 0xFF]);
        }
    }
    ImagenCpu {
        ancho: w,
        alto: h,
        bgra,
    }
}

/// Texto de la pantalla de espera: título arriba, una raya del color y el tiempo grande.
pub fn cuenta(titulo: &str, ms: i64, rgb: u32) -> Result<ImagenCpu, String> {
    let ms = ms.max(0);
    let t = linea(&titulo.to_uppercase(), true, 84.0, BLANCO).ok_or("texto inválido")?;
    let tiempo = linea(&formato_tiempo(ms), true, 300.0, BLANCO).ok_or("texto inválido")?;
    // Ancho fijo para que no cambie de tamaño con cada segundo.
    let molde = linea("88:88", true, 300.0, BLANCO).ok_or("texto inválido")?;
    let w = t.ancho.max(molde.ancho) + 120.0;
    let (h_t, raya, h_n) = (120.0, 10.0, 330.0);
    let h = h_t + 40.0 + raya + h_n;
    let mut hoja = Hoja::nueva(w.ceil() as usize, h as usize);
    hoja.con(|ctx, alto| {
        escribir(ctx, alto, &t, (w - t.ancho) / 2.0, 0.0, h_t);
        caja(
            ctx,
            alto,
            (w - 220.0) / 2.0,
            h_t + 20.0,
            220.0,
            raya,
            opaco(rgb),
        );
        let y = h_t + 40.0 + raya;
        escribir(ctx, alto, &tiempo, (w - tiempo.ancho) / 2.0, y, h_n);
    });
    Ok(hoja.fin())
}

#[cfg(test)]
mod tests {
    use super::formato_tiempo;

    #[test]
    fn formato() {
        assert_eq!(formato_tiempo(90_000), "1:30");
        assert_eq!(formato_tiempo(500), "0:01");
        assert_eq!(formato_tiempo(0), "0:00");
        assert_eq!(formato_tiempo(-5_400), "-0:05");
    }
}
