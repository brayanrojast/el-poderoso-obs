//! Tipos de medios compartidos por encoders, muxers y salidas.

use std::sync::Arc;

/// Bytes inmutables compartidos entre salidas sin copiar.
pub type Datos = Arc<[u8]>;

/// Parámetros del video H.264.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigVideo {
    pub ancho: u32,
    pub alto: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub sps: Vec<u8>,
    pub pps: Vec<u8>,
}

/// Parámetros del audio AAC-LC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigAudio {
    pub sample_rate: u32,
    pub canales: u8,
    pub bitrate_kbps: u32,
}

/// Frame de video codificado. `datos` en formato AVCC (NALUs con prefijo de 4 bytes).
/// Tiempos en microsegundos del reloj maestro.
#[derive(Debug, Clone)]
pub struct PaqueteVideo {
    pub pts_us: i64,
    pub dts_us: i64,
    pub clave: bool,
    pub datos: Datos,
}

/// Frame AAC crudo (sin ADTS), 1024 muestras.
#[derive(Debug, Clone)]
pub struct PaqueteAudio {
    pub pts_us: i64,
    pub datos: Datos,
}

/// Lo que viaja desde los encoders hacia las salidas.
#[derive(Debug, Clone)]
pub enum Paquete {
    ConfigVideo(Arc<ConfigVideo>),
    ConfigAudio(ConfigAudio),
    Video(PaqueteVideo),
    Audio(PaqueteAudio),
}

impl Paquete {
    pub fn es_clave(&self) -> bool {
        matches!(self, Paquete::Video(v) if v.clave)
    }
}
