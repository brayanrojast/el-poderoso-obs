//! Implementación de Windows 10/11 (etapa 5). Por ahora: el esqueleto que deja abrir la app.
//! La captura, la composición en Direct3D 11, el encoder y el audio llegan en las etapas siguientes.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;
