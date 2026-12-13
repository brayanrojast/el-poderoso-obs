//! Windows cumpliendo la interfaz común de `obs-platform`.

use obs_core::chat::MensajeChat;
use obs_core::clock::Reloj;
use obs_core::escenario::AccionReloj;
use obs_core::proyecto::{Ajustes, Destino, Fuente, Lienzo, Proyecto};
use obs_core::publisher::Estadisticas;
use obs_platform::{
    AccionVideo, Campo, ControlAudio, EstadoMotor, EstadoVideo, InfoDispositivo, InfoFuente,
    InfoPantalla, InfoVentana, MotorApi, Permiso, SeccionPrivacidad, Sistema,
};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::sync::Arc;

/// Windows 10/11.
pub struct Windows;

/// Servicio de las claves en el Administrador de credenciales (mismo nombre que en el Llavero).
const SERVICIO: &str = "com.brayanrojast.elpoderosoobs.destinos";

fn cuenta(destino_id: u64) -> String {
    format!("destino-{destino_id}")
}

/// Salida de un comando de PowerShell (sin ventana), o "?".
fn powershell(script: &str) -> String {
    use std::os::windows::process::CommandExt;
    const SIN_VENTANA: u32 = 0x0800_0000;
    Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(SIN_VENTANA)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "?".into())
}

/// Un canal que nunca responde (el diálogo aún no existe en Windows: cuenta como cancelado).
fn sin_dialogo<T>(que: &str) -> mpsc::Receiver<T> {
    log::warn!("Diálogo «{que}»: todavía no disponible en Windows");
    mpsc::channel().1
}

impl Sistema for Windows {
    type Motor = Motor;

    // Media Foundation (llega con la etapa de video).
    const EXTENSIONES_VIDEO: &'static [&'static str] = &["mp4", "mov", "m4v"];

    // Windows no pide permiso para capturar la pantalla; cámara y micrófono se controlan
    // desde Configuración → Privacidad.
    fn permiso_pantalla() -> Permiso {
        Permiso::Concedido
    }
    fn pedir_pantalla() -> bool {
        true
    }
    fn permiso_camara() -> Permiso {
        Permiso::Concedido
    }
    fn permiso_microfono() -> Permiso {
        Permiso::Concedido
    }
    fn pedir_av(_audio: bool, listo: impl Fn(bool) + Send + Sync + 'static) {
        listo(true)
    }
    fn abrir_ajustes(seccion: SeccionPrivacidad) {
        let uri = match seccion {
            SeccionPrivacidad::Pantalla => "ms-settings:privacy",
            SeccionPrivacidad::Camara => "ms-settings:privacy-webcam",
            SeccionPrivacidad::Microfono => "ms-settings:privacy-microphone",
        };
        let _ = Command::new("explorer").arg(uri).spawn();
    }

    fn listar_camaras() -> Vec<InfoDispositivo> {
        vec![]
    }
    fn listar_microfonos() -> Vec<InfoDispositivo> {
        vec![]
    }
    fn listar_pantallas() -> Result<Vec<InfoPantalla>, String> {
        Err("La captura de pantalla en Windows llega en la próxima etapa".into())
    }
    fn listar_ventanas() -> Result<Vec<InfoVentana>, String> {
        Err("La captura de ventanas en Windows llega en la próxima etapa".into())
    }

    fn guardar_clave(destino_id: u64, clave: &str) -> Result<(), String> {
        keyring::Entry::new(SERVICIO, &cuenta(destino_id))
            .and_then(|e| e.set_password(clave))
            .map_err(|e| format!("Administrador de credenciales: {e}"))
    }
    fn leer_clave(destino_id: u64) -> Option<String> {
        keyring::Entry::new(SERVICIO, &cuenta(destino_id))
            .and_then(|e| e.get_password())
            .ok()
    }
    fn borrar_clave(destino_id: u64) {
        if let Ok(e) = keyring::Entry::new(SERVICIO, &cuenta(destino_id)) {
            let _ = e.delete_credential();
        }
    }

    fn pedir(
        titulo: &str,
        _info: &str,
        _campos: Vec<Campo>,
        _boton: &str,
    ) -> mpsc::Receiver<Option<Vec<String>>> {
        sin_dialogo(titulo)
    }
    fn elegir(
        titulo: &str,
        _info: &str,
        _opciones: Vec<String>,
        _boton: &str,
    ) -> mpsc::Receiver<Option<usize>> {
        sin_dialogo(titulo)
    }
    fn confirmar(titulo: &str, _info: &str, _boton: &str) -> mpsc::Receiver<bool> {
        sin_dialogo(titulo)
    }

    fn estado_termico() -> &'static str {
        "desconocido"
    }
    fn datos_sistema() -> Vec<(String, String)> {
        let os = powershell(
            "$o = Get-CimInstance Win32_OperatingSystem; \"$($o.Caption) $($o.Version)\"",
        );
        let cpu = powershell("(Get-CimInstance Win32_Processor | Select-Object -First 1).Name");
        let gpu = powershell(
            "(Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }) -join ', '",
        );
        let ram = powershell("(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory")
            .parse::<u64>()
            .map(|b| format!("{} GB", (b + (1 << 29)) >> 30))
            .unwrap_or_else(|_| "?".into());
        vec![
            ("Windows".into(), os),
            ("CPU".into(), cpu),
            ("RAM".into(), ram),
            ("GPU".into(), gpu),
            ("Arquitectura".into(), std::env::consts::ARCH.into()),
        ]
    }
}

/// Vista previa de un lienzo (llega con la composición en Direct3D 11).
#[derive(Default)]
pub struct Vista;

/// Motor de Windows: todavía no compone ni transmite. `nuevo` devuelve un error claro y la
/// app sigue abierta sin video (igual que en el Mac si falla la GPU).
pub struct Motor {
    reloj: Reloj,
    estado: EstadoMotor,
    audio: ControlAudio,
    vista: Arc<Vista>,
}

impl MotorApi for Motor {
    type Vista = Vista;

    fn nuevo(_ajustes: &Ajustes) -> Result<Motor, String> {
        Err("El video en Windows llega en la próxima etapa (captura y vista previa)".into())
    }
    fn reloj(&self) -> Reloj {
        self.reloj
    }
    fn gpu_nombre(&self) -> String {
        String::new()
    }
    fn estado(&self) -> &EstadoMotor {
        &self.estado
    }
    fn control_audio(&self) -> &ControlAudio {
        &self.audio
    }
    fn vista(&self, _lienzo: Lienzo) -> Arc<Vista> {
        self.vista.clone()
    }

    fn actualizar(&self, _p: &Proyecto) {}
    fn info_fuente(&self, _f: &Fuente) -> InfoFuente {
        InfoFuente::default()
    }
    fn error_stinger(&self) -> Option<String> {
        None
    }

    fn temporizador(&self, _id: u64, _segundos: u32, _accion: AccionReloj) {}
    fn estado_temporizador(&self, _id: u64, segundos: u32) -> (i64, bool) {
        (segundos as i64 * 1000, false)
    }
    fn video(&self, _ruta: &str, _a: AccionVideo) {}
    fn estado_video(&self, _ruta: &str) -> Option<EstadoVideo> {
        None
    }
    fn chat_desde(&self, desde: u64) -> (Vec<MensajeChat>, u64) {
        (vec![], desde)
    }
    fn poner_votos(&self, _id: u64, _votos: Vec<u32>) {}
    fn mantener_subtitulos(&self) {}

    fn poner_microfono(&self, _activo: bool, _id: Option<&str>) {}
    fn nombre_microfono(&self) -> Option<String> {
        None
    }
    fn error_microfono(&self) -> Option<String> {
        None
    }
    fn poner_audio_sistema(&self, _activo: bool) {}
    fn audio_sistema_activo(&self) -> bool {
        false
    }
    fn error_audio_sistema(&self) -> Option<String> {
        None
    }

    fn iniciar_transmision(&self, _destinos: Vec<(Destino, String)>) {}
    fn detener_transmision(&self) {}
    fn transmitiendo(&self) -> bool {
        false
    }
    fn destinos(&self) -> Vec<(Destino, Arc<Estadisticas>)> {
        vec![]
    }
    fn tapar(&self) {}
    fn retraso_en_curso(&self) -> u32 {
        0
    }

    fn iniciar_grabacion(&self, _ruta: PathBuf) {}
    fn detener_grabacion(&self) -> Option<PathBuf> {
        None
    }
    fn grabando(&self) -> bool {
        false
    }
    fn error_grabacion(&self) -> Option<String> {
        None
    }
    fn grabacion_en_curso(&self) -> Option<(PathBuf, u64)> {
        None
    }
}
