//! Traits que implementa cada plataforma. Se completan en las etapas 1–3.

/// Captura de pantalla o ventana (etapa 1).
pub trait Capture: Send {}

/// Composición de escenas en la GPU (etapa 3).
pub trait Compositor: Send {}

/// Encoder de video por hardware (etapa 2).
pub trait Encoder: Send {}

/// Entrada de audio: mic o sistema (etapa 3).
pub trait AudioInput: Send {}

/// Información del sistema para el diagnóstico.
pub trait SystemInfo {
    fn datos(&self) -> Vec<(String, String)>;
}
