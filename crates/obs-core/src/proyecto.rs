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
}

impl Fuente {
    pub fn icono(&self) -> &'static str {
        match self {
            Fuente::Pantalla { .. } => "▭",
            Fuente::Ventana { .. } => "▢",
            Fuente::Camara { .. } => "◉",
            Fuente::Imagen { .. } => "▨",
            Fuente::Texto { .. } => "T",
        }
    }

    pub fn tipo_texto(&self) -> &'static str {
        match self {
            Fuente::Pantalla { .. } => "Pantalla",
            Fuente::Ventana { .. } => "Ventana",
            Fuente::Camara { .. } => "Cámara",
            Fuente::Imagen { .. } => "Imagen",
            Fuente::Texto { .. } => "Texto",
        }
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Escena {
    pub id: u64,
    pub nombre: String,
    /// De abajo hacia arriba: la última se dibuja encima.
    pub capas: Vec<Capa>,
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
        });
        id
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
        p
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
