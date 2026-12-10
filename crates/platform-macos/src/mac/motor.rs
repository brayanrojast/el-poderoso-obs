//! Motor: mantiene vivas las fuentes de todas las escenas, compone a ritmo fijo y alimenta encoders y salidas.

use super::audio::{EntradaMedia, MotorAudio};
use super::camara::SesionAv;
use super::compositor::{CapaDibujo, Compositor, Lienzo as LienzoGpu, OrigenCapa, ParamCroma};
use super::encoder_video::EncoderVideo;
use super::entrada_audio::EntradaAudio;
use super::gpu::Gpu;
use super::graficos;
use super::navegador::{self, BuzonChat, Navegador};
use super::pantalla::Captura;
use super::presentacion::Presentacion;
use super::ranura::Ranura;
use super::texturas::{self, ImagenCpu};
use super::video::{AccionVideo, EstadoVideo, Video};
use obs_core::clock::{Reloj, RitmoFijo};
use obs_core::media::Paquete;
use obs_core::proyecto::{
    Ajustes, Destino, Filtros, Forma, Fuente, Lienzo, ModoReloj, Proyecto, Rect, Transicion,
};
use obs_core::publisher::{self, Estadisticas, ParametrosDestino};
use obs_core::recorder::{self, EstadoGrabacion};
use obs_core::salidas::Distribuidor;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Identidad de una fuente: dos capas con la misma clave comparten la captura.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ClaveFuente {
    Pantalla(u32),
    Ventana(u32),
    Camara(String),
    Imagen(String),
    Texto {
        texto: String,
        tamano: u32,
        color: u32,
        fondo: Option<u32>,
    },
    Navegador(UrlPrivada, u32, u32, String),
    Presentacion(String),
    Zocalo(String, String, u32),
    Cintillo(String, String, u32, u32),
    Temporizador(u64, String, u32, u32),
    Cuenta(u64, String, u32, u32),
    Video(String),
    Comentario(String, String, Option<String>, u32),
    Encuesta(u64, String, Vec<String>, u32),
    Reloj(ModoReloj, u32),
    Subtitulos,
    /// Título, nota, filas (nombre, valor en bits, color) y si son porcentajes.
    Resultados(String, String, Vec<(String, u64, u32)>, bool),
}

/// URL que no se muestra completa en los logs (lleva tokens de alertas o chat).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct UrlPrivada(pub String);

impl std::fmt::Debug for UrlPrivada {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/…", navegador::dominio(&self.0))
    }
}

impl ClaveFuente {
    pub fn de(f: &Fuente) -> ClaveFuente {
        match f {
            Fuente::Pantalla { display_id, .. } => ClaveFuente::Pantalla(*display_id),
            Fuente::Ventana { window_id, .. } => ClaveFuente::Ventana(*window_id),
            Fuente::Camara { device_id, .. } => ClaveFuente::Camara(device_id.clone()),
            Fuente::Imagen { ruta } => ClaveFuente::Imagen(ruta.clone()),
            Fuente::Texto {
                texto,
                tamano,
                color,
                fondo,
            } => ClaveFuente::Texto {
                texto: texto.clone(),
                tamano: (*tamano * 10.0) as u32,
                color: *color,
                fondo: *fondo,
            },
            Fuente::Navegador {
                url,
                ancho,
                alto,
                css,
            } => ClaveFuente::Navegador(UrlPrivada(url.clone()), *ancho, *alto, css.clone()),
            Fuente::Presentacion { ruta, .. } => ClaveFuente::Presentacion(ruta.clone()),
            Fuente::Zocalo {
                nombre,
                cargo,
                color,
            } => ClaveFuente::Zocalo(nombre.clone(), cargo.clone(), *color),
            Fuente::Cintillo {
                titulo,
                texto,
                color,
                velocidad,
            } => ClaveFuente::Cintillo(titulo.clone(), texto.clone(), *color, *velocidad),
            Fuente::Temporizador {
                id,
                etiqueta,
                segundos,
                color,
            } => ClaveFuente::Temporizador(*id, etiqueta.clone(), *segundos, *color),
            Fuente::Cuenta {
                id,
                titulo,
                segundos,
                color,
                ..
            } => ClaveFuente::Cuenta(*id, titulo.clone(), *segundos, *color),
            Fuente::Video { ruta } => ClaveFuente::Video(ruta.clone()),
            Fuente::Subtitulos {} => ClaveFuente::Subtitulos,
            Fuente::Resultados {
                titulo,
                nota,
                filas,
                en_porcentaje,
            } => ClaveFuente::Resultados(
                titulo.clone(),
                nota.clone(),
                filas
                    .iter()
                    .map(|f| (f.nombre.clone(), f.valor.to_bits(), f.color))
                    .collect(),
                *en_porcentaje,
            ),
            Fuente::Reloj { modo, color } => ClaveFuente::Reloj(*modo, *color),
            Fuente::Comentario {
                autor,
                texto,
                monto,
                color,
            } => ClaveFuente::Comentario(autor.clone(), texto.clone(), monto.clone(), *color),
            Fuente::Encuesta {
                id,
                pregunta,
                opciones,
                color,
            } => ClaveFuente::Encuesta(*id, pregunta.clone(), opciones.clone(), *color),
        }
    }
}

enum Viva {
    Captura(Captura),
    Av(SesionAv),
    Imagen(Arc<ImagenCpu>),
    Navegador(Navegador),
    Presentacion(Presentacion),
    Cintillo(Cintillo),
    /// Temporizador: id, etiqueta, segundos, color y la última imagen dibujada.
    Temporizador(
        u64,
        String,
        u32,
        u32,
        Mutex<Option<(String, Arc<ImagenCpu>)>>,
    ),
    /// Pantalla de espera a pantalla completa.
    Cuenta(CuentaViva),
    Video(Video),
    /// Subtítulos: último texto dibujado.
    Subtitulos(Mutex<Option<(String, Arc<ImagenCpu>)>>),
    /// Reloj: modo, color y la última imagen dibujada.
    Reloj(ModoReloj, u32, Mutex<Option<(String, Arc<ImagenCpu>)>>),
    /// Encuesta: id, pregunta, opciones, color y la última imagen (con los votos que dibuja).
    Encuesta(
        u64,
        String,
        Vec<String>,
        u32,
        Mutex<Option<(Vec<u32>, Arc<ImagenCpu>)>>,
    ),
    /// GIF animado: cuadros con su duración, y cuándo empezó.
    Animada(Vec<(Arc<ImagenCpu>, f32)>, f32, std::time::Instant),
}

struct Cintillo {
    fondo: Arc<ImagenCpu>,
    insignia: Arc<ImagenCpu>,
    tira: Arc<ImagenCpu>,
    periodo: f32,
    velocidad: f32,
    inicio: std::time::Instant,
}

impl Cintillo {
    fn nuevo(titulo: &str, texto: &str, color: u32, velocidad: u32) -> Result<Cintillo, String> {
        let insignia = graficos::insignia(titulo, color)?;
        let visible = graficos::ANCHO_CINTILLO - insignia.ancho as f32;
        let (tira, periodo) = graficos::tira(texto, visible)?;
        Ok(Cintillo {
            fondo: Arc::new(graficos::fondo_cintillo()),
            insignia: Arc::new(insignia),
            tira: Arc::new(tira),
            periodo,
            velocidad: velocidad.clamp(20, 600) as f32,
            inicio: std::time::Instant::now(),
        })
    }

    /// Fondo, insignia a la izquierda y el texto que se desplaza, dentro de `r` (x, y, w, h).
    fn partes(&self, r: [f32; 4], opacidad: f32) -> Vec<CapaDibujo> {
        let fi = self.insignia.ancho as f32 / graficos::ANCHO_CINTILLO;
        let visible = graficos::ANCHO_CINTILLO - self.insignia.ancho as f32;
        let desplazado = (self.inicio.elapsed().as_secs_f32() * self.velocidad) % self.periodo;
        let ancho_tira = self.tira.ancho.max(1) as f32;
        let parte = |img: &Arc<ImagenCpu>, rect: [f32; 4], uv: [f32; 4]| CapaDibujo {
            origen: OrigenCapa::Imagen(img.clone()),
            rect,
            uv,
            opacidad,
            croma: ParamCroma::default(),
        };
        let completo = [0.0, 0.0, 1.0, 1.0];
        vec![
            parte(&self.fondo, r, completo),
            parte(
                &self.tira,
                [r[0] + r[2] * fi, r[1], r[2] * (1.0 - fi), r[3]],
                [desplazado / ancho_tira, 0.0, visible / ancho_tira, 1.0],
            ),
            parte(&self.insignia, [r[0], r[1], r[2] * fi, r[3]], completo),
        ]
    }
}

struct CuentaViva {
    id: u64,
    titulo: String,
    segundos: u32,
    color: u32,
    fondo: Arc<ImagenCpu>,
    /// Último texto dibujado (se redibuja una vez por segundo).
    texto: Mutex<Option<(String, Arc<ImagenCpu>)>>,
}

/// Estado de un temporizador de debate.
#[derive(Clone, Copy)]
struct EstadoReloj {
    duracion_ms: i64,
    /// Tiempo restante al pausar (o al iniciar el tramo en curso).
    restante_ms: i64,
    desde: Option<std::time::Instant>,
}

impl EstadoReloj {
    fn nuevo(segundos: u32) -> EstadoReloj {
        let ms = segundos as i64 * 1000;
        EstadoReloj {
            duracion_ms: ms,
            restante_ms: ms,
            desde: None,
        }
    }

    fn restante(&self) -> i64 {
        self.restante_ms
            - self
                .desde
                .map(|d| d.elapsed().as_millis() as i64)
                .unwrap_or(0)
    }
}

/// Qué hacer con un temporizador.
pub enum AccionReloj {
    /// Iniciar o pausar.
    Alternar,
    Reiniciar,
    /// Sumar (o restar) segundos.
    Sumar(i64),
}

/// Cuadro de una animación según el tiempo (en bucle).
fn cuadro(
    cuadros: &[(Arc<ImagenCpu>, f32)],
    total: f32,
    inicio: std::time::Instant,
) -> Option<Arc<ImagenCpu>> {
    let mut t = inicio.elapsed().as_secs_f32() % total.max(0.01);
    for (img, d) in cuadros {
        if t < *d {
            return Some(img.clone());
        }
        t -= d;
    }
    cuadros.last().map(|c| c.0.clone())
}

/// Estado de una fuente para la interfaz.
#[derive(Clone)]
pub struct InfoFuente {
    pub error: Option<String>,
    pub aspecto: Option<f32>,
    /// Páginas, si es una presentación.
    pub paginas: Option<usize>,
}

#[derive(Default)]
struct Fuentes {
    vivas: HashMap<ClaveFuente, Viva>,
    /// Último error de cada fuente y cuándo pasó (para no reintentar sin pausa).
    errores: HashMap<ClaveFuente, (String, std::time::Instant)>,
    /// Temporizadores por id (sobreviven aunque la capa se recree).
    relojes: HashMap<u64, EstadoReloj>,
    /// Entrada de audio de los videos (se fija al crear el motor).
    media: Option<Arc<EntradaMedia>>,
    /// Donde los chats dejan los mensajes que leen.
    chat: Arc<BuzonChat>,
    /// Votos de cada encuesta (por id).
    votos: HashMap<u64, Vec<u32>>,
    /// Video del stinger y su ruta.
    stinger: Option<(String, Video)>,
    /// Desde cuándo se está transmitiendo (para el reloj «EN VIVO»).
    en_vivo_desde: Option<std::time::Instant>,
}

impl Fuentes {
    /// Milisegundos que le quedan a un reloj (o su duración si nunca arrancó).
    fn ms_reloj(&self, id: u64, segundos: u32) -> i64 {
        self.relojes
            .get(&id)
            .filter(|r| r.duracion_ms == segundos as i64 * 1000)
            .map(|r| r.restante())
            .unwrap_or(segundos as i64 * 1000)
    }

    fn texto_cuenta(&self, c: &CuentaViva) -> Option<Arc<ImagenCpu>> {
        let ms = self.ms_reloj(c.id, c.segundos);
        let clave = graficos::formato_tiempo(ms.max(0));
        let mut g = c.texto.lock().ok()?;
        if g.as_ref().map(|x| x.0 != clave).unwrap_or(true) {
            let img = graficos::cuenta(&c.titulo, ms, c.color).ok()?;
            *g = Some((clave, Arc::new(img)));
        }
        g.as_ref().map(|x| x.1.clone())
    }

    /// Fondo a pantalla completa y el texto centrado, dentro de `r`.
    fn partes_cuenta(
        &self,
        c: &CuentaViva,
        r: [f32; 4],
        opacidad: f32,
        aspecto_lienzo: f32,
    ) -> Vec<CapaDibujo> {
        let parte = |img: Arc<ImagenCpu>, rect: [f32; 4]| CapaDibujo {
            origen: OrigenCapa::Imagen(img),
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            opacidad,
            croma: ParamCroma::default(),
        };
        let mut v = vec![parte(c.fondo.clone(), r)];
        if let Some(t) = self.texto_cuenta(c) {
            let a = t.ancho as f32 / t.alto.max(1) as f32;
            let mut w = r[2] * 0.62;
            let mut h = w * aspecto_lienzo / a;
            if h > r[3] * 0.8 {
                h = r[3] * 0.8;
                w = h * a / aspecto_lienzo;
            }
            v.push(parte(
                t,
                [r[0] + (r[2] - w) / 2.0, r[1] + (r[3] - h) / 2.0, w, h],
            ));
        }
        v
    }

    fn origen(&self, c: &ClaveFuente, pagina: u32) -> Option<OrigenCapa> {
        match self.vivas.get(c)? {
            Viva::Presentacion(p) => p.imagen(pagina as usize).map(OrigenCapa::Imagen),
            Viva::Animada(cs, total, inicio) => cuadro(cs, *total, *inicio).map(OrigenCapa::Imagen),
            Viva::Captura(x) => x.ranura.tomar().map(OrigenCapa::Pixel),
            Viva::Av(x) => x.ranura.tomar().map(OrigenCapa::Pixel),
            Viva::Imagen(i) => Some(OrigenCapa::Imagen(i.clone())),
            Viva::Navegador(n) => n.imagen().map(OrigenCapa::Imagen),
            Viva::Cintillo(c) => Some(OrigenCapa::Imagen(c.tira.clone())),
            Viva::Cuenta(c) => self.texto_cuenta(c).map(OrigenCapa::Imagen),
            Viva::Video(v) => v.cuadro().map(OrigenCapa::Pixel),
            Viva::Reloj(modo, color, cache) => {
                let (etiqueta, tiempo, molde, rgb) = match modo {
                    ModoReloj::EnVivo => match self.en_vivo_desde {
                        Some(d) => (
                            "● EN VIVO",
                            obs_core::hora::duracion(d.elapsed().as_millis() as u64),
                            "8:88:88",
                            *color,
                        ),
                        None => ("● SIN TRANSMITIR", "0:00".to_string(), "8:88:88", 0x555A66),
                    },
                    ModoReloj::Hora12 | ModoReloj::Hora24 => {
                        let unix = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        let desfase =
                            objc2_foundation::NSTimeZone::localTimeZone().secondsFromGMT() as i64;
                        let doce = *modo == ModoReloj::Hora12;
                        let molde = if doce { "88:88 p. m." } else { "88:88" };
                        (
                            "",
                            obs_core::hora::hora(unix + desfase, doce),
                            molde,
                            *color,
                        )
                    }
                };
                let clave = format!("{etiqueta}{tiempo}");
                let mut g = cache.lock().ok()?;
                if g.as_ref().map(|c| c.0 != clave).unwrap_or(true) {
                    let img = graficos::reloj(etiqueta, &tiempo, molde, rgb).ok()?;
                    *g = Some((clave, Arc::new(img)));
                }
                g.as_ref().map(|c| OrigenCapa::Imagen(c.1.clone()))
            }
            Viva::Subtitulos(cache) => {
                let texto = super::subtitulos::texto();
                if texto.trim().is_empty() {
                    return None;
                }
                let mut g = cache.lock().ok()?;
                if g.as_ref().map(|c| c.0 != texto).unwrap_or(true) {
                    let img = graficos::subtitulos(&texto).ok()?;
                    *g = Some((texto, Arc::new(img)));
                }
                g.as_ref().map(|c| OrigenCapa::Imagen(c.1.clone()))
            }
            Viva::Encuesta(id, pregunta, opciones, color, cache) => {
                let votos = self
                    .votos
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| vec![0; opciones.len()]);
                let mut g = cache.lock().ok()?;
                if g.as_ref().map(|c| c.0 != votos).unwrap_or(true) {
                    let img = graficos::encuesta(pregunta, opciones, &votos, *color).ok()?;
                    *g = Some((votos, Arc::new(img)));
                }
                g.as_ref().map(|c| OrigenCapa::Imagen(c.1.clone()))
            }
            Viva::Temporizador(id, etiqueta, segundos, color, cache) => {
                let ms = self.ms_reloj(*id, *segundos);
                let clave = format!("{}{}", graficos::formato_tiempo(ms), ms <= 10_000);
                let mut g = cache.lock().ok()?;
                if g.as_ref().map(|c| c.0 != clave).unwrap_or(true) {
                    let img = graficos::temporizador(etiqueta, ms, *color).ok()?;
                    *g = Some((clave, Arc::new(img)));
                }
                g.as_ref().map(|c| OrigenCapa::Imagen(c.1.clone()))
            }
        }
    }

    fn aspecto(&self, c: &ClaveFuente) -> Option<f32> {
        match self.vivas.get(c)? {
            Viva::Captura(x) => x.ranura.aspecto(),
            Viva::Av(x) => x.ranura.aspecto(),
            Viva::Imagen(i) => Some(i.ancho as f32 / i.alto.max(1) as f32),
            Viva::Navegador(n) => Some(n.aspecto()),
            Viva::Presentacion(p) => Some(p.aspecto()),
            Viva::Animada(cs, _, _) => cs
                .first()
                .map(|(i, _)| i.ancho as f32 / i.alto.max(1) as f32),
            Viva::Cintillo(_) => Some(graficos::ANCHO_CINTILLO / graficos::ALTO_CINTILLO),
            Viva::Cuenta(_) => Some(16.0 / 9.0),
            Viva::Video(v) => v.aspecto(),
            Viva::Subtitulos(_) => Some(graficos::ANCHO_SUBTITULOS / graficos::ALTO_SUBTITULOS),
            Viva::Encuesta(_, _, _, _, cache) => cache
                .lock()
                .ok()?
                .as_ref()
                .map(|(_, i)| i.ancho as f32 / i.alto.max(1) as f32),
            Viva::Reloj(_, _, cache) => cache
                .lock()
                .ok()?
                .as_ref()
                .map(|(_, i)| i.ancho as f32 / i.alto.max(1) as f32),
            Viva::Temporizador(_, _, _, _, cache) => cache
                .lock()
                .ok()?
                .as_ref()
                .map(|(_, i)| i.ancho as f32 / i.alto.max(1) as f32),
        }
    }
}

/// Capa lista para un lienzo: fuente, posición, filtros y opacidad.
type CapasLienzo = Vec<(ClaveFuente, Rect, Filtros, f32, u32)>;

/// El cuadro actual del stinger cubriendo todo el lienzo (recorta lo que sobra, sin estirar).
fn stinger_encima(g: &Fuentes, activo: bool, aspecto_lienzo: f32) -> Option<CapaDibujo> {
    if !activo {
        return None;
    }
    let v = &g.stinger.as_ref()?.1;
    let pb = v.cuadro()?;
    let a = v.aspecto().unwrap_or(aspecto_lienzo);
    let uv = if a > aspecto_lienzo {
        let du = aspecto_lienzo / a;
        [(1.0 - du) / 2.0, 0.0, du, 1.0]
    } else {
        let dv = a / aspecto_lienzo;
        [0.0, (1.0 - dv) / 2.0, 1.0, dv]
    };
    // Videos con transparencia: CoreVideo los entrega con alfa sin premultiplicar,
    // salvo que el cuadro diga lo contrario.
    let premultiplicado = unsafe {
        pb.0.attachment(
            objc2_core_video::kCVImageBufferAlphaChannelModeKey,
            std::ptr::null_mut(),
        )
    }
    .and_then(|v| v.downcast::<objc2_core_foundation::CFString>().ok())
    .map(|s| *s == *unsafe { objc2_core_video::kCVImageBufferAlphaChannelMode_PremultipliedAlpha })
    .unwrap_or(false);
    Some(CapaDibujo {
        origen: OrigenCapa::Pixel(pb),
        rect: [0.0, 0.0, 1.0, 1.0],
        uv,
        opacidad: 1.0,
        croma: ParamCroma {
            premultiplicar: if premultiplicado { 0.0 } else { 1.0 },
            ..Default::default()
        },
    })
}

/// Parámetros de croma para la GPU.
fn croma_de(f: &Filtros) -> ParamCroma {
    let rgb = |c: u32| {
        [
            ((c >> 16) & 0xFF) as f32 / 255.0,
            ((c >> 8) & 0xFF) as f32 / 255.0,
            (c & 0xFF) as f32 / 255.0,
        ]
    };
    let borde = if f.borde.is_finite() {
        f.borde.clamp(0.0, 40.0)
    } else {
        0.0
    };
    let tipo = match f.forma {
        Forma::Rectangulo => 1.0,
        Forma::Redondeada => 2.0,
        Forma::Circulo => 3.0,
    };
    let con_forma = f.forma != Forma::Rectangulo || borde > 0.0;
    let [br, bg, bb] = rgb(f.borde_color);
    let base = ParamCroma {
        borde: [br, bg, bb, borde],
        forma: [tipo, 0.0, 0.0, if con_forma { 1.0 } else { 0.0 }],
        ..Default::default()
    };
    if !f.croma {
        return base;
    }
    let c = f.croma_color;
    ParamCroma {
        borde: base.borde,
        forma: base.forma,
        color: [
            ((c >> 16) & 0xFF) as f32 / 255.0,
            ((c >> 8) & 0xFF) as f32 / 255.0,
            (c & 0xFF) as f32 / 255.0,
            1.0,
        ],
        similitud: f.croma_similitud.clamp(0.0, 1.0),
        suavidad: f.croma_suavidad.clamp(0.0, 1.0),
        ..Default::default()
    }
}

struct CapaRender {
    clave: ClaveFuente,
    horizontal: Rect,
    vertical: Rect,
    filtros: Filtros,
    /// Página de una presentación (0 si no es una).
    pagina: u32,
}

struct Escenario {
    capas: Vec<CapaRender>,
    /// Capas de la escena anterior mientras dura el fundido.
    previas: Vec<CapaRender>,
    escena_id: u64,
    /// Inicio y duración (ms) del fundido en curso.
    fundido: Option<(std::time::Instant, u32)>,
    /// Stinger en curso: inicio, momento del cambio de escena y duración (ms).
    stinger: Option<(std::time::Instant, u32, u32)>,
    ajustes: Ajustes,
}

impl Escenario {
    /// Avanza el fundido y devuelve las capas de un lienzo con su opacidad.
    /// El tercer valor dice si hay que dibujar el stinger encima.
    fn capas_de(&mut self) -> (CapasLienzo, CapasLienzo, bool) {
        if let Some((inicio, corte, dur)) = self.stinger {
            let ms = inicio.elapsed().as_millis() as u32;
            if ms >= dur.max(corte) {
                self.stinger = None;
                self.previas.clear();
            } else {
                // Antes del corte se ve la escena anterior; después, la nueva. El stinger tapa el cambio.
                if ms >= corte {
                    self.previas.clear();
                }
                let fuente = if ms < corte {
                    &self.previas
                } else {
                    &self.capas
                };
                let lista = |vertical: bool| -> CapasLienzo {
                    fuente
                        .iter()
                        .map(|c| {
                            let r = if vertical { c.vertical } else { c.horizontal };
                            (c.clave.clone(), r, c.filtros, 1.0, c.pagina)
                        })
                        .collect()
                };
                return (lista(false), lista(true), true);
            }
        }
        let t = match self.fundido {
            Some((inicio, ms)) => inicio.elapsed().as_secs_f32() * 1000.0 / ms.max(1) as f32,
            None => 1.0,
        };
        if t >= 1.0 {
            self.fundido = None;
            self.previas.clear();
        }
        let t = t.clamp(0.0, 1.0);
        // La escena nueva aparece encima; la anterior se va en el último tramo.
        let op_previa = ((1.0 - t) / 0.3).min(1.0);
        let lista = |vertical: bool| -> CapasLienzo {
            self.previas
                .iter()
                .map(|c| (c, op_previa))
                .chain(self.capas.iter().map(|c| (c, t)))
                .map(|(c, op)| {
                    let r = if vertical { c.vertical } else { c.horizontal };
                    (c.clave.clone(), r, c.filtros, op, c.pagina)
                })
                .collect()
        };
        (lista(false), lista(true), false)
    }
}

struct Encoders {
    h: Option<EncoderVideo>,
    v: Option<EncoderVideo>,
}

/// Estadísticas del motor para la interfaz.
#[derive(Default)]
pub struct EstadoMotor {
    pub fps_real: AtomicU32,
    pub ms_frame: AtomicU32,
    /// Frame más lento del último segundo (ms).
    pub ms_max: AtomicU32,
    /// Mayor atraso al despertar para un frame en el último segundo (ms): si es alto, macOS
    /// está frenando el hilo (no es la GPU).
    pub atraso_max: AtomicU32,
    /// Peor tiempo del último segundo por etapa (ms): fuentes, subir imágenes, GPU, encoder.
    pub etapas_max: [AtomicU32; 4],
    pub frames_perdidos: AtomicU64,
    pub frames: AtomicU64,
    pub hardware: AtomicBool,
    /// Se llama con cada frame compuesto (la interfaz redibuja la vista previa solo entonces).
    #[allow(clippy::type_complexity)]
    pub aviso_frame: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

pub struct DestinoVivo {
    pub destino: Destino,
    pub stats: Arc<Estadisticas>,
    id_suscripcion: u64,
}

pub struct Motor {
    reloj: Reloj,
    pub gpu_nombre: String,
    pub audio: MotorAudio,
    entrada_mic: Arc<Mutex<EntradaAudio>>,
    entrada_sistema: Arc<Mutex<EntradaAudio>>,
    mic: Mutex<Option<SesionAv>>,
    sistema: Mutex<Option<Captura>>,
    pub error_mic: Mutex<Option<String>>,
    pub error_sistema: Mutex<Option<String>>,
    fuentes: Arc<Mutex<Fuentes>>,
    escenario: Arc<Mutex<Escenario>>,
    encoders: Arc<Mutex<Encoders>>,
    dist_h: Arc<Mutex<Distribuidor>>,
    dist_v: Arc<Mutex<Distribuidor>>,
    pub preview_h: Arc<Ranura>,
    pub preview_v: Arc<Ranura>,
    pub estado: Arc<EstadoMotor>,
    pub destinos: Mutex<Vec<DestinoVivo>>,
    pub grabacion: Mutex<Option<(PathBuf, Arc<EstadoGrabacion>, u64)>>,
    /// Se suelta al destruir el motor: así termina el hilo de fuentes.
    tx_fuentes: Option<mpsc::Sender<Vec<ClaveFuente>>>,
    detener: Arc<AtomicBool>,
    hilos: Vec<std::thread::JoinHandle<()>>,
    /// Retraso de seguridad configurado (se aplica al empezar a transmitir).
    retraso_s: AtomicU32,
    /// Retraso con que empezó la transmisión en curso.
    retraso_vivo: AtomicU32,
    control_retraso: Arc<obs_core::retraso::ControlRetraso>,
}

impl Motor {
    pub fn nuevo(ajustes: &Ajustes) -> Result<Motor, String> {
        let reloj = Reloj::nuevo();
        sin_reposo();
        let gpu =
            Arc::new(Gpu::nueva(ajustes.gpu_dedicada).ok_or("No hay GPU compatible con Metal")?);
        let gpu_nombre = gpu.nombre();
        let compositor = Compositor::nuevo(gpu.clone())?;
        let (audio, entrada_mic, entrada_sistema, entrada_media) = MotorAudio::nuevo(reloj);
        audio.control.vol_mic.poner(if ajustes.mic_silenciado {
            0.0
        } else {
            ajustes.vol_mic
        });
        audio
            .control
            .vol_sistema
            .poner(if ajustes.sistema_silenciado {
                0.0
            } else {
                ajustes.vol_sistema
            });
        audio
            .bitrate_kbps
            .store(ajustes.audio_kbps, Ordering::Relaxed);

        let fuentes = Arc::new(Mutex::new(Fuentes {
            media: Some(entrada_media),
            ..Fuentes::default()
        }));
        let escenario = Arc::new(Mutex::new(Escenario {
            capas: vec![],
            previas: vec![],
            escena_id: 0,
            fundido: None,
            stinger: None,
            ajustes: ajustes.clone(),
        }));
        let encoders = Arc::new(Mutex::new(Encoders { h: None, v: None }));
        let preview_h = Arc::new(Ranura::default());
        let preview_v = Arc::new(Ranura::default());
        let estado = Arc::new(EstadoMotor::default());
        let detener = Arc::new(AtomicBool::new(false));

        let (tx_fuentes, rx_fuentes) = mpsc::channel::<Vec<ClaveFuente>>();
        let f2 = fuentes.clone();
        let e2 = escenario.clone();
        let hilo_fuentes = std::thread::Builder::new()
            .name("fuentes".into())
            .spawn(move || hilo_fuentes(rx_fuentes, f2, e2))
            .map_err(|e| e.to_string())?;

        let (f3, e3, enc3, ph, pv, est3, d3) = (
            fuentes.clone(),
            escenario.clone(),
            encoders.clone(),
            preview_h.clone(),
            preview_v.clone(),
            estado.clone(),
            detener.clone(),
        );
        let hilo_video = std::thread::Builder::new()
            .name("compositor".into())
            .spawn(move || hilo_compositor(reloj, compositor, f3, e3, enc3, ph, pv, est3, d3))
            .map_err(|e| e.to_string())?;

        Ok(Motor {
            reloj,
            gpu_nombre,
            audio,
            entrada_mic,
            entrada_sistema,
            mic: Mutex::new(None),
            sistema: Mutex::new(None),
            error_mic: Mutex::new(None),
            error_sistema: Mutex::new(None),
            fuentes,
            escenario,
            encoders,
            dist_h: Arc::new(Mutex::new(Distribuidor::nuevo())),
            dist_v: Arc::new(Mutex::new(Distribuidor::nuevo())),
            preview_h,
            preview_v,
            estado,
            destinos: Mutex::new(vec![]),
            grabacion: Mutex::new(None),
            tx_fuentes: Some(tx_fuentes),
            detener,
            hilos: vec![hilo_fuentes, hilo_video],
            retraso_s: AtomicU32::new(ajustes.retraso_s),
            retraso_vivo: AtomicU32::new(0),
            control_retraso: Arc::new(obs_core::retraso::ControlRetraso::default()),
        })
    }

    pub fn reloj(&self) -> Reloj {
        self.reloj
    }

    /// Inicia, pausa, reinicia o ajusta un temporizador de debate.
    pub fn temporizador(&self, id: u64, segundos: u32, accion: AccionReloj) {
        let Ok(mut g) = self.fuentes.lock() else {
            return;
        };
        let r = g
            .relojes
            .entry(id)
            .or_insert_with(|| EstadoReloj::nuevo(segundos));
        if r.duracion_ms != segundos as i64 * 1000 {
            *r = EstadoReloj::nuevo(segundos);
        }
        match accion {
            AccionReloj::Alternar => match r.desde.take() {
                Some(d) => r.restante_ms -= d.elapsed().as_millis() as i64,
                None => r.desde = Some(std::time::Instant::now()),
            },
            AccionReloj::Reiniciar => *r = EstadoReloj::nuevo(segundos),
            AccionReloj::Sumar(s) => r.restante_ms += s * 1000,
        }
    }

    /// Una vez por segundo: permiso y renovación del reconocimiento de voz de los subtítulos.
    pub fn mantener_subtitulos(&self) {
        super::subtitulos::mantener();
    }

    /// Mensajes de chat nuevos (después de `desde`) y el número del último.
    pub fn chat_desde(&self, desde: u64) -> (Vec<obs_core::chat::MensajeChat>, u64) {
        let buzon = self.fuentes.lock().unwrap().chat.clone();
        buzon.desde(desde)
    }

    /// Votos actuales de una encuesta (el motor redibuja sus barras).
    pub fn poner_votos(&self, id: u64, votos: Vec<u32>) {
        self.fuentes.lock().unwrap().votos.insert(id, votos);
    }

    /// Controla un video (reproducir, pausar, saltar…).
    pub fn video(&self, ruta: &str, a: AccionVideo) {
        let g = self.fuentes.lock().unwrap();
        if let Some(Viva::Video(v)) = g.vivas.get(&ClaveFuente::Video(ruta.to_string())) {
            v.controlar(a);
        }
    }

    /// Estado de un video para la barra de controles (None si aún no está abierto).
    pub fn estado_video(&self, ruta: &str) -> Option<EstadoVideo> {
        let g = self.fuentes.lock().unwrap();
        match g.vivas.get(&ClaveFuente::Video(ruta.to_string())) {
            Some(Viva::Video(v)) => Some(v.estado()),
            _ => None,
        }
    }

    /// (milisegundos restantes, corriendo) de un temporizador.
    pub fn estado_temporizador(&self, id: u64, segundos: u32) -> (i64, bool) {
        self.fuentes
            .lock()
            .ok()
            .and_then(|g| {
                g.relojes
                    .get(&id)
                    .filter(|r| r.duracion_ms == segundos as i64 * 1000)
                    .map(|r| (r.restante(), r.desde.is_some()))
            })
            .unwrap_or((segundos as i64 * 1000, false))
    }

    /// Sincroniza el motor con el proyecto (llamar tras cada cambio). No bloquea.
    pub fn actualizar(&self, p: &Proyecto) {
        let mut claves: Vec<ClaveFuente> = Vec::new();
        let mut vistas = HashSet::new();
        for e in &p.escenas {
            for c in &e.capas {
                let k = ClaveFuente::de(&c.fuente);
                if vistas.insert(k.clone()) {
                    claves.push(k);
                }
            }
        }
        let capas = p
            .escena()
            .capas
            .iter()
            .filter(|c| c.visible)
            .map(|c| CapaRender {
                clave: ClaveFuente::de(&c.fuente),
                horizontal: c.horizontal,
                vertical: c.vertical,
                filtros: c.filtros,
                pagina: match &c.fuente {
                    Fuente::Presentacion { pagina, .. } => *pagina,
                    _ => 0,
                },
            })
            .collect();
        let escena_id = p.escena().id;
        if let Ok(mut e) = self.escenario.lock() {
            if e.escena_id != escena_id {
                // Stinger: solo si el video está abierto y sin error (si no, fundido).
                let stinger = if e.escena_id != 0 && p.ajustes.transicion == Transicion::Stinger {
                    self.lanzar_stinger(p.ajustes.stinger_ruta.as_deref())
                } else {
                    None
                };
                let fundir = e.escena_id != 0
                    && stinger.is_none()
                    && matches!(
                        p.ajustes.transicion,
                        Transicion::Fundido | Transicion::Stinger
                    )
                    && p.ajustes.transicion_ms > 0;
                e.stinger = None;
                if let Some(dur) = stinger {
                    // Si ya había una transición, lo que se ve ahora es la escena de antes.
                    if e.fundido.take().is_none() || e.previas.is_empty() {
                        e.previas = std::mem::take(&mut e.capas);
                    }
                    e.stinger = Some((
                        std::time::Instant::now(),
                        p.ajustes.stinger_corte_ms.min(dur),
                        dur,
                    ));
                } else if fundir {
                    e.previas = std::mem::take(&mut e.capas);
                    e.fundido = Some((std::time::Instant::now(), p.ajustes.transicion_ms));
                } else {
                    e.previas.clear();
                    e.fundido = None;
                }
                e.escena_id = escena_id;
            }
            e.capas = capas;
            e.ajustes = p.ajustes.clone();
        }
        let a = &p.ajustes;
        self.retraso_s.store(a.retraso_s, Ordering::Relaxed);
        self.preparar_stinger(if a.transicion == Transicion::Stinger {
            a.stinger_ruta.as_deref()
        } else {
            None
        });
        let con_subtitulos = p
            .escenas
            .iter()
            .flat_map(|e| e.capas.iter())
            .any(|c| matches!(c.fuente, Fuente::Subtitulos {}));
        super::subtitulos::configurar(con_subtitulos, a.mic_silenciado);
        self.audio
            .control
            .vol_mic
            .poner(if a.mic_silenciado { 0.0 } else { a.vol_mic });
        self.audio
            .control
            .vol_sistema
            .poner(if a.sistema_silenciado {
                0.0
            } else {
                a.vol_sistema
            });
        if let Some(tx) = &self.tx_fuentes {
            let _ = tx.send(claves);
        }
    }

    /// Abre (o cambia) el video del stinger para tenerlo listo antes de usarlo.
    fn preparar_stinger(&self, ruta: Option<&str>) {
        let mut g = self.fuentes.lock().unwrap();
        if g.stinger.as_ref().map(|s| s.0.as_str()) == ruta {
            return;
        }
        g.stinger = None;
        if let (Some(r), Some(media)) = (ruta, g.media.clone()) {
            match Video::abrir(r, media) {
                Ok(v) => {
                    log::info!("Stinger listo");
                    g.stinger = Some((r.to_string(), v));
                }
                Err(e) => log::warn!("Stinger: {e}"),
            }
        }
    }

    /// Arranca el stinger y devuelve su duración (ms), o `None` si no se puede usar.
    fn lanzar_stinger(&self, ruta: Option<&str>) -> Option<u32> {
        self.preparar_stinger(ruta);
        let g = self.fuentes.lock().unwrap();
        let (_, v) = g.stinger.as_ref()?;
        if let Some(e) = v.error() {
            log::warn!("Stinger no disponible: {e}");
            return None;
        }
        let dur = v.estado().duracion_ms;
        if dur == 0 {
            log::warn!("Stinger todavía no está listo: se usa el fundido");
            return None;
        }
        v.lanzar();
        Some(dur.min(10_000) as u32)
    }

    /// Error del stinger (para Ajustes).
    pub fn error_stinger(&self) -> Option<String> {
        let g = self.fuentes.lock().unwrap();
        g.stinger.as_ref().and_then(|s| s.1.error())
    }

    pub fn info_fuente(&self, f: &Fuente) -> InfoFuente {
        let k = ClaveFuente::de(f);
        let g = self.fuentes.lock().unwrap();
        InfoFuente {
            error: g
                .errores
                .get(&k)
                .map(|e| e.0.clone())
                .or_else(|| match g.vivas.get(&k) {
                    Some(Viva::Video(v)) => v.error(),
                    Some(Viva::Subtitulos(_)) => super::subtitulos::error(),
                    _ => None,
                }),
            aspecto: g.aspecto(&k),
            paginas: match g.vivas.get(&k) {
                Some(Viva::Presentacion(p)) => Some(p.total()),
                _ => None,
            },
        }
    }

    /// Enciende o apaga el micrófono (o cambia de dispositivo).
    pub fn poner_microfono(&self, activo: bool, id: Option<&str>) {
        let mut g = self.mic.lock().unwrap();
        *g = None;
        *self.error_mic.lock().unwrap() = None;
        if activo {
            match SesionAv::microfono(id, self.entrada_mic.clone()) {
                Ok(s) => *g = Some(s),
                Err(e) => {
                    log::warn!("Micrófono: {e}");
                    *self.error_mic.lock().unwrap() = Some(e);
                }
            }
        }
    }

    pub fn nombre_microfono(&self) -> Option<String> {
        self.mic.lock().unwrap().as_ref().map(|m| m.nombre.clone())
    }

    /// Audio del sistema vía ScreenCaptureKit (bloquea un momento: llamar fuera del hilo principal).
    pub fn poner_audio_sistema(&self, activo: bool) {
        let mut g = self.sistema.lock().unwrap();
        *g = None;
        *self.error_sistema.lock().unwrap() = None;
        if activo {
            match Captura::audio_sistema(self.entrada_sistema.clone()) {
                Ok(c) => *g = Some(c),
                Err(e) => {
                    log::warn!("Audio del sistema: {e}");
                    *self.error_sistema.lock().unwrap() = Some(e);
                }
            }
        }
    }

    pub fn audio_sistema_activo(&self) -> bool {
        self.sistema.lock().unwrap().is_some()
    }

    fn salida_audio(&self) {
        let h = self.dist_h.clone();
        let v = self.dist_v.clone();
        let f: Arc<dyn Fn(Paquete) + Send + Sync> = Arc::new(move |p: Paquete| {
            if let Ok(mut d) = v.lock() {
                if d.cantidad() > 0 {
                    d.enviar(p.clone());
                }
            }
            if let Ok(mut d) = h.lock() {
                d.enviar(p);
            }
        });
        *self.audio.salida.lock().unwrap() = Some(f);
    }

    /// Crea o destruye encoders según las salidas activas.
    fn ajustar_encoders(&self) {
        let necesita_h = self.dist_h.lock().unwrap().cantidad() > 0;
        let necesita_v = self.dist_v.lock().unwrap().cantidad() > 0;
        let a = self.escenario.lock().unwrap().ajustes.clone();
        let mut enc = self.encoders.lock().unwrap();
        if necesita_h && enc.h.is_none() {
            let d = self.dist_h.clone();
            match EncoderVideo::nuevo(
                a.ancho,
                a.alto,
                a.fps,
                a.bitrate_kbps,
                Arc::new(move |p| {
                    if let Ok(mut d) = d.lock() {
                        d.enviar(p)
                    }
                }),
            ) {
                Ok(e) => {
                    self.estado.hardware.store(e.hardware, Ordering::Relaxed);
                    enc.h = Some(e);
                }
                Err(e) => log::error!("{e}"),
            }
        } else if !necesita_h {
            enc.h = None;
        }
        if necesita_v && enc.v.is_none() {
            let (w, h) = vertical(&a);
            let d = self.dist_v.clone();
            match EncoderVideo::nuevo(
                w,
                h,
                a.fps,
                a.bitrate_vertical_kbps,
                Arc::new(move |p| {
                    if let Ok(mut d) = d.lock() {
                        d.enviar(p)
                    }
                }),
            ) {
                Ok(e) => enc.v = Some(e),
                Err(e) => log::error!("{e}"),
            }
        } else if !necesita_v {
            enc.v = None;
        }
        let algo = enc.h.is_some() || enc.v.is_some();
        drop(enc);
        if algo {
            self.audio
                .bitrate_kbps
                .store(a.audio_kbps, Ordering::Relaxed);
            self.salida_audio();
        } else {
            *self.audio.salida.lock().unwrap() = None;
        }
    }

    /// Empieza a transmitir a los destinos dados (con su clave ya leída del Llavero).
    pub fn iniciar_transmision(&self, destinos: Vec<(Destino, String)>) {
        let mut vivos = self.destinos.lock().unwrap();
        for (d, clave) in destinos {
            if vivos.iter().any(|v| v.destino.id == d.id) {
                continue;
            }
            let dist = match d.lienzo {
                Lienzo::Horizontal => &self.dist_h,
                Lienzo::Vertical => &self.dist_v,
            };
            let sus = dist.lock().unwrap().suscribir();
            let stats = Arc::new(Estadisticas::default());
            let retraso = self.retraso_s.load(Ordering::Relaxed);
            self.retraso_vivo.store(retraso, Ordering::Relaxed);
            let rx = if retraso > 0 {
                log::info!("{}: con retraso de seguridad de {retraso} s", d.nombre);
                obs_core::retraso::con_retraso(sus.rx, retraso, self.control_retraso.clone())
            } else {
                sus.rx
            };
            publisher::iniciar(
                ParametrosDestino {
                    nombre: d.nombre.clone(),
                    url: d.url.clone(),
                    clave,
                },
                rx,
                stats.clone(),
            );
            vivos.push(DestinoVivo {
                destino: d,
                stats,
                id_suscripcion: sus.id,
            });
        }
        let algo = !vivos.is_empty();
        drop(vivos);
        if algo {
            let mut g = self.fuentes.lock().unwrap();
            if g.en_vivo_desde.is_none() {
                g.en_vivo_desde = Some(std::time::Instant::now());
            }
        }
        self.ajustar_encoders();
    }

    /// Retraso de seguridad: borra lo que todavía no salió al aire.
    pub fn tapar(&self) {
        self.control_retraso.tapadas.fetch_add(1, Ordering::Relaxed);
    }

    /// Segundos de retraso con que salen las transmisiones que están en curso (0 si no hay).
    pub fn retraso_en_curso(&self) -> u32 {
        if self.destinos.lock().unwrap().is_empty() {
            0
        } else {
            self.retraso_vivo.load(Ordering::Relaxed)
        }
    }

    pub fn detener_transmision(&self) {
        self.fuentes.lock().unwrap().en_vivo_desde = None;
        let vivos: Vec<DestinoVivo> = std::mem::take(&mut *self.destinos.lock().unwrap());
        for v in vivos {
            v.stats.detener.store(true, Ordering::Relaxed);
            let dist = match v.destino.lienzo {
                Lienzo::Horizontal => &self.dist_h,
                Lienzo::Vertical => &self.dist_v,
            };
            dist.lock().unwrap().quitar(v.id_suscripcion);
        }
        self.ajustar_encoders();
    }

    pub fn transmitiendo(&self) -> bool {
        !self.destinos.lock().unwrap().is_empty()
    }

    pub fn iniciar_grabacion(&self, ruta: PathBuf) {
        let mut g = self.grabacion.lock().unwrap();
        if g.is_some() {
            return;
        }
        let sus = self.dist_h.lock().unwrap().suscribir();
        let estado = Arc::new(EstadoGrabacion::default());
        recorder::iniciar(ruta.clone(), sus.rx, estado.clone());
        *g = Some((ruta, estado, sus.id));
        drop(g);
        self.ajustar_encoders();
    }

    pub fn detener_grabacion(&self) -> Option<PathBuf> {
        let g = self.grabacion.lock().unwrap().take();
        let r = g.map(|(ruta, estado, id)| {
            estado.detener.store(true, Ordering::Relaxed);
            self.dist_h.lock().unwrap().quitar(id);
            ruta
        });
        self.ajustar_encoders();
        r
    }

    pub fn grabando(&self) -> bool {
        self.grabacion.lock().unwrap().is_some()
    }
}

impl Drop for Motor {
    fn drop(&mut self) {
        self.detener_transmision();
        self.detener_grabacion();
        self.detener.store(true, Ordering::Relaxed);
        self.tx_fuentes = None;
        for h in self.hilos.drain(..) {
            let _ = h.join();
        }
    }
}

/// Tamaño del lienzo vertical: el alto horizontal pasa a ser el ancho (1080×1920 para 1080p).
pub fn vertical(a: &Ajustes) -> (u32, u32) {
    let w = a.alto & !1;
    let h = ((a.alto as u64 * 16 / 9) as u32) & !1;
    (w, h)
}

fn hilo_fuentes(
    rx: mpsc::Receiver<Vec<ClaveFuente>>,
    fuentes: Arc<Mutex<Fuentes>>,
    escenario: Arc<Mutex<Escenario>>,
) {
    while let Ok(mut claves) = rx.recv() {
        // Quedarse solo con el pedido más reciente.
        while let Ok(c) = rx.try_recv() {
            claves = c;
        }
        let fps = escenario.lock().map(|e| e.ajustes.fps).unwrap_or(30);
        let deseadas: HashSet<ClaveFuente> = claves.iter().cloned().collect();
        // Detener las que sobran (fuera del lock: detener puede tardar).
        let sobran: Vec<Viva> = {
            let mut g = fuentes.lock().unwrap();
            let quitar: Vec<ClaveFuente> = g
                .vivas
                .keys()
                .filter(|k| !deseadas.contains(*k))
                .cloned()
                .collect();
            g.errores.retain(|k, _| deseadas.contains(k));
            quitar.iter().filter_map(|k| g.vivas.remove(k)).collect()
        };
        drop(sobran);
        for k in claves {
            let (ya, reciente) = {
                let g = fuentes.lock().unwrap();
                let reciente = g
                    .errores
                    .get(&k)
                    .map(|e| e.1.elapsed() < Duration::from_secs(5))
                    .unwrap_or(false);
                (g.vivas.contains_key(&k), reciente)
            };
            if ya || reciente {
                continue;
            }
            let r: Result<Viva, String> = match &k {
                ClaveFuente::Pantalla(id) => Captura::pantalla(*id, fps).map(Viva::Captura),
                ClaveFuente::Ventana(id) => Captura::ventana(*id, fps).map(Viva::Captura),
                ClaveFuente::Camara(id) => SesionAv::camara(id).map(Viva::Av),
                ClaveFuente::Imagen(ruta) if ruta.to_lowercase().ends_with(".gif") => {
                    texturas::cargar_animacion(ruta).map(|mut cs| {
                        if cs.len() == 1 {
                            Viva::Imagen(Arc::new(cs.remove(0).0))
                        } else {
                            let total = cs.iter().map(|c| c.1).sum();
                            Viva::Animada(
                                cs.into_iter().map(|(i, d)| (Arc::new(i), d)).collect(),
                                total,
                                std::time::Instant::now(),
                            )
                        }
                    })
                }
                ClaveFuente::Imagen(ruta) => {
                    texturas::cargar_imagen(ruta).map(|i| Viva::Imagen(Arc::new(i)))
                }
                ClaveFuente::Presentacion(ruta) => {
                    Presentacion::abrir(ruta).map(Viva::Presentacion)
                }
                ClaveFuente::Zocalo(nombre, cargo, color) => {
                    graficos::zocalo(nombre, cargo, *color).map(|i| Viva::Imagen(Arc::new(i)))
                }
                ClaveFuente::Cintillo(titulo, texto, color, velocidad) => {
                    Cintillo::nuevo(titulo, texto, *color, *velocidad).map(Viva::Cintillo)
                }
                ClaveFuente::Temporizador(id, etiqueta, segundos, color) => {
                    graficos::temporizador(etiqueta, *segundos as i64 * 1000, *color).map(|i| {
                        Viva::Temporizador(
                            *id,
                            etiqueta.clone(),
                            *segundos,
                            *color,
                            Mutex::new(Some((String::new(), Arc::new(i)))),
                        )
                    })
                }
                ClaveFuente::Comentario(autor, texto, monto, color) => {
                    graficos::comentario(autor, texto, monto.as_deref(), *color)
                        .map(|i| Viva::Imagen(Arc::new(i)))
                }
                ClaveFuente::Encuesta(id, pregunta, opciones, color) => {
                    let n = opciones.len();
                    graficos::encuesta(pregunta, opciones, &vec![0; n], *color).map(|i| {
                        Viva::Encuesta(
                            *id,
                            pregunta.clone(),
                            opciones.clone(),
                            *color,
                            Mutex::new(Some((vec![0; n], Arc::new(i)))),
                        )
                    })
                }
                ClaveFuente::Subtitulos => Ok(Viva::Subtitulos(Mutex::new(None))),
                ClaveFuente::Reloj(modo, color) => Ok(Viva::Reloj(*modo, *color, Mutex::new(None))),
                ClaveFuente::Resultados(titulo, nota, filas, en_porcentaje) => {
                    let filas: Vec<obs_core::resultados::Fila> = filas
                        .iter()
                        .map(|(nombre, bits, color)| obs_core::resultados::Fila {
                            nombre: nombre.clone(),
                            valor: f64::from_bits(*bits),
                            color: *color,
                        })
                        .collect();
                    graficos::resultados(titulo, nota, &filas, *en_porcentaje)
                        .map(|i| Viva::Imagen(Arc::new(i)))
                }
                ClaveFuente::Video(ruta) => {
                    let media = fuentes.lock().unwrap().media.clone();
                    match media {
                        Some(m) => Video::abrir(ruta, m).map(Viva::Video),
                        None => Err("audio no listo".into()),
                    }
                }
                ClaveFuente::Cuenta(id, titulo, segundos, color) => Ok(Viva::Cuenta(CuentaViva {
                    id: *id,
                    titulo: titulo.clone(),
                    segundos: *segundos,
                    color: *color,
                    fondo: Arc::new(graficos::fondo_cuenta(*color)),
                    texto: Mutex::new(None),
                })),
                ClaveFuente::Texto {
                    texto,
                    tamano,
                    color,
                    fondo,
                } => texturas::renderizar_texto(texto, *tamano as f32 / 10.0, *color, *fondo)
                    .map(|i| Viva::Imagen(Arc::new(i))),
                ClaveFuente::Navegador(url, ancho, alto, css) => {
                    // Solo las páginas de chat reconocidas llevan el lector de mensajes.
                    let es_chat = obs_core::chat::reconocer(&url.0)
                        .map(|c| c.url() == url.0)
                        .unwrap_or(false);
                    let lector = es_chat.then(|| fuentes.lock().unwrap().chat.clone());
                    Navegador::abrir(&url.0, *ancho, *alto, css, lector).map(Viva::Navegador)
                }
            };
            let mut g = fuentes.lock().unwrap();
            match r {
                Ok(v) => {
                    g.errores.remove(&k);
                    g.vivas.insert(k, v);
                }
                Err(e) => {
                    log::warn!("Fuente {k:?}: {e}");
                    g.errores.insert(k, (e, std::time::Instant::now()));
                }
            }
        }
    }
}

/// Temperatura según macOS. Si está caliente, macOS baja la velocidad de la CPU y la GPU.
pub fn estado_termico() -> &'static str {
    use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState as T};
    match NSProcessInfo::processInfo().thermalState() {
        T::Nominal => "normal",
        T::Fair => "tibio",
        T::Serious => "caliente (macOS ya frena la CPU)",
        T::Critical => "crítico (macOS frena mucho)",
        _ => "desconocido",
    }
}

/// El hilo del video es urgente: que macOS no lo deje para después cuando hay carga.
fn prioridad_video() {
    extern "C" {
        fn pthread_set_qos_class_self_np(qos: u32, relativa: i32) -> i32;
    }
    const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
    let r = unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0) };
    if r != 0 {
        log::warn!("No se pudo subir la prioridad del video ({r})");
    }
}

/// Evita que macOS ponga la app en reposo (App Nap) y atrase sus temporizadores: con la
/// ventana tapada o en otro escritorio la transmisión seguiría a tirones.
fn sin_reposo() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    static HECHO: std::sync::Once = std::sync::Once::new();
    HECHO.call_once(|| {
        let opciones = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
            | NSActivityOptions::LatencyCritical;
        let token = NSProcessInfo::processInfo()
            .beginActivityWithOptions_reason(opciones, &NSString::from_str("Transmisión en vivo"));
        // Dura toda la vida de la app.
        std::mem::forget(token);
        log::info!("Reposo de macOS (App Nap) desactivado para el video");
    });
}

#[allow(clippy::too_many_arguments)]
fn hilo_compositor(
    reloj: Reloj,
    mut compositor: Compositor,
    fuentes: Arc<Mutex<Fuentes>>,
    escenario: Arc<Mutex<Escenario>>,
    encoders: Arc<Mutex<Encoders>>,
    preview_h: Arc<Ranura>,
    preview_v: Arc<Ranura>,
    estado: Arc<EstadoMotor>,
    detener: Arc<AtomicBool>,
) {
    let mut lienzos: Option<(u32, u32, u32, LienzoGpu, LienzoGpu)> = None;
    let mut ritmo = RitmoFijo::nuevo(30);
    let mut t0 = reloj.ahora_us();
    let mut n: u64 = 0;
    let mut contador_seg = (reloj.ahora_us(), 0u32);
    let (mut max_seg, mut atraso_seg) = (0i64, 0i64);
    let mut etapas = [0u64; 4];
    prioridad_video();
    while !detener.load(Ordering::Relaxed) {
        let (ajustes, capas_h, capas_v, con_stinger): (Ajustes, CapasLienzo, CapasLienzo, bool) = {
            let mut e = escenario.lock().unwrap();
            let (h, v, s) = e.capas_de();
            (e.ajustes.clone(), h, v, s)
        };
        if ritmo.fps != ajustes.fps.max(1) {
            ritmo = RitmoFijo::nuevo(ajustes.fps.max(1));
            t0 = reloj.ahora_us();
            n = 0;
        }
        let necesita = match &lienzos {
            Some((w, h, _, _, _)) => *w != ajustes.ancho || *h != ajustes.alto,
            None => true,
        };
        if necesita {
            let (vw, vh) = vertical(&ajustes);
            match (
                compositor.nuevo_lienzo(ajustes.ancho as usize, ajustes.alto as usize),
                compositor.nuevo_lienzo(vw as usize, vh as usize),
            ) {
                (Ok(h), Ok(v)) => lienzos = Some((ajustes.ancho, ajustes.alto, ajustes.fps, h, v)),
                (Err(e), _) | (_, Err(e)) => {
                    log::error!("Lienzo: {e}");
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
            }
        }
        let Some((_, _, _, lh, lv)) = &lienzos else {
            continue;
        };

        // Ritmo fijo: esperar al instante del frame n.
        let objetivo = t0 + ritmo.us_frame(n);
        let ahora = reloj.ahora_us();
        if ahora < objetivo {
            std::thread::sleep(Duration::from_micros((objetivo - ahora) as u64));
        } else if ahora - objetivo > 2 * ritmo.periodo_us() {
            // Atrasados: saltar frames en vez de acumular retraso.
            let nuevo_n = ((ahora - t0) / ritmo.periodo_us().max(1)) as u64;
            estado
                .frames_perdidos
                .fetch_add(nuevo_n.saturating_sub(n), Ordering::Relaxed);
            n = nuevo_n;
            continue;
        }
        let inicio = reloj.ahora_us();
        atraso_seg = atraso_seg.max(inicio - objetivo);

        let dibujar = |capas: &CapasLienzo, lienzo: &LienzoGpu| -> Vec<CapaDibujo> {
            let g = fuentes.lock().unwrap();
            let aspecto_lienzo = lienzo.ancho as f32 / lienzo.alto.max(1) as f32;
            capas
                .iter()
                .filter(|(_, _, _, op, _)| *op > 0.0)
                .flat_map(|(k, r, f, op, pagina)| {
                    if let Some(Viva::Cintillo(c)) = g.vivas.get(k) {
                        let a = graficos::ANCHO_CINTILLO / graficos::ALTO_CINTILLO;
                        let r = r.ajustar(a, aspecto_lienzo);
                        return c.partes([r.x, r.y, r.w, r.h], *op);
                    }
                    if let Some(Viva::Cuenta(c)) = g.vivas.get(k) {
                        let r = r.ajustar(16.0 / 9.0, aspecto_lienzo);
                        return g.partes_cuenta(c, [r.x, r.y, r.w, r.h], *op, aspecto_lienzo);
                    }
                    let Some(origen) = g.origen(k, *pagina) else {
                        return vec![];
                    };
                    let a = f.aspecto(g.aspecto(k).unwrap_or(aspecto_lienzo));
                    let r = r.ajustar(a, aspecto_lienzo);
                    vec![CapaDibujo {
                        origen,
                        rect: [r.x, r.y, r.w, r.h],
                        uv: f.uv_para(g.aspecto(k).unwrap_or(aspecto_lienzo)),
                        opacidad: *op,
                        croma: croma_de(f),
                    }]
                })
                .chain(stinger_encima(&g, con_stinger, aspecto_lienzo))
                .collect()
        };

        let pts = objetivo;
        let dur = ritmo.periodo_us();
        let t = std::time::Instant::now();
        let ch = dibujar(&capas_h, lh);
        etapas[0] = etapas[0].max(t.elapsed().as_micros() as u64);
        if let Some(pb) = compositor.componer(lh, &ch) {
            etapas[1] = etapas[1].max(compositor.us_subida);
            etapas[2] = etapas[2].max(compositor.us_gpu);
            let t = std::time::Instant::now();
            if let Some(e) = encoders.lock().unwrap().h.as_mut() {
                e.codificar(&pb, pts, dur);
            }
            etapas[3] = etapas[3].max(t.elapsed().as_micros() as u64);
            preview_h.poner(pb);
        }
        let con_v = ajustes.vertical_activo || encoders.lock().unwrap().v.is_some();
        if con_v {
            let cv = dibujar(&capas_v, lv);
            if let Some(pb) = compositor.componer(lv, &cv) {
                if let Some(e) = encoders.lock().unwrap().v.as_mut() {
                    e.codificar(&pb, pts, dur);
                }
                preview_v.poner(pb);
            }
        }
        if let Ok(g) = estado.aviso_frame.lock() {
            if let Some(f) = g.as_ref() {
                f();
            }
        }
        let fin = reloj.ahora_us();
        estado
            .ms_frame
            .store(((fin - inicio) / 1000) as u32, Ordering::Relaxed);
        estado.frames.fetch_add(1, Ordering::Relaxed);
        contador_seg.1 += 1;
        max_seg = max_seg.max(fin - inicio);
        if fin - contador_seg.0 >= 1_000_000 {
            estado.fps_real.store(contador_seg.1, Ordering::Relaxed);
            estado
                .ms_max
                .store((max_seg / 1000) as u32, Ordering::Relaxed);
            estado
                .atraso_max
                .store((atraso_seg.max(0) / 1000) as u32, Ordering::Relaxed);
            for (a, v) in estado.etapas_max.iter().zip(etapas) {
                a.store((v / 1000) as u32, Ordering::Relaxed);
            }
            etapas = [0; 4];
            contador_seg = (fin, 0);
            (max_seg, atraso_seg) = (0, 0);
        }
        n += 1;
    }
}

// La interfaz comparte el motor entre hilos.
const _: () = {
    const fn es_send_sync<T: Send + Sync>() {}
    es_send_sync::<Motor>()
};
