//! Claves de transmisión en el Llavero de macOS (nunca en el proyecto ni en los logs).

use security_framework::passwords;

const SERVICIO: &str = "com.brayanrojast.elpoderosoobs.destinos";

fn cuenta(destino_id: u64) -> String {
    format!("destino-{destino_id}")
}

pub fn guardar(destino_id: u64, clave: &str) -> Result<(), String> {
    passwords::set_generic_password(SERVICIO, &cuenta(destino_id), clave.as_bytes())
        .map_err(|e| format!("Llavero: {e}"))
}

pub fn leer(destino_id: u64) -> Option<String> {
    passwords::get_generic_password(SERVICIO, &cuenta(destino_id))
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
}

pub fn borrar(destino_id: u64) {
    let _ = passwords::delete_generic_password(SERVICIO, &cuenta(destino_id));
}
