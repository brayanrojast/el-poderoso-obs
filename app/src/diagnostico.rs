use obs_core::diagnostico::Diagnostico;
use obs_platform::SystemInfo;

pub fn generar(version: &str, actualizador: &str) -> String {
    Diagnostico {
        version: version.to_string(),
        sistema: platform_macos::MacSystemInfo.datos(),
        actualizador: actualizador.to_string(),
        log: crate::logs::leer(),
    }
    .a_texto()
}
