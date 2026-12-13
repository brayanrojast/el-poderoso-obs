//! Gráficos de noticiero (zócalo, cintillo, temporizador, reloj, comentario, encuesta,
//! subtítulos, resultados y pantalla de espera). Aquí está todo el diseño; cada sistema solo
//! mide y pinta texto y rectángulos (`Letra`). Se dibujan en CPU una vez (o una vez por
//! segundo) y se suben a la GPU.

/// Imagen en CPU: BGRA premultiplicado, filas de `ancho * 4` bytes.
pub struct ImagenCpu {
    pub ancho: usize,
    pub alto: usize,
    pub bgra: Vec<u8>,
}

/// Alto del cintillo en píxeles (referencia 1080p) y su ancho visible.
pub const ALTO_CINTILLO: f32 = 72.0;
pub const ANCHO_CINTILLO: f32 = 1920.0;
/// Textura más ancha que se crea (Metal y Direct3D 11 aceptan al menos 16384).
const MAX_TEXTURA: usize = 16000;

/// Ancho y alto fijos de los subtítulos (dos líneas), para que la capa no cambie de tamaño.
pub const ANCHO_SUBTITULOS: f32 = 1600.0;
pub const ALTO_SUBTITULOS: f32 = 190.0;

pub const BLANCO: u32 = 0xFFFFFFFF;
const OSCURO: u32 = 0x111418F0;
const TINTA: u32 = 0x111418FF;

/// Medidas de una línea de texto (px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Medida {
    pub ancho: f64,
    /// Subida y bajada desde la línea base.
    pub asc: f64,
    pub desc: f64,
}

/// Lo que dibuja cada sistema. Colores en 0xRRGGBBAA; `y` medida desde arriba.
#[derive(Clone, Debug, PartialEq)]
pub enum Trazo {
    Caja {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: u32,
    },
    /// Texto en una línea; `base` es la línea base medida desde arriba.
    Texto {
        texto: String,
        gruesa: bool,
        tamano: f32,
        color: u32,
        x: f64,
        base: f64,
    },
}

/// Texto y pintura de cada sistema (CoreText en macOS, DirectWrite en Windows).
/// La letra es condensada y gruesa, de noticiero.
pub trait Letra {
    fn medir(&self, texto: &str, gruesa: bool, tamano: f32) -> Option<Medida>;
    /// Pinta los trazos en orden sobre una imagen transparente de `w`×`h`.
    fn pintar(&self, w: usize, h: usize, trazos: &[Trazo]) -> ImagenCpu;
}

/// Una línea ya medida, lista para escribir.
#[derive(Clone, Debug)]
struct Linea {
    texto: String,
    gruesa: bool,
    tamano: f32,
    color: u32,
    ancho: f64,
    asc: f64,
    desc: f64,
}

/// Lienzo de dibujo: junta los trazos y al final los pinta el sistema.
struct Hoja {
    w: usize,
    h: usize,
    trazos: Vec<Trazo>,
}

impl Hoja {
    fn nueva(w: usize, h: usize) -> Hoja {
        Hoja {
            w: w.clamp(2, MAX_TEXTURA),
            h: h.clamp(2, 4096),
            trazos: Vec::new(),
        }
    }

    /// Rectángulo con `y` medida desde arriba.
    fn caja(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        self.trazos.push(Trazo::Caja { x, y, w, h, color });
    }

    /// Texto centrado verticalmente en la franja [y, y+h].
    fn escribir(&mut self, l: &Linea, x: f64, y: f64, h: f64) {
        let base = y + h - (h - (l.asc + l.desc)) / 2.0 - l.desc;
        self.trazos.push(Trazo::Texto {
            texto: l.texto.clone(),
            gruesa: l.gruesa,
            tamano: l.tamano,
            color: l.color,
            x,
            base,
        });
    }

    fn fin(self, letra: &impl Letra) -> ImagenCpu {
        letra.pintar(self.w, self.h, &self.trazos)
    }
}

/// Color RGB (0xRRGGBB) a RGBA opaco.
pub fn opaco(rgb: u32) -> u32 {
    (rgb << 8) | 0xFF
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

/// "m:ss" (o "-m:ss" pasado el tiempo).
pub fn formato_tiempo(ms: i64) -> String {
    let neg = ms < 0;
    // Redondear hacia arriba: se ve 0:01 hasta que de verdad llega a cero.
    let s = if neg { (-ms) / 1000 } else { (ms + 999) / 1000 };
    format!("{}{}:{:02}", if neg { "-" } else { "" }, s / 60, s % 60)
}

/// Los gráficos, dibujados con la letra de un sistema.
pub struct Graficos<L: Letra>(pub L);

impl<L: Letra> Graficos<L> {
    fn linea(&self, texto: &str, gruesa: bool, tamano: f32, color: u32) -> Option<Linea> {
        let texto = if texto.is_empty() { " " } else { texto };
        let m = self.0.medir(texto, gruesa, tamano)?;
        Some(Linea {
            texto: texto.to_string(),
            gruesa,
            tamano,
            color,
            ancho: m.ancho,
            asc: m.asc,
            desc: m.desc,
        })
    }

    fn linea_o_error(
        &self,
        texto: &str,
        gruesa: bool,
        tamano: f32,
        color: u32,
    ) -> Result<Linea, String> {
        self.linea(texto, gruesa, tamano, color)
            .ok_or_else(|| "texto inválido".to_string())
    }

    fn mide(&self, t: &str, gruesa: bool, tamano: f32) -> f64 {
        self.0
            .medir(t, gruesa, tamano)
            .map(|m| m.ancho)
            .unwrap_or(0.0)
    }

    /// Parte un texto en líneas que entren en `ancho` píxeles (como máximo `max` líneas, con «…»).
    fn envolver(
        &self,
        texto: &str,
        gruesa: bool,
        tamano: f32,
        ancho: f64,
        max: usize,
    ) -> Vec<String> {
        let mide = |t: &str| self.mide(t, gruesa, tamano);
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

    /// Zócalo: nombre grande sobre una franja de color y el cargo debajo en blanco.
    pub fn zocalo(&self, nombre: &str, cargo: &str, rgb: u32) -> Result<ImagenCpu, String> {
        let n = self.linea_o_error(&nombre.to_uppercase(), true, 58.0, BLANCO)?;
        let c = if cargo.trim().is_empty() {
            None
        } else {
            Some(self.linea_o_error(cargo, false, 34.0, TINTA)?)
        };
        let pad = 28.0;
        let acento = 12.0;
        let (h1, h2) = (84.0, if c.is_some() { 52.0 } else { 0.0 });
        let ancho = n.ancho.max(c.as_ref().map(|c| c.ancho).unwrap_or(0.0)) + 2.0 * pad + acento;
        let ancho = ancho.max(420.0);
        let mut hoja = Hoja::nueva(ancho.ceil() as usize, (h1 + h2) as usize);
        hoja.caja(0.0, 0.0, ancho, h1, opaco(rgb));
        hoja.caja(0.0, 0.0, acento, h1 + h2, 0xFFFFFFFF);
        hoja.caja(acento, 0.0, 4.0, h1 + h2, 0x00000040);
        hoja.escribir(&n, acento + pad, 0.0, h1);
        if let Some(c) = &c {
            hoja.caja(acento, h1, ancho - acento, h2, 0xF4F5F7FF);
            hoja.escribir(c, acento + pad, h1, h2);
        }
        Ok(hoja.fin(&self.0))
    }

    /// Insignia del cintillo ("ÚLTIMA HORA") a la izquierda.
    pub fn insignia(&self, titulo: &str, rgb: u32) -> Result<ImagenCpu, String> {
        let t = self.linea_o_error(&titulo.to_uppercase(), true, 36.0, BLANCO)?;
        let h = ALTO_CINTILLO as f64;
        let w = (t.ancho + 56.0).ceil();
        let mut hoja = Hoja::nueva(w as usize, h as usize);
        hoja.caja(0.0, 0.0, w, h, opaco(rgb));
        hoja.caja(w - 6.0, 0.0, 6.0, h, 0xFFFFFF55);
        hoja.escribir(&t, 25.0, 0.0, h);
        Ok(hoja.fin(&self.0))
    }

    /// Tira de texto del cintillo, repetida para que se pueda desplazar sin cortes.
    /// Devuelve la imagen y el periodo (ancho de una vuelta) en píxeles.
    pub fn tira(&self, texto: &str, visible: f32) -> Result<(ImagenCpu, f32), String> {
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
        let mut l = self.linea_o_error(&unido, false, 36.0, BLANCO)?;
        // Recortar si no cabe en una textura.
        while l.ancho + visible as f64 > MAX_TEXTURA as f64 && unido.chars().count() > 20 {
            let n = unido.chars().count() * 3 / 4;
            unido = unido.chars().take(n).collect::<String>() + "…   ●   ";
            l = self.linea_o_error(&unido, false, 36.0, BLANCO)?;
        }
        let periodo = l.ancho.ceil().max(1.0);
        let copias = ((periodo + visible as f64) / periodo).ceil() as usize + 1;
        let w = (periodo * copias as f64).min(MAX_TEXTURA as f64);
        let h = ALTO_CINTILLO as f64;
        let mut hoja = Hoja::nueva(w as usize, h as usize);
        for i in 0..copias {
            hoja.escribir(&l, i as f64 * periodo, 0.0, h);
        }
        Ok((hoja.fin(&self.0), periodo as f32))
    }

    /// Temporizador: etiqueta en color y el tiempo en grande. Amarillo en los últimos 10 s, rojo al pasarse.
    pub fn temporizador(&self, etiqueta: &str, ms: i64, rgb: u32) -> Result<ImagenCpu, String> {
        let h = 96.0;
        let col_tiempo = if ms <= 0 {
            0xFF4D4DFF
        } else if ms <= 10_000 {
            0xFFD23FFF
        } else {
            BLANCO
        };
        let tiempo = self.linea_o_error(&formato_tiempo(ms), true, 72.0, col_tiempo)?;
        // Ancho fijo para que la capa no cambie de tamaño con cada segundo.
        let molde = self.linea_o_error("-88:88", true, 72.0, BLANCO)?;
        let caja_t = molde.ancho.ceil() + 48.0;
        let et = if etiqueta.trim().is_empty() {
            None
        } else {
            Some(self.linea_o_error(&etiqueta.to_uppercase(), true, 38.0, BLANCO)?)
        };
        let caja_e = et.as_ref().map(|e| e.ancho.ceil() + 48.0).unwrap_or(0.0);
        let w = caja_e + caja_t;
        let mut hoja = Hoja::nueva(w as usize, h as usize);
        if let Some(e) = &et {
            hoja.caja(0.0, 0.0, caja_e, h, opaco(rgb));
            hoja.escribir(e, 24.0, 0.0, h);
        }
        hoja.caja(caja_e, 0.0, caja_t, h, OSCURO);
        let x = caja_e + (caja_t - tiempo.ancho) / 2.0;
        hoja.escribir(&tiempo, x, 0.0, h);
        Ok(hoja.fin(&self.0))
    }

    /// Reloj: etiqueta opcional en color («● EN VIVO») y el tiempo sobre fondo oscuro.
    /// `molde` fija el ancho para que la capa no cambie de tamaño con cada segundo.
    pub fn reloj(
        &self,
        etiqueta: &str,
        tiempo: &str,
        molde: &str,
        rgb: u32,
    ) -> Result<ImagenCpu, String> {
        let h = 84.0;
        let t = self.linea_o_error(tiempo, true, 60.0, BLANCO)?;
        let m = self.linea_o_error(molde, true, 60.0, BLANCO)?;
        let caja_t = m.ancho.max(t.ancho).ceil() + 44.0;
        let et = if etiqueta.is_empty() {
            None
        } else {
            Some(self.linea_o_error(etiqueta, true, 34.0, BLANCO)?)
        };
        let caja_e = et.as_ref().map(|e| e.ancho.ceil() + 40.0).unwrap_or(10.0);
        let w = caja_e + caja_t;
        let mut hoja = Hoja::nueva(w as usize, h as usize);
        hoja.caja(0.0, 0.0, caja_e, h, opaco(rgb));
        if let Some(e) = &et {
            hoja.escribir(e, 20.0, 0.0, h);
        }
        hoja.caja(caja_e, 0.0, caja_t, h, OSCURO);
        let x = caja_e + (caja_t - t.ancho) / 2.0;
        hoja.escribir(&t, x, 0.0, h);
        Ok(hoja.fin(&self.0))
    }

    /// Comentario del chat en pantalla: el nombre en una franja de color y el mensaje debajo.
    pub fn comentario(
        &self,
        autor: &str,
        texto: &str,
        monto: Option<&str>,
        rgb: u32,
    ) -> Result<ImagenCpu, String> {
        let w = 1100.0;
        let pad = 36.0;
        let acento = 12.0;
        let a = self.linea_o_error(autor, true, 42.0, BLANCO)?;
        let m = match monto {
            Some(m) => Some(self.linea_o_error(m, true, 38.0, TINTA)?),
            None => None,
        };
        let ancho_texto = w - 2.0 * pad - acento;
        let lineas = self.envolver(texto, false, 44.0, ancho_texto, 5);
        let (h1, alto_linea) = (80.0, 58.0);
        let h2 = if lineas.is_empty() {
            0.0
        } else {
            lineas.len() as f64 * alto_linea + 36.0
        };
        let mut hoja = Hoja::nueva(w as usize, (h1 + h2) as usize);
        hoja.caja(0.0, 0.0, w, h1, opaco(rgb));
        hoja.caja(0.0, 0.0, acento, h1 + h2, BLANCO);
        hoja.escribir(&a, acento + pad, 0.0, h1);
        if let Some(m) = &m {
            let bw = m.ancho + 36.0;
            hoja.caja(w - bw - 18.0, 14.0, bw, h1 - 28.0, 0xFFD23FFF);
            hoja.escribir(m, w - bw, 14.0, h1 - 28.0);
        }
        if h2 > 0.0 {
            hoja.caja(acento, h1, w - acento, h2, 0xFFFFFFF5);
            for (i, l) in lineas.iter().enumerate() {
                if let Some(l) = self.linea(l, false, 44.0, TINTA) {
                    let y = h1 + 18.0 + i as f64 * alto_linea;
                    hoja.escribir(&l, acento + pad, y, alto_linea);
                }
            }
        }
        Ok(hoja.fin(&self.0))
    }

    /// Encuesta: la pregunta arriba y una barra por opción con su porcentaje.
    pub fn encuesta(
        &self,
        pregunta: &str,
        opciones: &[String],
        votos: &[u32],
        rgb: u32,
    ) -> Result<ImagenCpu, String> {
        let w = 1000.0;
        let pad = 32.0;
        let total: u32 = votos.iter().sum();
        let preg = self.envolver(pregunta, true, 46.0, w - 2.0 * pad, 2);
        let alto_preg = 60.0;
        let h_cab = preg.len().max(1) as f64 * alto_preg + 32.0;
        let h_op = 84.0;
        let sep = 10.0;
        let h_pie = 64.0;
        let n = opciones.len().max(1);
        let h = h_cab + sep + n as f64 * (h_op + sep) + h_pie;
        let mut hoja = Hoja::nueva(w as usize, h as usize);
        hoja.caja(0.0, 0.0, w, h_cab, opaco(rgb));
        for (i, l) in preg.iter().enumerate() {
            if let Some(l) = self.linea(l, true, 46.0, BLANCO) {
                hoja.escribir(&l, pad, 16.0 + i as f64 * alto_preg, alto_preg);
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
            hoja.caja(0.0, y, w, h_op, OSCURO);
            // Barra del porcentaje (color del canal, más suave).
            let barra = (rgb << 8) | 0xB0;
            hoja.caja(0.0, y, w * frac, h_op, barra);
            hoja.caja(0.0, y, 84.0, h_op, opaco(rgb));
            if let Some(num) = self.linea(&(i + 1).to_string(), true, 48.0, BLANCO) {
                hoja.escribir(&num, (84.0 - num.ancho) / 2.0, y, h_op);
            }
            let pct = format!("{:.0} %  ({v})", frac * 100.0);
            let p = self.linea(&pct, true, 38.0, BLANCO);
            let ancho_pct = p.as_ref().map(|p| p.ancho).unwrap_or(0.0);
            let nombre = self.envolver(o, false, 40.0, w - 84.0 - 2.0 * pad - ancho_pct - 20.0, 1);
            if let Some(l) = nombre
                .first()
                .and_then(|t| self.linea(t, false, 40.0, BLANCO))
            {
                hoja.escribir(&l, 84.0 + pad, y, h_op);
            }
            if let Some(p) = p {
                hoja.escribir(&p, w - pad - p.ancho, y, h_op);
            }
        }
        let y = h - h_pie;
        hoja.caja(0.0, y, w, h_pie, OSCURO);
        let lista: Vec<String> = (1..=opciones.len()).map(|i| i.to_string()).collect();
        let pie = format!(
            "Escribe {} en el chat · {total} {}",
            lista.join(", "),
            if total == 1 { "voto" } else { "votos" }
        );
        if let Some(l) = self.linea(&pie, false, 32.0, 0xFFFFFFCC) {
            hoja.escribir(&l, pad, y, h_pie);
        }
        Ok(hoja.fin(&self.0))
    }

    /// Subtítulos: las dos últimas líneas de lo que se va diciendo, sobre una franja oscura.
    pub fn subtitulos(&self, texto: &str) -> Result<ImagenCpu, String> {
        let (w, h) = (ANCHO_SUBTITULOS as f64, ALTO_SUBTITULOS as f64);
        let pad = 36.0;
        let lineas = self.lineas_subtitulos(texto, w - 2.0 * pad);
        let alto_linea = 80.0;
        let mut hoja = Hoja::nueva(w as usize, h as usize);
        let n = lineas.len() as f64;
        if n > 0.0 {
            let bloque = n * alto_linea + 22.0;
            hoja.caja(0.0, h - bloque, w, bloque, 0x000000B8);
            for (i, l) in lineas.iter().enumerate() {
                if let Some(l) = self.linea(l, true, 58.0, BLANCO) {
                    let y = h - bloque + 11.0 + i as f64 * alto_linea;
                    hoja.escribir(&l, (w - l.ancho) / 2.0, y, alto_linea);
                }
            }
        }
        Ok(hoja.fin(&self.0))
    }

    /// Las dos últimas líneas del texto de los subtítulos.
    fn lineas_subtitulos(&self, texto: &str, ancho: f64) -> Vec<String> {
        // Solo hace falta el final (dos líneas): partir todo el texto acumulado sería lento.
        let total = texto.chars().count();
        let cola: String = if total > 240 {
            let t: String = texto.chars().skip(total - 240).collect();
            // Empezar en una palabra entera.
            t.split_once(' ').map(|x| x.1.to_string()).unwrap_or(t)
        } else {
            texto.to_string()
        };
        let mut todas = self.envolver(&cola, true, 58.0, ancho, 1000);
        let desde = todas.len().saturating_sub(2);
        todas.split_off(desde)
    }

    /// Tablero de resultados: título, una barra por candidato (de mayor a menor) y una nota abajo.
    pub fn resultados(
        &self,
        titulo: &str,
        nota: &str,
        filas: &[crate::resultados::Fila],
        en_porcentaje: bool,
    ) -> Result<ImagenCpu, String> {
        use crate::resultados::{miles, porcentajes};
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
        let t = self.linea_o_error(&titulo.to_uppercase(), true, 52.0, BLANCO)?;
        let mut hoja = Hoja::nueva(w as usize, h as usize);
        hoja.caja(0.0, 0.0, w, h_cab, OSCURO);
        hoja.caja(0.0, h_cab - 8.0, w, 8.0, 0xFFD23FFF);
        hoja.escribir(&t, pad, 0.0, h_cab - 8.0);
        // Las barras ocupan el espacio entre el nombre y la cifra.
        let x_barra = 420.0;
        let ancho_barra = w - x_barra - 300.0;
        for (k, i) in orden.iter().enumerate() {
            let f = &filas[*i];
            let p = pct[*i];
            let y = h_cab + sep + k as f64 * (h_fila + sep);
            hoja.caja(0.0, y, w, h_fila, OSCURO);
            hoja.caja(0.0, y, 14.0, h_fila, opaco(f.color));
            let nombre = self.envolver(&f.nombre, true, 40.0, x_barra - pad - 30.0, 1);
            if let Some(l) = nombre
                .first()
                .and_then(|t| self.linea(t, true, 40.0, BLANCO))
            {
                hoja.escribir(&l, pad, y, h_fila);
            }
            hoja.caja(x_barra, y + 26.0, ancho_barra, h_fila - 52.0, 0xFFFFFF22);
            let lleno = ancho_barra * (p / 100.0).clamp(0.0, 1.0);
            hoja.caja(x_barra, y + 26.0, lleno, h_fila - 52.0, opaco(f.color));
            let cifra = format!("{:.1} %", p).replace('.', ",");
            if let Some(l) = self.linea(&cifra, true, 48.0, BLANCO) {
                hoja.escribir(&l, w - pad - l.ancho, y - 12.0, h_fila);
            }
            if !en_porcentaje {
                let votos = format!("{} votos", miles(f.valor));
                if let Some(l) = self.linea(&votos, false, 28.0, 0xFFFFFFB0) {
                    hoja.escribir(&l, w - pad - l.ancho, y + 30.0, h_fila - 20.0);
                }
            }
        }
        if h_nota > 0.0 {
            let y = h - h_nota;
            hoja.caja(0.0, y, w, h_nota, 0x000000C8);
            if let Some(l) = self.linea(nota, false, 32.0, 0xFFFFFFD8) {
                hoja.escribir(&l, pad, y, h_nota);
            }
        }
        Ok(hoja.fin(&self.0))
    }

    /// Texto de la pantalla de espera: título arriba, una raya del color y el tiempo grande.
    pub fn cuenta(&self, titulo: &str, ms: i64, rgb: u32) -> Result<ImagenCpu, String> {
        let ms = ms.max(0);
        let t = self.linea_o_error(&titulo.to_uppercase(), true, 84.0, BLANCO)?;
        let tiempo = self.linea_o_error(&formato_tiempo(ms), true, 300.0, BLANCO)?;
        // Ancho fijo para que no cambie de tamaño con cada segundo.
        let molde = self.linea_o_error("88:88", true, 300.0, BLANCO)?;
        let w = t.ancho.max(molde.ancho) + 120.0;
        let (h_t, raya, h_n) = (120.0, 10.0, 330.0);
        let h = h_t + 40.0 + raya + h_n;
        let mut hoja = Hoja::nueva(w.ceil() as usize, h as usize);
        hoja.escribir(&t, (w - t.ancho) / 2.0, 0.0, h_t);
        hoja.caja((w - 220.0) / 2.0, h_t + 20.0, 220.0, raya, opaco(rgb));
        let y = h_t + 40.0 + raya;
        hoja.escribir(&tiempo, (w - tiempo.ancho) / 2.0, y, h_n);
        Ok(hoja.fin(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Letra de prueba: cada carácter mide medio tamaño; guarda los trazos pintados.
    #[derive(Default)]
    struct Fija(RefCell<Vec<Trazo>>);

    impl Letra for Fija {
        fn medir(&self, texto: &str, _gruesa: bool, tamano: f32) -> Option<Medida> {
            Some(Medida {
                ancho: texto.chars().count() as f64 * tamano as f64 * 0.5,
                asc: tamano as f64 * 0.8,
                desc: tamano as f64 * 0.2,
            })
        }
        fn pintar(&self, w: usize, h: usize, trazos: &[Trazo]) -> ImagenCpu {
            *self.0.borrow_mut() = trazos.to_vec();
            ImagenCpu {
                ancho: w,
                alto: h,
                bgra: vec![0; w * h * 4],
            }
        }
    }

    fn textos(g: &Graficos<Fija>) -> Vec<String> {
        g.0 .0
            .borrow()
            .iter()
            .filter_map(|t| match t {
                Trazo::Texto { texto, .. } => Some(texto.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn formato() {
        assert_eq!(formato_tiempo(90_000), "1:30");
        assert_eq!(formato_tiempo(500), "0:01");
        assert_eq!(formato_tiempo(0), "0:00");
        assert_eq!(formato_tiempo(-5_400), "-0:05");
    }

    #[test]
    fn texto_centrado_en_su_franja() {
        let mut h = Hoja::nueva(100, 100);
        let l = Linea {
            texto: "a".into(),
            gruesa: true,
            tamano: 10.0,
            color: BLANCO,
            ancho: 5.0,
            asc: 8.0,
            desc: 2.0,
        };
        h.escribir(&l, 0.0, 20.0, 30.0);
        // Franja 20..50, texto de 10 de alto: arriba en 30, base en 38.
        match &h.trazos[0] {
            Trazo::Texto { base, .. } => assert_eq!(*base, 38.0),
            t => panic!("{t:?}"),
        }
    }

    #[test]
    fn zocalo_en_mayusculas_y_ancho_minimo() {
        let g = Graficos(Fija::default());
        let i = g.zocalo("ana", "Senadora", 0xC8102E).unwrap();
        assert_eq!((i.ancho, i.alto), (420, 136));
        assert_eq!(textos(&g), vec!["ANA", "Senadora"]);
        let i = g.zocalo("ana", " ", 0xC8102E).unwrap();
        assert_eq!(i.alto, 84);
    }

    #[test]
    fn temporizador_con_ancho_fijo() {
        let g = Graficos(Fija::default());
        let a = g.temporizador("A", 5_000, 0).unwrap();
        let b = g.temporizador("A", 600_000, 0).unwrap();
        assert_eq!(a.ancho, b.ancho);
        // Últimos 10 s en amarillo.
        let amarillo = g.0 .0.borrow().iter().any(
            |t| matches!(t, Trazo::Texto { texto, color: 0xFFD23FFF, .. } if texto == "10:00"),
        );
        assert!(!amarillo);
        g.temporizador("A", 5_000, 0).unwrap();
        assert!(g.0 .0.borrow().iter().any(|t| {
            matches!(t, Trazo::Texto { texto, color: 0xFFD23FFF, .. } if texto == "0:05")
        }));
    }

    #[test]
    fn envolver_parte_y_corta() {
        let g = Graficos(Fija::default());
        // 10 px por carácter con tamaño 20.
        let l = g.envolver("uno dos tres cuatro", false, 20.0, 80.0, 10);
        assert_eq!(l, vec!["uno dos", "tres", "cuatro"]);
        let l = g.envolver("uno dos tres cuatro", false, 20.0, 80.0, 2);
        assert_eq!(l, vec!["uno dos", "tres…"]);
        let l = g.envolver("abcdefghijkl", false, 20.0, 50.0, 2);
        assert_eq!(l, vec!["abcde"]);
    }

    #[test]
    fn subtitulos_solo_las_dos_ultimas_lineas() {
        let g = Graficos(Fija::default());
        let ancho = 58.0 * 0.5 * 10.0; // 10 caracteres
        let l = g.lineas_subtitulos("aaaa bbbb cccc dddd eeee", ancho);
        assert_eq!(l, vec!["cccc dddd", "eeee"]);
        g.subtitulos("").unwrap();
        assert!(g.0 .0.borrow().is_empty());
    }

    #[test]
    fn tira_se_repite_para_desplazar() {
        let g = Graficos(Fija::default());
        let (i, periodo) = g.tira("Hola | Chao", ANCHO_CINTILLO).unwrap();
        let unido = "Hola   ●   Chao   ●   ";
        assert_eq!(periodo, (unido.chars().count() as f32 * 18.0).ceil());
        assert!(i.ancho as f32 >= periodo + ANCHO_CINTILLO);
        assert!(textos(&g).iter().all(|t| t == unido));
    }

    #[test]
    fn encuesta_con_porcentajes() {
        let g = Graficos(Fija::default());
        g.encuesta("¿Quién?", &["A".into(), "B".into()], &[3, 1], 0x0A3D91)
            .unwrap();
        let t = textos(&g);
        assert!(t.contains(&"75 %  (3)".to_string()));
        assert!(t.contains(&"Escribe 1, 2 en el chat · 4 votos".to_string()));
    }

    #[test]
    fn liso_premultiplicado() {
        assert_eq!(liso(0xFF000080).bgra, vec![0, 0, 128, 128]);
    }
}
