//! Lo que cada sistema (macOS, Windows) le ofrece a la app. La app solo usa esto: si a un
//! sistema le falta algo, no compila.

use obs_core::chat::MensajeChat;
use obs_core::clock::Reloj;
use obs_core::escenario::AccionReloj;
use obs_core::proyecto::{Ajustes, Destino, Fuente, Lienzo, Proyecto};
use obs_core::publisher::Estadisticas;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

/// Información del sistema para el diagnóstico.
pub trait SystemInfo {
    fn datos(&self) -> Vec<(String, String)>;
}

/// f32 en un atómico.
#[derive(Default)]
pub struct AtomicF32(AtomicU32);
impl AtomicF32 {
    pub fn nuevo(v: f32) -> Self {
        AtomicF32(AtomicU32::new(v.to_bits()))
    }
    pub fn leer(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    pub fn poner(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
}

/// Controles y medidores de audio compartidos con la interfaz.
pub struct ControlAudio {
    pub vol_mic: AtomicF32,
    pub vol_sistema: AtomicF32,
    /// Volumen de los videos que se reproducen en la app.
    pub vol_media: AtomicF32,
    /// Picos por canal [izquierdo, derecho], ya con el volumen aplicado.
    pub pico_mic: [AtomicF32; 2],
    pub pico_sistema: [AtomicF32; 2],
    pub pico_media: [AtomicF32; 2],
    pub pico_master: [AtomicF32; 2],
    pub bloques: AtomicU64,
    pub subidas_desborde: AtomicU64,
    /// Bloques que no llegaron al encoder (equipo en reposo, desborde): se suman al tiempo para no desincronizar.
    pub bloques_saltados: AtomicU64,
    pub detener: AtomicBool,
}

/// Estadísticas del motor para la interfaz.
#[derive(Default)]
pub struct EstadoMotor {
    pub fps_real: AtomicU32,
    pub ms_frame: AtomicU32,
    /// Frame más lento del último segundo (ms).
    pub ms_max: AtomicU32,
    /// Mayor atraso al despertar para un frame en el último segundo (ms): si es alto, el
    /// sistema está frenando el hilo (no es la GPU).
    pub atraso_max: AtomicU32,
    /// Peor tiempo del último segundo por etapa (ms): fuentes, subir imágenes, GPU, encoder.
    pub etapas_max: [AtomicU32; 4],
    pub frames_perdidos: AtomicU64,
    pub frames: AtomicU64,
    pub hardware: AtomicBool,
    /// Se llama con cada frame compuesto (la interfaz redibuja la vista previa solo entonces).
    #[allow(clippy::type_complexity)]
    pub aviso_frame: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

/// Estado de una fuente para la interfaz.
#[derive(Clone, Debug, Default)]
pub struct InfoFuente {
    pub error: Option<String>,
    pub aspecto: Option<f32>,
    /// Páginas, si es una presentación.
    pub paginas: Option<usize>,
}

/// Estado de un video para la barra de controles.
#[derive(Clone, Copy, Debug, Default)]
pub struct EstadoVideo {
    pub posicion_ms: u64,
    pub duracion_ms: u64,
    pub reproduciendo: bool,
    pub bucle: bool,
    pub escuchar: bool,
}

/// Qué hacer con un video.
#[derive(Clone, Copy, Debug)]
pub enum AccionVideo {
    Alternar,
    /// Saltar segundos (negativo = atrás).
    Saltar(i64),
    /// Ir a una posición (0.0 a 1.0).
    Ir(f32),
    Reiniciar,
    Bucle,
    Escuchar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permiso {
    Concedido,
    Denegado,
    SinPreguntar,
}

impl Permiso {
    pub fn texto(self) -> &'static str {
        match self {
            Permiso::Concedido => "concedido",
            Permiso::Denegado => "denegado",
            Permiso::SinPreguntar => "sin pedir",
        }
    }
}

/// Sección de los ajustes de privacidad del sistema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeccionPrivacidad {
    Pantalla,
    Camara,
    Microfono,
}

/// Cámara o micrófono.
#[derive(Debug, Clone)]
pub struct InfoDispositivo {
    pub id: String,
    pub nombre: String,
}

#[derive(Debug, Clone)]
pub struct InfoPantalla {
    pub id: u32,
    pub nombre: String,
    pub ancho: u32,
    pub alto: u32,
}

#[derive(Debug, Clone)]
pub struct InfoVentana {
    pub id: u32,
    pub titulo: String,
    pub app: String,
    pub ancho: u32,
    pub alto: u32,
}

/// Campo de un formulario.
#[derive(Debug, Clone)]
pub struct Campo {
    pub etiqueta: String,
    pub valor: String,
    pub secreto: bool,
    pub ejemplo: String,
}

impl Campo {
    pub fn texto(etiqueta: &str, valor: &str, ejemplo: &str) -> Campo {
        Campo {
            etiqueta: etiqueta.into(),
            valor: valor.into(),
            secreto: false,
            ejemplo: ejemplo.into(),
        }
    }
    pub fn secreto(etiqueta: &str, valor: &str) -> Campo {
        Campo {
            etiqueta: etiqueta.into(),
            valor: valor.into(),
            secreto: true,
            ejemplo: String::new(),
        }
    }
}

/// Servicios del sistema que usa la app (sin estado: funciones asociadas).
pub trait Sistema {
    type Motor: MotorApi;

    /// Extensiones de video que el sistema sabe reproducir.
    const EXTENSIONES_VIDEO: &'static [&'static str];

    // Permisos.
    fn permiso_pantalla() -> Permiso;
    /// Muestra el aviso del sistema (si ya se preguntó, hay que ir a los ajustes).
    fn pedir_pantalla() -> bool;
    fn permiso_camara() -> Permiso;
    fn permiso_microfono() -> Permiso;
    /// Pide cámara (`audio` = false) o micrófono; `listo` recibe si se concedió.
    fn pedir_av(audio: bool, listo: impl Fn(bool) + Send + Sync + 'static);
    fn abrir_ajustes(seccion: SeccionPrivacidad);

    // Dispositivos.
    fn listar_camaras() -> Vec<InfoDispositivo>;
    fn listar_microfonos() -> Vec<InfoDispositivo>;
    fn listar_pantallas() -> Result<Vec<InfoPantalla>, String>;
    fn listar_ventanas() -> Result<Vec<InfoVentana>, String>;

    // Claves de transmisión (Llavero en macOS, Administrador de credenciales en Windows).
    fn guardar_clave(destino_id: u64, clave: &str) -> Result<(), String>;
    fn leer_clave(destino_id: u64) -> Option<String>;
    fn borrar_clave(destino_id: u64);

    // Diálogos nativos.
    /// Formulario con campos de texto. Devuelve los valores o None si se cancela.
    fn pedir(
        titulo: &str,
        info: &str,
        campos: Vec<Campo>,
        boton: &str,
    ) -> mpsc::Receiver<Option<Vec<String>>>;
    /// Lista desplegable para elegir una opción.
    fn elegir(
        titulo: &str,
        info: &str,
        opciones: Vec<String>,
        boton: &str,
    ) -> mpsc::Receiver<Option<usize>>;
    fn confirmar(titulo: &str, info: &str, boton: &str) -> mpsc::Receiver<bool>;

    // Diagnóstico.
    /// Temperatura según el sistema (si está caliente, frena la CPU y la GPU).
    fn estado_termico() -> &'static str;
    fn datos_sistema() -> Vec<(String, String)>;
}

/// El motor: mantiene vivas las fuentes, compone y alimenta encoders y salidas.
pub trait MotorApi: Send + Sync + Sized + 'static {
    /// Donde el motor deja el último cuadro de cada lienzo para la vista previa.
    type Vista: Send + Sync + 'static;

    fn nuevo(ajustes: &Ajustes) -> Result<Self, String>;
    fn reloj(&self) -> Reloj;
    fn gpu_nombre(&self) -> String;
    fn estado(&self) -> &EstadoMotor;
    fn control_audio(&self) -> &ControlAudio;
    fn vista(&self, lienzo: Lienzo) -> Arc<Self::Vista>;

    /// Sincroniza el motor con el proyecto (llamar tras cada cambio). No bloquea.
    fn actualizar(&self, p: &Proyecto);
    fn info_fuente(&self, f: &Fuente) -> InfoFuente;
    fn error_stinger(&self) -> Option<String>;

    fn temporizador(&self, id: u64, segundos: u32, accion: AccionReloj);
    /// (milisegundos restantes, corriendo) de un temporizador.
    fn estado_temporizador(&self, id: u64, segundos: u32) -> (i64, bool);
    fn video(&self, ruta: &str, a: AccionVideo);
    fn estado_video(&self, ruta: &str) -> Option<EstadoVideo>;
    fn chat_desde(&self, desde: u64) -> (Vec<MensajeChat>, u64);
    fn poner_votos(&self, id: u64, votos: Vec<u32>);
    /// Una vez por segundo: permiso y renovación del reconocimiento de voz.
    fn mantener_subtitulos(&self);

    fn poner_microfono(&self, activo: bool, id: Option<&str>);
    fn nombre_microfono(&self) -> Option<String>;
    fn error_microfono(&self) -> Option<String>;
    fn poner_audio_sistema(&self, activo: bool);
    fn audio_sistema_activo(&self) -> bool;
    fn error_audio_sistema(&self) -> Option<String>;

    fn iniciar_transmision(&self, destinos: Vec<(Destino, String)>);
    fn detener_transmision(&self);
    fn transmitiendo(&self) -> bool;
    /// Destinos en curso con sus estadísticas.
    fn destinos(&self) -> Vec<(Destino, Arc<Estadisticas>)>;
    /// Retraso de seguridad: descarta lo que aún no salió.
    fn tapar(&self);
    fn retraso_en_curso(&self) -> u32;

    fn iniciar_grabacion(&self, ruta: PathBuf);
    fn detener_grabacion(&self) -> Option<PathBuf>;
    fn grabando(&self) -> bool;
    fn error_grabacion(&self) -> Option<String>;
    /// Archivo que se está grabando y bytes escritos.
    fn grabacion_en_curso(&self) -> Option<(PathBuf, u64)>;
}
