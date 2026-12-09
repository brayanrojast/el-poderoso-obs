//! Cliente RTMP propio (publicar). Handshake simple, chunks, connect/createStream/publish.

pub mod chunk;
pub mod cliente;
pub mod conexion;
pub mod handshake;
pub mod url;

pub use cliente::{ClienteRtmp, ErrorRtmp};
pub use url::UrlRtmp;
