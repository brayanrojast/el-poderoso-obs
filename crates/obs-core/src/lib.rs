//! Núcleo de El poderoso OBS: sin APIs de plataforma.

pub mod aac;
pub mod amf0;
pub mod audio;
pub mod chat;
pub mod clock;
pub mod diagnostico;
pub mod encuesta;
pub mod escenario;
pub mod flv;
pub mod graficos;
pub mod h264;
pub mod historial;
pub mod hora;
pub mod media;
pub mod mp4;
pub mod proyecto;
pub mod prueba;
pub mod publisher;
pub mod recorder;
pub mod resultados;
pub mod retraso;
pub mod rtmp;
pub mod salidas;
pub mod version;

/// Nombre visible de la app.
pub const NOMBRE_APP: &str = "El poderoso OBS";
/// Nombre técnico (logs, carpetas).
pub const NOMBRE_TECNICO: &str = "el-poderoso-obs";
/// Bundle id (no cambiarlo nunca: macOS asocia los permisos a él).
pub const BUNDLE_ID: &str = "com.brayanrojast.elpoderosoobs";
