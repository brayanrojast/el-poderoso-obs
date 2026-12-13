use crate::plataforma::{Sis, Sistema};
use obs_core::diagnostico::Diagnostico;

pub fn generar(version: &str, actualizador: &str, extra: Vec<(String, String)>) -> String {
    let mut sistema = Sis::datos_sistema();
    sistema.extend(extra);
    Diagnostico {
        version: version.to_string(),
        sistema,
        actualizador: actualizador.to_string(),
        log: crate::logs::leer(),
    }
    .a_texto()
}
