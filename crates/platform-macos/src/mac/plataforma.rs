//! macOS cumpliendo la interfaz común de `obs-platform` (lo único que ve la app).

use super::motor::Motor;
use super::ranura::Ranura;
use super::{camara, dialogos, llavero, pantalla, permisos, video};
use obs_core::chat::MensajeChat;
use obs_core::clock::Reloj;
use obs_core::escenario::AccionReloj;
use obs_core::proyecto::{Ajustes, Destino, Fuente, Lienzo, Proyecto};
use obs_core::publisher::Estadisticas;
use obs_platform::{
    AccionVideo, Campo, ControlAudio, EstadoMotor, EstadoVideo, InfoDispositivo, InfoFuente,
    InfoPantalla, InfoVentana, MotorApi, Permiso, SeccionPrivacidad, Sistema, SystemInfo,
};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::Arc;

/// macOS.
pub struct Mac;

impl Sistema for Mac {
    type Motor = Motor;

    const EXTENSIONES_VIDEO: &'static [&'static str] = video::EXTENSIONES;

    fn permiso_pantalla() -> Permiso {
        permisos::pantalla()
    }
    fn pedir_pantalla() -> bool {
        permisos::pedir_pantalla()
    }
    fn permiso_camara() -> Permiso {
        permisos::camara()
    }
    fn permiso_microfono() -> Permiso {
        permisos::microfono()
    }
    fn pedir_av(audio: bool, listo: impl Fn(bool) + Send + Sync + 'static) {
        permisos::pedir_av(audio, listo)
    }
    fn abrir_ajustes(seccion: SeccionPrivacidad) {
        permisos::abrir_ajustes(match seccion {
            SeccionPrivacidad::Pantalla => permisos::AJUSTES_PANTALLA,
            SeccionPrivacidad::Camara => permisos::AJUSTES_CAMARA,
            SeccionPrivacidad::Microfono => permisos::AJUSTES_MICROFONO,
        })
    }

    fn listar_camaras() -> Vec<InfoDispositivo> {
        camara::listar_camaras()
    }
    fn listar_microfonos() -> Vec<InfoDispositivo> {
        camara::listar_microfonos()
    }
    fn listar_pantallas() -> Result<Vec<InfoPantalla>, String> {
        pantalla::listar_pantallas()
    }
    fn listar_ventanas() -> Result<Vec<InfoVentana>, String> {
        pantalla::listar_ventanas()
    }

    fn guardar_clave(destino_id: u64, clave: &str) -> Result<(), String> {
        llavero::guardar(destino_id, clave)
    }
    fn leer_clave(destino_id: u64) -> Option<String> {
        llavero::leer(destino_id)
    }
    fn borrar_clave(destino_id: u64) {
        llavero::borrar(destino_id)
    }

    fn pedir(
        titulo: &str,
        info: &str,
        campos: Vec<Campo>,
        boton: &str,
    ) -> mpsc::Receiver<Option<Vec<String>>> {
        dialogos::pedir(titulo, info, campos, boton)
    }
    fn elegir(
        titulo: &str,
        info: &str,
        opciones: Vec<String>,
        boton: &str,
    ) -> mpsc::Receiver<Option<usize>> {
        dialogos::elegir(titulo, info, opciones, boton)
    }
    fn confirmar(titulo: &str, info: &str, boton: &str) -> mpsc::Receiver<bool> {
        dialogos::confirmar(titulo, info, boton)
    }

    fn estado_termico() -> &'static str {
        super::motor::estado_termico()
    }
    fn datos_sistema() -> Vec<(String, String)> {
        crate::MacSystemInfo.datos()
    }
}

impl MotorApi for Motor {
    type Vista = Ranura;

    fn nuevo(ajustes: &Ajustes) -> Result<Motor, String> {
        Motor::nuevo(ajustes)
    }
    fn reloj(&self) -> Reloj {
        Motor::reloj(self)
    }
    fn gpu_nombre(&self) -> String {
        self.gpu_nombre.clone()
    }
    fn estado(&self) -> &EstadoMotor {
        &self.estado
    }
    fn control_audio(&self) -> &ControlAudio {
        &self.audio.control
    }
    fn vista(&self, lienzo: Lienzo) -> Arc<Ranura> {
        match lienzo {
            Lienzo::Horizontal => self.preview_h.clone(),
            Lienzo::Vertical => self.preview_v.clone(),
        }
    }

    fn actualizar(&self, p: &Proyecto) {
        Motor::actualizar(self, p)
    }
    fn info_fuente(&self, f: &Fuente) -> InfoFuente {
        Motor::info_fuente(self, f)
    }
    fn error_stinger(&self) -> Option<String> {
        Motor::error_stinger(self)
    }

    fn temporizador(&self, id: u64, segundos: u32, accion: AccionReloj) {
        Motor::temporizador(self, id, segundos, accion)
    }
    fn estado_temporizador(&self, id: u64, segundos: u32) -> (i64, bool) {
        Motor::estado_temporizador(self, id, segundos)
    }
    fn video(&self, ruta: &str, a: AccionVideo) {
        Motor::video(self, ruta, a)
    }
    fn estado_video(&self, ruta: &str) -> Option<EstadoVideo> {
        Motor::estado_video(self, ruta)
    }
    fn chat_desde(&self, desde: u64) -> (Vec<MensajeChat>, u64) {
        Motor::chat_desde(self, desde)
    }
    fn poner_votos(&self, id: u64, votos: Vec<u32>) {
        Motor::poner_votos(self, id, votos)
    }
    fn mantener_subtitulos(&self) {
        Motor::mantener_subtitulos(self)
    }

    fn poner_microfono(&self, activo: bool, id: Option<&str>) {
        Motor::poner_microfono(self, activo, id)
    }
    fn nombre_microfono(&self) -> Option<String> {
        Motor::nombre_microfono(self)
    }
    fn error_microfono(&self) -> Option<String> {
        self.error_mic.lock().ok().and_then(|e| e.clone())
    }
    fn poner_audio_sistema(&self, activo: bool) {
        Motor::poner_audio_sistema(self, activo)
    }
    fn audio_sistema_activo(&self) -> bool {
        Motor::audio_sistema_activo(self)
    }
    fn error_audio_sistema(&self) -> Option<String> {
        self.error_sistema.lock().ok().and_then(|e| e.clone())
    }

    fn iniciar_transmision(&self, destinos: Vec<(Destino, String)>) {
        Motor::iniciar_transmision(self, destinos)
    }
    fn detener_transmision(&self) {
        Motor::detener_transmision(self)
    }
    fn transmitiendo(&self) -> bool {
        Motor::transmitiendo(self)
    }
    fn destinos(&self) -> Vec<(Destino, Arc<Estadisticas>)> {
        self.destinos
            .lock()
            .map(|g| {
                g.iter()
                    .map(|d| (d.destino.clone(), d.stats.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }
    fn tapar(&self) {
        Motor::tapar(self)
    }
    fn retraso_en_curso(&self) -> u32 {
        Motor::retraso_en_curso(self)
    }

    fn iniciar_grabacion(&self, ruta: PathBuf) {
        Motor::iniciar_grabacion(self, ruta)
    }
    fn detener_grabacion(&self) -> Option<PathBuf> {
        Motor::detener_grabacion(self)
    }
    fn grabando(&self) -> bool {
        Motor::grabando(self)
    }
    fn grabacion_en_curso(&self) -> Option<(PathBuf, u64)> {
        self.grabacion.lock().ok().and_then(|g| {
            g.as_ref()
                .map(|(r, e, _)| (r.clone(), e.bytes.load(Ordering::Relaxed)))
        })
    }
    fn error_grabacion(&self) -> Option<String> {
        self.grabacion.lock().ok().and_then(|g| {
            g.as_ref()
                .and_then(|(_, e, _)| e.error.lock().ok().and_then(|x| x.clone()))
        })
    }
}
