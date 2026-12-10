//! Subtítulos en vivo: el audio del micrófono pasa por el reconocimiento de voz de macOS
//! (dentro del Mac cuando el idioma lo permite) y el texto se dibuja como capa.
//!
//! macOS corta cada reconocimiento al rato, así que se arranca uno nuevo cada ~50 segundos
//! o cuando el anterior termina. El texto se borra solo tras unos segundos de silencio.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AllocAnyThread;
use objc2_core_media::CMSampleBuffer;
use objc2_foundation::{NSError, NSLocale, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Idiomas a probar, en orden.
const IDIOMAS: &[&str] = &["es-CO", "es-MX", "es-US", "es-419", "es-ES"];
/// Cada cuánto se empieza un reconocimiento nuevo.
const TRAMO: Duration = Duration::from_secs(50);
/// Tras este silencio se borra el texto.
const SILENCIO: Duration = Duration::from_millis(3500);

struct Pedido {
    req: Retained<SFSpeechAudioBufferRecognitionRequest>,
    tarea: Retained<SFSpeechRecognitionTask>,
    inicio: Instant,
    /// El reconocimiento terminó (final o error): hay que empezar otro.
    terminado: Arc<AtomicBool>,
}

struct Estado {
    /// Hay alguna capa de subtítulos en el proyecto.
    activo: AtomicBool,
    silenciado: AtomicBool,
    /// 0 sin pedir, 1 pidiendo, 2 concedido, 3 denegado.
    permiso: AtomicU8,
    reconocedor: Mutex<Option<Retained<SFSpeechRecognizer>>>,
    pedido: Mutex<Option<Pedido>>,
    texto: Mutex<(String, Instant)>,
    error: Mutex<Option<String>>,
}

// SAFETY: Speech no exige un hilo en particular para estos objetos; todo pasa por Mutex.
unsafe impl Send for Estado {}
unsafe impl Sync for Estado {}

fn estado() -> &'static Estado {
    static E: OnceLock<Estado> = OnceLock::new();
    E.get_or_init(|| Estado {
        activo: AtomicBool::new(false),
        silenciado: AtomicBool::new(false),
        permiso: AtomicU8::new(0),
        reconocedor: Mutex::new(None),
        pedido: Mutex::new(None),
        texto: Mutex::new((String::new(), Instant::now())),
        error: Mutex::new(None),
    })
}

/// Lo llama el micrófono con cada pedazo de audio.
pub fn alimentar(sb: &CMSampleBuffer) {
    let e = estado();
    if !e.activo.load(Ordering::Relaxed) || e.silenciado.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(g) = e.pedido.try_lock() {
        if let Some(p) = g.as_ref() {
            unsafe { p.req.appendAudioSampleBuffer(sb) };
        }
    }
}

/// Texto a mostrar ahora (vacío si hubo silencio).
pub fn texto() -> String {
    let e = estado();
    if !e.activo.load(Ordering::Relaxed) {
        return String::new();
    }
    e.texto
        .lock()
        .map(|g| {
            if g.1.elapsed() < SILENCIO {
                g.0.clone()
            } else {
                String::new()
            }
        })
        .unwrap_or_default()
}

pub fn error() -> Option<String> {
    estado().error.lock().ok().and_then(|g| g.clone())
}

/// Enciende o apaga los subtítulos (según haya una capa) y respeta el micrófono silenciado.
pub fn configurar(activo: bool, silenciado: bool) {
    let e = estado();
    e.silenciado.store(silenciado, Ordering::Relaxed);
    let antes = e.activo.swap(activo, Ordering::Relaxed);
    if antes && !activo {
        detener_pedido();
    }
}

/// Llamar una vez por segundo: pide permiso, arranca y renueva el reconocimiento.
pub fn mantener() {
    let e = estado();
    if !e.activo.load(Ordering::Relaxed) {
        return;
    }
    match e.permiso.load(Ordering::Relaxed) {
        0 => {
            pedir_permiso();
            return;
        }
        2 => {}
        _ => return,
    }
    let renovar = match e.pedido.lock() {
        Ok(g) => match g.as_ref() {
            None => true,
            Some(p) => p.terminado.load(Ordering::Relaxed) || p.inicio.elapsed() > TRAMO,
        },
        Err(_) => false,
    };
    if renovar {
        detener_pedido();
        if let Err(err) = empezar() {
            log::warn!("Subtítulos: {err}");
            if let Ok(mut g) = e.error.lock() {
                *g = Some(err);
            }
        }
    }
}

fn pedir_permiso() {
    let e = estado();
    let actual = unsafe { SFSpeechRecognizer::authorizationStatus() };
    if actual == SFSpeechRecognizerAuthorizationStatus::Authorized {
        e.permiso.store(2, Ordering::Relaxed);
        return;
    }
    if actual != SFSpeechRecognizerAuthorizationStatus::NotDetermined {
        poner_denegado();
        return;
    }
    e.permiso.store(1, Ordering::Relaxed);
    log::info!("Subtítulos: pidiendo permiso de reconocimiento de voz");
    let bloque = RcBlock::new(|s: SFSpeechRecognizerAuthorizationStatus| {
        if s == SFSpeechRecognizerAuthorizationStatus::Authorized {
            estado().permiso.store(2, Ordering::Relaxed);
            log::info!("Subtítulos: permiso concedido");
        } else {
            poner_denegado();
        }
    });
    unsafe { SFSpeechRecognizer::requestAuthorization(&bloque) };
}

fn poner_denegado() {
    let e = estado();
    e.permiso.store(3, Ordering::Relaxed);
    log::warn!("Subtítulos: sin permiso de reconocimiento de voz");
    if let Ok(mut g) = e.error.lock() {
        *g = Some(
            "sin permiso: Ajustes del Sistema → Privacidad y seguridad → Reconocimiento de voz"
                .into(),
        );
    }
}

fn reconocedor() -> Result<Retained<SFSpeechRecognizer>, String> {
    let e = estado();
    let mut g = e.reconocedor.lock().map_err(|_| "bloqueado")?;
    if let Some(r) = g.as_ref() {
        return Ok(r.clone());
    }
    let mut elegido: Option<Retained<SFSpeechRecognizer>> = None;
    for id in IDIOMAS {
        let locale = NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(id));
        let r = unsafe { SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale) };
        if let Some(r) = r {
            let local = unsafe { r.supportsOnDeviceRecognition() };
            log::info!(
                "Subtítulos: idioma {id} (dentro del Mac: {})",
                if local { "sí" } else { "no" }
            );
            if local {
                elegido = Some(r);
                break;
            }
            if elegido.is_none() {
                elegido = Some(r);
            }
        }
    }
    let r = elegido.ok_or("macOS no tiene reconocimiento de voz en español")?;
    *g = Some(r.clone());
    Ok(r)
}

fn empezar() -> Result<(), String> {
    let e = estado();
    let r = reconocedor()?;
    if !unsafe { r.isAvailable() } {
        return Err("el reconocimiento de voz no está disponible ahora".into());
    }
    let req = unsafe { SFSpeechAudioBufferRecognitionRequest::new() };
    unsafe {
        req.setShouldReportPartialResults(true);
        if r.supportsOnDeviceRecognition() {
            req.setRequiresOnDeviceRecognition(true);
        }
        req.setAddsPunctuation(true);
    }
    let terminado = Arc::new(AtomicBool::new(false));
    let t2 = terminado.clone();
    let manejador = RcBlock::new(
        move |res: *mut SFSpeechRecognitionResult, err: *mut NSError| {
            if let Some(res) = unsafe { res.as_ref() } {
                let texto = unsafe { res.bestTranscription().formattedString() }.to_string();
                if let Ok(mut g) = estado().texto.lock() {
                    if g.0 != texto {
                        *g = (texto, Instant::now());
                    }
                }
                if unsafe { res.isFinal() } {
                    t2.store(true, Ordering::Relaxed);
                }
            }
            if !err.is_null() {
                t2.store(true, Ordering::Relaxed);
            }
        },
    );
    let tarea = unsafe { r.recognitionTaskWithRequest_resultHandler(&req, &manejador) };
    if let Ok(mut g) = e.error.lock() {
        *g = None;
    }
    if let Ok(mut g) = e.pedido.lock() {
        *g = Some(Pedido {
            req,
            tarea,
            inicio: Instant::now(),
            terminado,
        });
    }
    Ok(())
}

fn detener_pedido() {
    let e = estado();
    let viejo = e.pedido.lock().ok().and_then(|mut g| g.take());
    if let Some(p) = viejo {
        unsafe {
            p.req.endAudio();
            p.tarea.finish();
        }
    }
}
