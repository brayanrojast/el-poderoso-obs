//! Núcleo de El poderoso OBS: sin APIs de plataforma.

pub mod diagnostico;
pub mod version;

/// Nombre visible de la app.
pub const NOMBRE_APP: &str = "El poderoso OBS";
/// Nombre técnico (logs, carpetas).
pub const NOMBRE_TECNICO: &str = "el-poderoso-obs";
/// Bundle id (no cambiarlo nunca: macOS asocia los permisos a él).
pub const BUNDLE_ID: &str = "com.brayanrojast.elpoderosoobs";
