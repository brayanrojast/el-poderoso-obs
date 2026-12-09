use obs_core::diagnostico::Diagnostico;
use obs_platform::SystemInfo;

pub fn generar(version: &str, actualizador: &str, extra: Vec<(String, String)>) -> String {
    let mut sistema = platform_macos::MacSystemInfo.datos();
    sistema.extend(extra);
    Diagnostico {
        version: version.to_string(),
        sistema,
        actualizador: actualizador.to_string(),
        log: crate::logs::leer(),
    }
    .a_texto()
}
