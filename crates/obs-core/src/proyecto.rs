//! Escenas, capas, destinos y ajustes. Se guarda como JSON. Las claves de transmisión NO van aquí (van al Llavero).

use serde::{Deserialize, Serialize};

/// Rectángulo normalizado (0..1) dentro del lienzo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const COMPLETO: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    };

    pub fn contiene(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    /// Encaja una fuente de aspecto `aspecto_fuente` (ancho/alto) dentro de este rect,
    /// sin deformar, en un lienzo de aspecto `aspecto_lienzo`.
    pub fn ajustar(&self, aspecto_fuente: f32, aspecto_lienzo: f32) -> Rect {
        if aspecto_fuente <= 0.0 || aspecto_lienzo <= 0.0 {
            return *self;
        }
        // Aspecto del rect en píxeles reales.
        let aspecto_rect = (self.w * aspecto_lienzo) / self.h.max(1e-6);
        if aspecto_fuente > aspecto_rect {
            let h = self.w * aspecto_lienzo / aspecto_fuente;
            Rect {
                x: self.x,
                y: self.y + (self.h - h) / 2.0,
                w: self.w,
                h,
            }
        } else {
            let w = self.h * aspecto_fuente / aspecto_lienzo;
            Rect {
                x: self.x + (self.w - w) / 2.0,
                y: self.y,
                w,
                h: self.h,
            }
        }
    }

    /// Esquina para imagen dentro de imagen (cámara), con margen, tamaño relativo al ancho.
    pub fn esquina(esquina: Esquina, ancho: f32, aspecto_fuente: f32, aspecto_lienzo: f32) -> Rect {
        let m = 0.025;
        let w = ancho;
        let h = w * aspecto_lienzo / aspecto_fuente.max(1e-6);
        let (x, y) = match esquina {
            Esquina::SupIzq => (m, m * aspecto_lienzo),
            Esquina::SupDer => (1.0 - m - w, m * aspecto_lienzo),
            Esquina::InfIzq => (m, 1.0 - m * aspecto_lienzo - h),
            Esquina::InfDer => (1.0 - m - w, 1.0 - m * aspecto_lienzo - h),
        };
        Rect { x, y, w, h }
    }

    /// Mantiene el rect al menos parcialmente visible y con tamaño mínimo.
    pub fn sujetar(&self) -> Rect {
        let w = self.w.clamp(0.02, 4.0);
        let h = self.h.clamp(0.02, 4.0);
        let x = self.x.clamp(-w + 0.02, 0.98);
        let y = self.y.clamp(-h + 0.02, 0.98);
        Rect { x, y, w, h }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Esquina {
    SupIzq,
    SupDer,
    InfIzq,
    InfDer,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo")]
pub enum Fuente {
    Pantalla {
        display_id: u32,
        nombre: String,
    },
    Ventana {
        window_id: u32,
        nombre: String,
    },
    Camara {
        device_id: String,
        nombre: String,
    },
    Imagen {
        ruta: String,
    },
    Texto {
        texto: String,
        tamano: f32,
        color: u32,
        fondo: Option<u32>,
    },
    /// PDF (o PowerPoint/Keynote convertido a PDF). `pagina` empieza en 1.
    Presentacion {
        ruta: String,
        pagina: u32,
    },
    /// Zócalo (lower third): nombre y cargo. `color` = 0xRRGGBB.
    Zocalo {
        nombre: String,
        cargo: String,
        color: u32,
    },
    /// Cintillo de noticias que se desplaza. Titulares separados por línea o `|`.
    Cintillo {
        titulo: String,
        texto: String,
        color: u32,
        /// Píxeles por segundo (referencia 1080p).
        velocidad: u32,
    },
    /// Temporizador de debate. `id` identifica su estado (corriendo, pausado) en el motor.
    Temporizador {
        id: u64,
        etiqueta: String,
        segundos: u32,
        color: u32,
    },
    /// Comentario del chat en pantalla (se elige en el panel del chat).
    Comentario {
        autor: String,
        texto: String,
        #[serde(default)]
        monto: Option<String>,
        color: u32,
    },
    /// Encuesta del chat con barras en vivo. `id` identifica sus votos en el motor.
    Encuesta {
        id: u64,
        pregunta: String,
        opciones: Vec<String>,
        color: u32,
    },
    /// Subtítulos en vivo de lo que se dice al micrófono.
    Subtitulos {},
    /// Tablero de resultados: candidatos con barra y porcentaje.
    Resultados {
        titulo: String,
        nota: String,
        filas: Vec<crate::resultados::Fila>,
        /// Los valores ya son porcentajes (si no, son votos).
        en_porcentaje: bool,
    },
    /// Video (MP4, MOV, M4V) con su audio; se controla desde la barra de la app.
    Video {
        ruta: String,
    },
    /// Reloj: hora local o tiempo en vivo.
    Reloj {
        modo: ModoReloj,
        color: u32,
    },
    /// Pantalla de espera: «Empezamos en 4:59» a pantalla completa. `id` es su reloj en el motor;
    /// al llegar a cero pasa sola a la escena `despues` (si existe).
    Cuenta {
        id: u64,
        titulo: String,
        segundos: u32,
        color: u32,
        #[serde(default)]
        despues: Option<u64>,
    },
    /// Página web (alertas, chat). La URL puede llevar un token privado: no escribirla en logs.
    Navegador {
        url: String,
        ancho: u32,
        alto: u32,
        /// CSS que se agrega a la página (p. ej. para dejar el chat transparente).
        #[serde(default)]
        css: String,
    },
}

impl Fuente {
    pub fn icono(&self) -> &'static str {
        match self {
            Fuente::Pantalla { .. } => "▭",
            Fuente::Ventana { .. } => "▢",
            Fuente::Camara { .. } => "◉",
            Fuente::Imagen { .. } => "▨",
            Fuente::Texto { .. } => "T",
            Fuente::Navegador { .. } => "◍",
            Fuente::Presentacion { .. } => "▤",
            Fuente::Zocalo { .. } => "▁",
            Fuente::Cintillo { .. } => "»",
            Fuente::Temporizador { .. } => "◷",
            Fuente::Cuenta { .. } => "⏱",
            Fuente::Video { .. } => "▶",
            Fuente::Comentario { .. } => "❝",
            Fuente::Reloj { .. } => "◔",
            Fuente::Subtitulos { .. } => "≡",
            Fuente::Resultados { .. } => "▦",
            Fuente::Encuesta { .. } => "▥",
        }
    }

    pub fn tipo_texto(&self) -> &'static str {
        match self {
            Fuente::Pantalla { .. } => "Pantalla",
            Fuente::Ventana { .. } => "Ventana",
            Fuente::Camara { .. } => "Cámara",
            Fuente::Imagen { .. } => "Imagen",
            Fuente::Texto { .. } => "Texto",
            Fuente::Navegador { .. } => "Navegador",
            Fuente::Presentacion { .. } => "Presentación",
            Fuente::Zocalo { .. } => "Zócalo",
            Fuente::Cintillo { .. } => "Cintillo",
            Fuente::Temporizador { .. } => "Temporizador",
            Fuente::Cuenta { .. } => "Cuenta regresiva",
            Fuente::Video { .. } => "Video",
            Fuente::Comentario { .. } => "Comentario del chat",
            Fuente::Reloj { .. } => "Reloj",
            Fuente::Subtitulos { .. } => "Subtítulos",
            Fuente::Resultados { .. } => "Resultados",
            Fuente::Encuesta { .. } => "Encuesta",
        }
    }
}

/// Filtros de una capa (sobre todo para la cámara).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filtros {
    /// Voltear horizontalmente (como un espejo).
    pub espejo: bool,
    /// Recorte por lado como fracción del tamaño: izquierda, arriba, derecha, abajo.
    pub recorte: [f32; 4],
    /// Quitar un color de fondo (pantalla verde).
    pub croma: bool,
    /// Color a quitar, 0xRRGGBB.
    pub croma_color: u32,
    /// Qué tan parecido debe ser un color para quitarlo (0..1).
    pub croma_similitud: f32,
    /// Borde suave entre lo que se quita y lo que queda (0..1).
    pub croma_suavidad: f32,
    pub forma: Forma,
    /// Grosor del borde en píxeles (referencia 1080p). 0 = sin borde.
    pub borde: f32,
    /// Color del borde, 0xRRGGBB.
    pub borde_color: u32,
}

impl Default for Filtros {
    fn default() -> Self {
        Filtros {
            espejo: false,
            recorte: [0.0; 4],
            croma: false,
            croma_color: 0x00FF00,
            croma_similitud: 0.40,
            croma_suavidad: 0.08,
            forma: Forma::Rectangulo,
            borde: 0.0,
            borde_color: 0xFFFFFF,
        }
    }
}

impl Filtros {
    /// Recorte saneado: cada lado entre 0 y 0.45.
    fn recorte_valido(&self) -> [f32; 4] {
        self.recorte.map(|v| {
            if v.is_finite() {
                v.clamp(0.0, 0.45)
            } else {
                0.0
            }
        })
    }

    /// Región de la textura a dibujar: u, v, du, dv (du negativo = espejo).
    pub fn uv(&self) -> [f32; 4] {
        let [i, a, d, b] = self.recorte_valido();
        let (u, du) = (i, 1.0 - i - d);
        let (v, dv) = (a, 1.0 - a - b);
        if self.espejo {
            [u + du, v, -du, dv]
        } else {
            [u, v, du, dv]
        }
    }

    /// Aspecto (ancho/alto) de la fuente después de recortarla (1 si es un círculo).
    pub fn aspecto(&self, aspecto_fuente: f32) -> f32 {
        if self.forma == Forma::Circulo {
            return 1.0;
        }
        let [i, a, d, b] = self.recorte_valido();
        aspecto_fuente * (1.0 - i - d) / (1.0 - a - b)
    }

    /// Como `uv`, pero el círculo toma el centro cuadrado de la imagen (sin estirarla).
    pub fn uv_para(&self, aspecto_fuente: f32) -> [f32; 4] {
        let mut uv = self.uv();
        if self.forma != Forma::Circulo || !aspecto_fuente.is_finite() || aspecto_fuente <= 0.0 {
            return uv;
        }
        let [i, a, d, b] = self.recorte_valido();
        let asp = aspecto_fuente * (1.0 - i - d) / (1.0 - a - b);
        if asp > 1.0 {
            let du = uv[2] / asp;
            uv[0] += (uv[2] - du) / 2.0;
            uv[2] = du;
        } else {
            let dv = uv[3] * asp;
            uv[1] += (uv[3] - dv) / 2.0;
            uv[3] = dv;
        }
        uv
    }

    pub fn activo(&self) -> bool {
        self.espejo || self.croma || self.recorte_valido().iter().any(|v| *v > 0.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capa {
    pub id: u64,
    pub nombre: String,
    pub fuente: Fuente,
    /// Posición en el lienzo horizontal (16:9).
    pub horizontal: Rect,
    /// Posición en el lienzo vertical (9:16).
    pub vertical: Rect,
    pub visible: bool,
    /// Bloqueada: no se puede mover con el ratón en la vista previa.
    #[serde(default)]
    pub bloqueada: bool,
    #[serde(default)]
    pub filtros: Filtros,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Escena {
    pub id: u64,
    pub nombre: String,
    /// De abajo hacia arriba: la última se dibuja encima.
    pub capas: Vec<Capa>,
    /// Escena de «Ya vuelvo» (se activa con un toque).
    #[serde(default)]
    pub pausa: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Lienzo {
    #[default]
    Horizontal,
    Vertical,
}

impl Lienzo {
    pub fn texto(self) -> &'static str {
        match self {
            Lienzo::Horizontal => "16:9",
            Lienzo::Vertical => "9:16",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Destino {
    pub id: u64,
    pub nombre: String,
    pub url: String,
    #[serde(default)]
    pub lienzo: Lienzo,
    pub activo: bool,
}

/// Cómo se pasa de una escena a otra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Transicion {
    Corte,
    #[default]
    Fundido,
    /// Un video (con o sin transparencia) pasa por encima y la escena cambia en `stinger_corte_ms`.
    Stinger,
}

/// Forma de una capa (sobre todo la cámara).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Forma {
    #[default]
    Rectangulo,
    Redondeada,
    Circulo,
}

/// Qué muestra un reloj.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ModoReloj {
    /// Hora local, 12 horas («3:45 p. m.»).
    #[default]
    Hora12,
    /// Hora local, 24 horas («15:45»).
    Hora24,
    /// Tiempo en vivo desde que empezó la transmisión («EN VIVO 1:02:33»).
    EnVivo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Tema {
    #[default]
    Oscuro,
    Crema,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    pub ancho: u32,
    pub alto: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub bitrate_vertical_kbps: u32,
    pub audio_kbps: u32,
    pub vertical_activo: bool,
    pub tema: Tema,
    pub carpeta_grabaciones: Option<String>,
    pub mic_id: Option<String>,
    pub vol_mic: f32,
    pub vol_sistema: f32,
    pub mic_silenciado: bool,
    pub sistema_silenciado: bool,
    pub transicion: Transicion,
    /// Duración del fundido en milisegundos.
    pub transicion_ms: u32,
    /// Vista previa encendida (apagarla ahorra CPU; la transmisión no cambia).
    pub vista_previa: bool,
    /// Componer en la GPU dedicada (más potencia; la integrada no alcanza con muchas fuentes). Se aplica al reiniciar.
    pub gpu_dedicada: bool,
    /// Video del stinger (MOV con transparencia o MP4).
    pub stinger_ruta: Option<String>,
    /// Momento del stinger en que cambia la escena (ms).
    pub stinger_corte_ms: u32,
    /// Retraso de seguridad de la transmisión (segundos; 0 = sin retraso).
    pub retraso_s: u32,
}

impl Default for Ajustes {
    fn default() -> Self {
        Ajustes {
            ancho: 1920,
            alto: 1080,
            fps: 30,
            bitrate_kbps: 6000,
            bitrate_vertical_kbps: 4500,
            audio_kbps: 160,
            vertical_activo: false,
            tema: Tema::Oscuro,
            carpeta_grabaciones: None,
            mic_id: None,
            vol_mic: 1.0,
            vol_sistema: 1.0,
            mic_silenciado: false,
            sistema_silenciado: false,
            transicion: Transicion::Fundido,
            transicion_ms: 300,
            vista_previa: true,
            gpu_dedicada: true,
            stinger_ruta: None,
            stinger_corte_ms: 500,
            retraso_s: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Proyecto {
    pub escenas: Vec<Escena>,
    pub escena_activa: usize,
    pub destinos: Vec<Destino>,
    pub ajustes: Ajustes,
    pub siguiente_id: u64,
}

impl Default for Proyecto {
    fn default() -> Self {
        Proyecto {
            escenas: vec![Escena {
                id: 1,
                nombre: "Escena 1".into(),
                capas: vec![],
                pausa: false,
            }],
            escena_activa: 0,
            destinos: vec![],
            ajustes: Ajustes::default(),
            siguiente_id: 2,
        }
    }
}

impl Proyecto {
    pub fn nuevo_id(&mut self) -> u64 {
        let id = self.siguiente_id;
        self.siguiente_id += 1;
        id
    }

    pub fn escena(&self) -> &Escena {
        let i = self.escena_activa.min(self.escenas.len().saturating_sub(1));
        &self.escenas[i]
    }

    pub fn escena_mut(&mut self) -> &mut Escena {
        let i = self.escena_activa.min(self.escenas.len().saturating_sub(1));
        &mut self.escenas[i]
    }

    pub fn agregar_escena(&mut self) -> u64 {
        let id = self.nuevo_id();
        let n = self.escenas.len() + 1;
        self.escenas.push(Escena {
            id,
            nombre: format!("Escena {n}"),
            capas: vec![],
            pausa: false,
        });
        self.escena_activa = self.escenas.len() - 1;
        id
    }

    /// Copia la escena `idx` (con capas nuevas) y la deja activa.
    pub fn duplicar_escena(&mut self, idx: usize) {
        let Some(original) = self.escenas.get(idx).cloned() else {
            return;
        };
        let mut copia = original;
        copia.id = self.nuevo_id();
        copia.nombre = format!("{} (copia)", copia.nombre);
        copia.pausa = false;
        for c in copia.capas.iter_mut() {
            c.id = self.nuevo_id();
        }
        self.escenas.insert(idx + 1, copia);
        self.escena_activa = idx + 1;
    }

    pub fn quitar_escena(&mut self, idx: usize) {
        if self.escenas.len() > 1 && idx < self.escenas.len() {
            self.escenas.remove(idx);
            if self.escena_activa >= self.escenas.len() {
                self.escena_activa = self.escenas.len() - 1;
            }
        }
    }

    /// Agrega una capa encima de las demás en la escena activa.
    pub fn agregar_capa(
        &mut self,
        nombre: String,
        fuente: Fuente,
        horizontal: Rect,
        vertical: Rect,
    ) -> u64 {
        let id = self.nuevo_id();
        self.escena_mut().capas.push(Capa {
            id,
            nombre,
            fuente,
            horizontal,
            vertical,
            visible: true,
            bloqueada: false,
            filtros: Filtros::default(),
        });
        id
    }

    /// Crea la escena «Empezamos pronto» con la cuenta regresiva a pantalla completa y la activa.
    /// Devuelve su índice.
    pub fn crear_pantalla_espera(&mut self, fuente: Fuente) -> usize {
        let id = self.nuevo_id();
        let id_capa = self.nuevo_id();
        let todo = Rect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        self.escenas.push(Escena {
            id,
            nombre: "Empezamos pronto".into(),
            capas: vec![Capa {
                id: id_capa,
                nombre: "Cuenta regresiva".into(),
                fuente,
                horizontal: todo,
                vertical: todo,
                visible: true,
                bloqueada: false,
                filtros: Filtros::default(),
            }],
            pausa: false,
        });
        self.escena_activa = self.escenas.len() - 1;
        self.escena_activa
    }

    /// Cuenta regresiva visible en la escena activa: (id del reloj, segundos, escena siguiente).
    pub fn cuenta_activa(&self) -> Option<(u64, u32, Option<usize>)> {
        self.escena()
            .capas
            .iter()
            .filter(|c| c.visible)
            .find_map(|c| match &c.fuente {
                Fuente::Cuenta {
                    id,
                    segundos,
                    despues,
                    ..
                } => Some((
                    *id,
                    *segundos,
                    despues.and_then(|d| self.escenas.iter().position(|e| e.id == d)),
                )),
                _ => None,
            })
    }

    /// Índice de la escena «Ya vuelvo»; la crea (con un texto centrado) si no existe.
    pub fn escena_pausa(&mut self) -> usize {
        if let Some(i) = self.escenas.iter().position(|e| e.pausa) {
            return i;
        }
        let id = self.nuevo_id();
        let id_texto = self.nuevo_id();
        self.escenas.push(Escena {
            id,
            nombre: "Ya vuelvo".into(),
            capas: vec![Capa {
                id: id_texto,
                nombre: "Ya vuelvo".into(),
                fuente: Fuente::Texto {
                    texto: "Ya vuelvo".into(),
                    tamano: 120.0,
                    color: 0xFFFF_FFFF,
                    fondo: None,
                },
                horizontal: Rect {
                    x: 0.2,
                    y: 0.38,
                    w: 0.6,
                    h: 0.24,
                },
                vertical: Rect {
                    x: 0.08,
                    y: 0.42,
                    w: 0.84,
                    h: 0.16,
                },
                visible: true,
                bloqueada: false,
                filtros: Filtros::default(),
            }],
            pausa: true,
        });
        self.escenas.len() - 1
    }

    /// Pasa de página en una presentación (`delta` = +1 siguiente, -1 anterior), sin salir de 1..=total.
    pub fn pasar_pagina(&mut self, id: u64, delta: i32, total: u32) -> bool {
        let Some(c) = self.capa_mut(id) else {
            return false;
        };
        let Fuente::Presentacion { pagina, .. } = &mut c.fuente else {
            return false;
        };
        let nueva = (*pagina as i64 + delta as i64).clamp(1, total.max(1) as i64) as u32;
        let cambio = nueva != *pagina;
        *pagina = nueva;
        cambio
    }

    /// Presentación a controlar: la capa elegida si es una, o la de más arriba visible en la escena.
    pub fn presentacion_activa(&self, seleccion: Option<u64>) -> Option<u64> {
        let es = |c: &&Capa| matches!(c.fuente, Fuente::Presentacion { .. });
        let capas = &self.escena().capas;
        seleccion
            .and_then(|id| capas.iter().find(|c| c.id == id).filter(es))
            .or_else(|| capas.iter().rev().filter(|c| c.visible).find(es))
            .map(|c| c.id)
    }

    pub fn capa_mut(&mut self, id: u64) -> Option<&mut Capa> {
        self.escena_mut().capas.iter_mut().find(|c| c.id == id)
    }

    pub fn quitar_capa(&mut self, id: u64) {
        self.escena_mut().capas.retain(|c| c.id != id);
    }

    /// Mueve una capa en el orden (+1 = arriba).
    pub fn mover_capa(&mut self, id: u64, delta: i32) {
        let capas = &mut self.escena_mut().capas;
        if let Some(i) = capas.iter().position(|c| c.id == id) {
            let j = (i as i32 + delta).clamp(0, capas.len() as i32 - 1) as usize;
            capas.swap(i, j);
        }
    }

    /// Capa más alta visible bajo el punto (coordenadas normalizadas).
    pub fn capa_en(&self, x: f32, y: f32, lienzo: Lienzo) -> Option<u64> {
        self.escena()
            .capas
            .iter()
            .rev()
            .filter(|c| c.visible)
            .find(|c| match lienzo {
                Lienzo::Horizontal => c.horizontal.contiene(x, y),
                Lienzo::Vertical => c.vertical.contiene(x, y),
            })
            .map(|c| c.id)
    }

    pub fn a_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Lee un proyecto; si está dañado devuelve uno nuevo (nunca falla al arrancar).
    pub fn de_json(s: &str) -> Self {
        let mut p: Proyecto = serde_json::from_str(s).unwrap_or_default();
        if p.escenas.is_empty() {
            p.escenas = Proyecto::default().escenas;
        }
        let max_id = p
            .escenas
            .iter()
            .flat_map(|e| std::iter::once(e.id).chain(e.capas.iter().map(|c| c.id)))
            .chain(p.destinos.iter().map(|d| d.id))
            .max()
            .unwrap_or(0);
        p.siguiente_id = p.siguiente_id.max(max_id + 1);
        p.escena_activa = p.escena_activa.min(p.escenas.len() - 1);
        p.ajustes.fps = p.ajustes.fps.clamp(10, 60);
        p.ajustes.ancho = p.ajustes.ancho.clamp(320, 3840) & !1;
        p.ajustes.alto = p.ajustes.alto.clamp(240, 2160) & !1;
        p.ajustes.transicion_ms = p.ajustes.transicion_ms.min(3000);
        p.ajustes.stinger_corte_ms = p.ajustes.stinger_corte_ms.min(10_000);
        p.ajustes.retraso_s = p.ajustes.retraso_s.min(120);
        // Los chats guardados toman siempre el estilo actual del chat.
        for capa in p.escenas.iter_mut().flat_map(|e| e.capas.iter_mut()) {
            if let Fuente::Navegador { url, css, .. } = &mut capa.fuente {
                if let Some(chat) = crate::chat::reconocer(url).filter(|c| c.url() == *url) {
                    *css = chat.css().to_string();
                }
            }
        }
        p
    }
}

#[cfg(test)]
mod tests_nuevos {
    use super::*;

    #[test]
    fn pantalla_de_espera() {
        let mut p = Proyecto::default();
        let principal = p.escenas[0].id;
        let i = p.crear_pantalla_espera(Fuente::Cuenta {
            id: 7,
            titulo: "Empezamos en".into(),
            segundos: 300,
            color: 0xC8102E,
            despues: Some(principal),
        });
        assert_eq!(p.escena_activa, i);
        assert_eq!(p.cuenta_activa(), Some((7, 300, Some(0))));
        let q = Proyecto::de_json(&p.a_json());
        assert_eq!(q.cuenta_activa(), Some((7, 300, Some(0))));
        p.escena_activa = 0;
        assert_eq!(p.cuenta_activa(), None);
    }

    #[test]
    fn chat_guardado_toma_el_estilo_actual() {
        let chat = crate::chat::reconocer("https://youtu.be/dQw4w9WgXcQ").unwrap();
        let mut p = Proyecto::default();
        let i = p.escena_pausa();
        let mut c = p.escenas[i].capas[0].clone();
        c.fuente = Fuente::Navegador {
            url: chat.url(),
            ancho: 420,
            alto: 720,
            css: "viejo".into(),
        };
        p.escenas[0].capas = vec![c];
        let q = Proyecto::de_json(&p.a_json());
        match &q.escenas[0].capas[0].fuente {
            Fuente::Navegador { css, .. } => assert_eq!(css, chat.css()),
            _ => panic!(),
        }
    }

    #[test]
    fn filtros_uv_espejo_y_recorte() {
        let f = Filtros {
            recorte: [0.1, 0.0, 0.1, 0.2],
            ..Filtros::default()
        };
        let uv = f.uv();
        assert!((uv[0] - 0.1).abs() < 1e-6 && (uv[2] - 0.8).abs() < 1e-6);
        assert!((uv[3] - 0.8).abs() < 1e-6);
        assert!((f.aspecto(16.0 / 9.0) - 16.0 / 9.0).abs() < 1e-5);
        let e = Filtros {
            espejo: true,
            ..Filtros::default()
        };
        assert_eq!(e.uv(), [1.0, 0.0, -1.0, 1.0]);
        // Círculo: centro cuadrado de una imagen 16:9, también con espejo.
        let c = Filtros {
            forma: Forma::Circulo,
            ..Default::default()
        };
        let uv = c.uv_para(16.0 / 9.0);
        assert!((uv[2] - 9.0 / 16.0).abs() < 1e-5 && (uv[0] - 7.0 / 32.0).abs() < 1e-5);
        assert_eq!(c.aspecto(16.0 / 9.0), 1.0);
        let ce = Filtros { espejo: true, ..c };
        let uv = ce.uv_para(16.0 / 9.0);
        assert!(uv[2] < 0.0 && (uv[2] + 9.0 / 16.0).abs() < 1e-5);
        // Valores absurdos no rompen nada.
        let mal = Filtros {
            recorte: [9.0, f32::NAN, -1.0, 0.0],
            ..Filtros::default()
        };
        assert!(mal.uv().iter().all(|v| v.is_finite()) && mal.uv()[2] > 0.0);
    }

    #[test]
    fn pasar_pagina_no_sale_del_rango() {
        let mut p = Proyecto::default();
        let id = p.agregar_capa(
            "pdf".into(),
            Fuente::Presentacion {
                ruta: "a.pdf".into(),
                pagina: 1,
            },
            Rect::COMPLETO,
            Rect::COMPLETO,
        );
        assert!(!p.pasar_pagina(id, -1, 3));
        assert!(p.pasar_pagina(id, 1, 3));
        assert!(p.pasar_pagina(id, 5, 3));
        assert!(matches!(
            p.escena().capas[0].fuente,
            Fuente::Presentacion { pagina: 3, .. }
        ));
        assert_eq!(p.presentacion_activa(None), Some(id));
    }

    #[test]
    fn escena_pausa_se_crea_una_vez() {
        let mut p = Proyecto::default();
        let i = p.escena_pausa();
        assert_eq!(p.escena_pausa(), i);
        assert_eq!(p.escenas.len(), 2);
        assert!(p.escenas[i].pausa && p.escenas[i].capas.len() == 1);
        p.duplicar_escena(i);
        assert_eq!(p.escenas.iter().filter(|e| e.pausa).count(), 1);
    }

    #[test]
    fn proyecto_viejo_carga_con_valores_nuevos() {
        let json = r#"{"escenas":[{"id":1,"nombre":"A","capas":[]}],"ajustes":{"fps":30}}"#;
        let p = Proyecto::de_json(json);
        assert_eq!(p.ajustes.transicion, Transicion::Fundido);
        assert_eq!(p.ajustes.transicion_ms, 300);
        assert!(p.ajustes.vista_previa);
        assert!(!p.escenas[0].pausa);
    }
}

#[cfg(test)]
mod tests_duplicar {
    use super::*;

    #[test]
    fn duplicar_escena_da_ids_nuevos() {
        let mut p = Proyecto::default();
        let a = p.agregar_capa(
            "x".into(),
            Fuente::Imagen {
                ruta: "a.png".into(),
            },
            Rect::COMPLETO,
            Rect::COMPLETO,
        );
        p.duplicar_escena(0);
        assert_eq!(p.escenas.len(), 2);
        assert_eq!(p.escena_activa, 1);
        assert_ne!(p.escena().capas[0].id, a);
        assert_ne!(p.escena().id, p.escenas[0].id);
        // Un proyecto viejo sin "bloqueada" sigue cargando.
        let json = p.a_json().replace(",\"bloqueada\":false", "");
        assert_eq!(Proyecto::de_json(&json).escenas.len(), 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ajustar_mantiene_aspecto() {
        // Fuente 4:3 en lienzo 16:9 completo → barras a los lados.
        let r = Rect::COMPLETO.ajustar(4.0 / 3.0, 16.0 / 9.0);
        assert!((r.h - 1.0).abs() < 1e-5);
        assert!((r.w - 0.75).abs() < 1e-5);
        assert!((r.x - 0.125).abs() < 1e-5);
        // Fuente 16:9 en lienzo 9:16 → barras arriba/abajo.
        let r = Rect::COMPLETO.ajustar(16.0 / 9.0, 9.0 / 16.0);
        assert!((r.w - 1.0).abs() < 1e-5);
        assert!(r.h < 0.33 && r.y > 0.3);
    }

    #[test]
    fn esquina_dentro_del_lienzo() {
        for e in [
            Esquina::SupIzq,
            Esquina::SupDer,
            Esquina::InfIzq,
            Esquina::InfDer,
        ] {
            let r = Rect::esquina(e, 0.25, 16.0 / 9.0, 16.0 / 9.0);
            assert!(r.x >= 0.0 && r.x + r.w <= 1.0);
            assert!(r.y >= 0.0 && r.y + r.h <= 1.0, "{e:?} {r:?}");
        }
    }

    #[test]
    fn capas_y_orden() {
        let mut p = Proyecto::default();
        let a = p.agregar_capa(
            "a".into(),
            Fuente::Imagen { ruta: "x".into() },
            Rect::COMPLETO,
            Rect::COMPLETO,
        );
        let b = p.agregar_capa(
            "b".into(),
            Fuente::Texto {
                texto: "hola".into(),
                tamano: 48.0,
                color: 0xFFFFFFFF,
                fondo: None,
            },
            Rect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 0.5,
            },
            Rect::COMPLETO,
        );
        assert_eq!(p.capa_en(0.1, 0.1, Lienzo::Horizontal), Some(b));
        assert_eq!(p.capa_en(0.9, 0.9, Lienzo::Horizontal), Some(a));
        p.mover_capa(b, -1);
        assert_eq!(p.capa_en(0.1, 0.1, Lienzo::Horizontal), Some(a));
        p.quitar_capa(a);
        assert_eq!(p.escena().capas.len(), 1);
    }

    #[test]
    fn json_ida_y_vuelta_y_dañado() {
        let mut p = Proyecto::default();
        p.agregar_escena();
        p.destinos.push(Destino {
            id: 99,
            nombre: "Twitch".into(),
            url: "rtmp://live.twitch.tv/app".into(),
            lienzo: Lienzo::Horizontal,
            activo: true,
        });
        let j = p.a_json();
        assert!(!j.contains("clave"));
        let q = Proyecto::de_json(&j);
        assert_eq!(q.escenas.len(), 2);
        assert!(q.siguiente_id > 99);
        let r = Proyecto::de_json("{basura");
        assert_eq!(r.escenas.len(), 1);
    }

    #[test]
    fn no_borra_la_ultima_escena() {
        let mut p = Proyecto::default();
        p.quitar_escena(0);
        assert_eq!(p.escenas.len(), 1);
    }
}
