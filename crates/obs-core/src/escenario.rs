//! Lo que se ve en cada lienzo: capas de la escena actual, fundidos, stinger, temporizadores
//! y tamaño del lienzo vertical. Sin APIs de plataforma: el tiempo llega como parámetro.

use crate::proyecto::{Ajustes, Filtros, Fuente, ModoReloj, Proyecto, Rect, Transicion};
use std::time::Instant;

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
        write!(f, "{}/…", dominio(&self.0))
    }
}

/// Solo el dominio, para los logs: las URLs de alertas y chat llevan tokens privados.
pub fn dominio(url: &str) -> String {
    let sin_esquema = url.split("://").nth(1).unwrap_or(url);
    sin_esquema
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .to_string()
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

/// Fuentes distintas de todas las escenas, en orden de aparición.
pub fn claves_del_proyecto(p: &Proyecto) -> Vec<ClaveFuente> {
    let mut claves: Vec<ClaveFuente> = Vec::new();
    for e in &p.escenas {
        for c in &e.capas {
            let k = ClaveFuente::de(&c.fuente);
            if !claves.contains(&k) {
                claves.push(k);
            }
        }
    }
    claves
}

/// Estado de un temporizador de debate.
#[derive(Clone, Copy, Debug)]
pub struct EstadoReloj {
    pub duracion_ms: i64,
    /// Tiempo restante al pausar (o al iniciar el tramo en curso).
    pub restante_ms: i64,
    pub desde: Option<Instant>,
}

/// Qué hacer con un temporizador.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccionReloj {
    /// Iniciar o pausar.
    Alternar,
    Reiniciar,
    /// Sumar (o restar) segundos.
    Sumar(i64),
}

impl EstadoReloj {
    pub fn nuevo(segundos: u32) -> EstadoReloj {
        let ms = segundos as i64 * 1000;
        EstadoReloj {
            duracion_ms: ms,
            restante_ms: ms,
            desde: None,
        }
    }

    /// Milisegundos que quedan en `ahora` (negativo si ya se pasó).
    pub fn restante(&self, ahora: Instant) -> i64 {
        self.restante_ms
            - self
                .desde
                .map(|d| ahora.saturating_duration_since(d).as_millis() as i64)
                .unwrap_or(0)
    }

    pub fn corriendo(&self) -> bool {
        self.desde.is_some()
    }

    /// Aplica una acción. Si cambió la duración configurada, el reloj vuelve a empezar.
    pub fn aplicar(&mut self, segundos: u32, accion: AccionReloj, ahora: Instant) {
        if self.duracion_ms != segundos as i64 * 1000 {
            *self = EstadoReloj::nuevo(segundos);
        }
        match accion {
            AccionReloj::Alternar => match self.desde.take() {
                Some(d) => {
                    self.restante_ms -= ahora.saturating_duration_since(d).as_millis() as i64
                }
                None => self.desde = Some(ahora),
            },
            AccionReloj::Reiniciar => *self = EstadoReloj::nuevo(segundos),
            AccionReloj::Sumar(s) => self.restante_ms += s * 1000,
        }
    }
}

/// Tamaño del lienzo vertical: el alto horizontal pasa a ser el ancho (1080×1920 para 1080p).
pub fn vertical(a: &Ajustes) -> (u32, u32) {
    let w = a.alto & !1;
    let h = ((a.alto as u64 * 16 / 9) as u32) & !1;
    (w, h)
}

/// Una capa visible de la escena, en los dos lienzos.
#[derive(Clone, Debug, PartialEq)]
pub struct CapaRender {
    pub clave: ClaveFuente,
    pub horizontal: Rect,
    pub vertical: Rect,
    pub filtros: Filtros,
    /// Página de una presentación (0 si no es una).
    pub pagina: u32,
}

/// Capa lista para un lienzo: fuente, posición, filtros, opacidad y página.
pub type CapasLienzo = Vec<(ClaveFuente, Rect, Filtros, f32, u32)>;

/// Escena en pantalla y la transición en curso.
#[derive(Debug)]
pub struct Escenario {
    capas: Vec<CapaRender>,
    /// Capas de la escena anterior mientras dura la transición.
    previas: Vec<CapaRender>,
    escena_id: u64,
    /// Inicio y duración (ms) del fundido en curso.
    fundido: Option<(Instant, u32)>,
    /// Stinger en curso: inicio, momento del cambio de escena y duración (ms).
    stinger: Option<(Instant, u32, u32)>,
    pub ajustes: Ajustes,
}

impl Escenario {
    pub fn nuevo(ajustes: Ajustes) -> Escenario {
        Escenario {
            capas: vec![],
            previas: vec![],
            escena_id: 0,
            fundido: None,
            stinger: None,
            ajustes,
        }
    }

    pub fn capas(&self) -> &[CapaRender] {
        &self.capas
    }

    /// Hay un stinger en curso.
    pub fn con_stinger(&self) -> bool {
        self.stinger.is_some()
    }

    /// Sincroniza con el proyecto. Si cambió la escena arranca la transición: `lanzar_stinger`
    /// se llama solo si toca stinger y devuelve su duración en ms (None = no se pudo: fundido).
    pub fn poner(
        &mut self,
        p: &Proyecto,
        ahora: Instant,
        lanzar_stinger: impl FnOnce() -> Option<u32>,
    ) {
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
        let a = &p.ajustes;
        if self.escena_id != escena_id {
            let habia = self.escena_id != 0;
            let stinger = if habia && a.transicion == Transicion::Stinger {
                lanzar_stinger()
            } else {
                None
            };
            let fundir = habia
                && stinger.is_none()
                && matches!(a.transicion, Transicion::Fundido | Transicion::Stinger)
                && a.transicion_ms > 0;
            self.stinger = None;
            if let Some(dur) = stinger {
                // Si ya había una transición, lo que se ve ahora es la escena de antes.
                if self.fundido.take().is_none() || self.previas.is_empty() {
                    self.previas = std::mem::take(&mut self.capas);
                }
                self.stinger = Some((ahora, a.stinger_corte_ms.min(dur), dur));
            } else if fundir {
                self.previas = std::mem::take(&mut self.capas);
                self.fundido = Some((ahora, a.transicion_ms));
            } else {
                self.previas.clear();
                self.fundido = None;
            }
            self.escena_id = escena_id;
        }
        self.capas = capas;
        self.ajustes = a.clone();
    }

    /// Avanza la transición y devuelve las capas de cada lienzo (horizontal, vertical) con su
    /// opacidad. El tercer valor dice si hay que dibujar el stinger encima.
    pub fn capas_de(&mut self, ahora: Instant) -> (CapasLienzo, CapasLienzo, bool) {
        if let Some((inicio, corte, dur)) = self.stinger {
            let ms = ahora.saturating_duration_since(inicio).as_millis() as u32;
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
            Some((inicio, ms)) => {
                ahora.saturating_duration_since(inicio).as_secs_f32() * 1000.0 / ms.max(1) as f32
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proyecto::{Capa, Escena};
    use std::time::Duration;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn capa(id: u32) -> Capa {
        Capa {
            id: id as u64,
            nombre: String::new(),
            fuente: Fuente::Pantalla {
                display_id: id,
                nombre: String::new(),
            },
            horizontal: Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
            vertical: Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
            visible: true,
            bloqueada: false,
            filtros: Filtros::default(),
        }
    }

    fn escena(id: u64, c: Capa) -> Escena {
        Escena {
            id,
            nombre: String::new(),
            capas: vec![c],
            pausa: false,
        }
    }

    /// Proyecto con dos escenas: la 1 con la pantalla 1 y la 2 con la pantalla 2.
    fn proyecto(transicion: Transicion) -> Proyecto {
        let mut p = Proyecto {
            escenas: vec![escena(1, capa(1)), escena(2, capa(2))],
            ..Proyecto::default()
        };
        p.ajustes.transicion = transicion;
        p.ajustes.transicion_ms = 400;
        p.ajustes.stinger_corte_ms = 500;
        p
    }

    fn pantallas(c: &CapasLienzo) -> Vec<(u32, f32)> {
        c.iter()
            .map(|(k, _, _, op, _)| match k {
                ClaveFuente::Pantalla(n) => (*n, *op),
                _ => panic!("{k:?}"),
            })
            .collect()
    }

    #[test]
    fn dominio_sin_ruta_ni_token() {
        assert_eq!(
            dominio("https://chat.ejemplo.com/x?token=abc"),
            "chat.ejemplo.com"
        );
        assert_eq!(dominio("ejemplo.com#a"), "ejemplo.com");
        assert_eq!(
            format!("{:?}", UrlPrivada("https://a.b/secreto".into())),
            "a.b/…"
        );
    }

    #[test]
    fn claves_sin_repetir() {
        let mut p = proyecto(Transicion::Corte);
        p.escenas[1].capas.push(capa(1));
        assert_eq!(
            claves_del_proyecto(&p),
            vec![ClaveFuente::Pantalla(1), ClaveFuente::Pantalla(2)]
        );
    }

    #[test]
    fn vertical_de_1080p() {
        let mut a2 = Ajustes {
            alto: 1080,
            ..Ajustes::default()
        };
        assert_eq!(vertical(&a2), (1080, 1920));
        a2.alto = 721;
        assert_eq!(vertical(&a2), (720, 1281 & !1));
    }

    #[test]
    fn reloj_corre_pausa_y_suma() {
        let t0 = Instant::now();
        let mut r = EstadoReloj::nuevo(60);
        assert_eq!(r.restante(t0 + ms(5000)), 60_000);
        r.aplicar(60, AccionReloj::Alternar, t0);
        assert!(r.corriendo());
        assert_eq!(r.restante(t0 + ms(1500)), 58_500);
        r.aplicar(60, AccionReloj::Alternar, t0 + ms(2000));
        assert!(!r.corriendo());
        assert_eq!(r.restante(t0 + ms(9000)), 58_000);
        r.aplicar(60, AccionReloj::Sumar(-30), t0);
        assert_eq!(r.restante(t0), 28_000);
        r.aplicar(60, AccionReloj::Reiniciar, t0);
        assert_eq!(r.restante(t0), 60_000);
        // Cambiar la duración reinicia antes de aplicar.
        r.aplicar(90, AccionReloj::Sumar(10), t0);
        assert_eq!(r.restante(t0), 100_000);
    }

    #[test]
    fn primera_escena_sin_transicion() {
        let p = proyecto(Transicion::Fundido);
        let mut e = Escenario::nuevo(p.ajustes.clone());
        let t0 = Instant::now();
        e.poner(&p, t0, || panic!("no hay stinger"));
        let (h, v, s) = e.capas_de(t0);
        assert_eq!(pantallas(&h), vec![(1, 1.0)]);
        assert_eq!(pantallas(&v), vec![(1, 1.0)]);
        assert!(!s);
    }

    #[test]
    fn fundido_entre_escenas() {
        let mut p = proyecto(Transicion::Fundido);
        let mut e = Escenario::nuevo(p.ajustes.clone());
        let t0 = Instant::now();
        e.poner(&p, t0, || None);
        p.escena_activa = 1;
        e.poner(&p, t0, || panic!("no hay stinger"));
        let (h, _, _) = e.capas_de(t0 + ms(200));
        assert_eq!(pantallas(&h), vec![(1, 1.0), (2, 0.5)]);
        let (h, _, _) = e.capas_de(t0 + ms(400));
        assert_eq!(pantallas(&h), vec![(2, 1.0)]);
    }

    #[test]
    fn corte_directo() {
        let mut p = proyecto(Transicion::Corte);
        let mut e = Escenario::nuevo(p.ajustes.clone());
        let t0 = Instant::now();
        e.poner(&p, t0, || None);
        p.escena_activa = 1;
        e.poner(&p, t0, || None);
        assert_eq!(pantallas(&e.capas_de(t0).0), vec![(2, 1.0)]);
    }

    #[test]
    fn stinger_cambia_en_el_corte() {
        let mut p = proyecto(Transicion::Stinger);
        let mut e = Escenario::nuevo(p.ajustes.clone());
        let t0 = Instant::now();
        e.poner(&p, t0, || Some(3000));
        p.escena_activa = 1;
        e.poner(&p, t0, || Some(3000));
        assert!(e.con_stinger());
        let (h, _, s) = e.capas_de(t0 + ms(100));
        assert_eq!((pantallas(&h), s), (vec![(1, 1.0)], true));
        let (h, _, s) = e.capas_de(t0 + ms(600));
        assert_eq!((pantallas(&h), s), (vec![(2, 1.0)], true));
        let (h, _, s) = e.capas_de(t0 + ms(3000));
        assert_eq!((pantallas(&h), s), (vec![(2, 1.0)], false));
        assert!(!e.con_stinger());
    }

    #[test]
    fn stinger_sin_video_hace_fundido() {
        let mut p = proyecto(Transicion::Stinger);
        let mut e = Escenario::nuevo(p.ajustes.clone());
        let t0 = Instant::now();
        e.poner(&p, t0, || None);
        p.escena_activa = 1;
        e.poner(&p, t0, || None);
        let (h, _, s) = e.capas_de(t0 + ms(200));
        assert_eq!(pantallas(&h), vec![(1, 1.0), (2, 0.5)]);
        assert!(!s);
    }

    #[test]
    fn capas_ocultas_no_se_dibujan() {
        let mut p = proyecto(Transicion::Corte);
        p.escenas[0].capas[0].visible = false;
        let mut e = Escenario::nuevo(p.ajustes.clone());
        e.poner(&p, Instant::now(), || None);
        assert!(e.capas().is_empty());
    }
}
