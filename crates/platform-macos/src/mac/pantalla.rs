//! Captura de pantallas y ventanas con ScreenCaptureKit (macOS 13+). También el audio del sistema.

use super::entrada_audio::EntradaAudio;
use super::ranura::{PixelBuffer, Ranura};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCRunningApplication, SCShareableContent, SCStream,
    SCStreamConfiguration, SCStreamOutput, SCStreamOutputType, SCWindow,
};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// kCVPixelFormatType_32BGRA
pub const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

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

struct Contenido(Retained<SCShareableContent>);
unsafe impl Send for Contenido {}

fn error_texto(e: *mut NSError) -> String {
    if e.is_null() {
        return "error desconocido".into();
    }
    unsafe { (*e).localizedDescription().to_string() }
}

/// Pide el contenido compartible (bloquea hasta 10 s). No llamar desde el hilo principal.
fn contenido() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = mpsc::channel::<Result<Contenido, String>>();
    let tx = Mutex::new(Some(tx));
    let bloque = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| {
        let r = if c.is_null() {
            Err(error_texto(e))
        } else {
            unsafe { Retained::retain(c) }
                .map(Contenido)
                .ok_or_else(|| "sin contenido".to_string())
        };
        if let Some(tx) = tx.lock().ok().and_then(|mut g| g.take()) {
            let _ = tx.send(r);
        }
    });
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, true, &bloque,
        );
    }
    match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(c)) => Ok(c.0),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("ScreenCaptureKit no respondió".into()),
    }
}

pub fn listar_pantallas() -> Result<Vec<InfoPantalla>, String> {
    let c = contenido()?;
    let mut v = Vec::new();
    unsafe {
        for (i, d) in c.displays().iter().enumerate() {
            v.push(InfoPantalla {
                id: d.displayID(),
                nombre: format!("Pantalla {} ({}×{})", i + 1, d.width(), d.height()),
                ancho: d.width() as u32,
                alto: d.height() as u32,
            });
        }
    }
    Ok(v)
}

pub fn listar_ventanas() -> Result<Vec<InfoVentana>, String> {
    let c = contenido()?;
    let propio = std::process::id() as i32;
    let mut v = Vec::new();
    unsafe {
        for w in c.windows().iter() {
            if w.windowLayer() != 0 {
                continue;
            }
            let app = w.owningApplication();
            if app
                .as_ref()
                .map(|a| a.processID() == propio)
                .unwrap_or(false)
            {
                continue;
            }
            let titulo = w.title().map(|t| t.to_string()).unwrap_or_default();
            let marco = w.frame();
            if marco.size.width < 80.0 || marco.size.height < 60.0 {
                continue;
            }
            let app_nombre = app
                .map(|a| a.applicationName().to_string())
                .unwrap_or_default();
            if titulo.is_empty() && app_nombre.is_empty() {
                continue;
            }
            v.push(InfoVentana {
                id: w.windowID(),
                titulo,
                app: app_nombre,
                ancho: marco.size.width as u32,
                alto: marco.size.height as u32,
            });
        }
    }
    v.sort_by_key(|a| a.app.to_lowercase());
    Ok(v)
}

pub struct IvarsSalida {
    ranura: Option<Arc<Ranura>>,
    audio: Option<Arc<Mutex<EntradaAudio>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "EPOSalidaCaptura"]
    #[ivars = IvarsSalida]
    struct SalidaCaptura;

    unsafe impl NSObjectProtocol for SalidaCaptura {}

    unsafe impl SCStreamOutput for SalidaCaptura {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn recibir(&self, _stream: &SCStream, sb: &CMSampleBuffer, tipo: SCStreamOutputType) {
            let iv = self.ivars();
            if tipo == SCStreamOutputType::Screen {
                if let Some(r) = &iv.ranura {
                    // Los frames "idle" (sin cambios) no traen imagen: se mantiene el anterior.
                    if let Some(img) = unsafe { sb.image_buffer() } {
                        r.poner(PixelBuffer(img));
                    }
                }
            } else if tipo == SCStreamOutputType::Audio {
                if let Some(a) = &iv.audio {
                    if let Ok(mut a) = a.lock() {
                        a.empujar(sb);
                    }
                }
            }
        }
    }
);

impl SalidaCaptura {
    fn nueva(ivars: IvarsSalida) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ivars);
        unsafe { msg_send![super(this), init] }
    }
}

/// Una captura en marcha. Al soltarla se detiene.
pub struct Captura {
    stream: Retained<SCStream>,
    _salida: Retained<SalidaCaptura>,
    _cola: DispatchRetained<DispatchQueue>,
    pub ranura: Arc<Ranura>,
    pub descripcion: String,
}

unsafe impl Send for Captura {}
unsafe impl Sync for Captura {}

fn esperar(f: impl FnOnce(&block2::DynBlock<dyn Fn(*mut NSError)>)) -> Result<(), String> {
    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    let tx = Mutex::new(Some(tx));
    let bloque = RcBlock::new(move |e: *mut NSError| {
        let r = if e.is_null() {
            Ok(())
        } else {
            Err(error_texto(e))
        };
        if let Some(tx) = tx.lock().ok().and_then(|mut g| g.take()) {
            let _ = tx.send(r);
        }
    });
    f(&bloque);
    rx.recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| Err("tiempo agotado".into()))
}

fn par(n: f64) -> usize {
    ((n.max(2.0) as usize) / 2) * 2
}

/// Tamaño de captura: como máximo 1920 de ancho (suficiente para un lienzo 1080p) y nunca más que la fuente en píxeles.
fn tamano(ancho_pt: f64, alto_pt: f64) -> (usize, usize) {
    let escala = 2.0f64;
    let (mut w, mut h) = (ancho_pt * escala, alto_pt * escala);
    let max = 1920.0;
    if w > max {
        h = h * max / w;
        w = max;
    }
    if h > max {
        w = w * max / h;
        h = max;
    }
    (par(w), par(h))
}

fn configuracion(w: usize, h: usize, fps: u32, audio: bool) -> Retained<SCStreamConfiguration> {
    unsafe {
        let c = SCStreamConfiguration::new();
        c.setWidth(w);
        c.setHeight(h);
        c.setPixelFormat(BGRA);
        c.setMinimumFrameInterval(CMTime {
            value: 1,
            timescale: fps.max(1) as i32,
            flags: objc2_core_media::CMTimeFlags::Valid,
            epoch: 0,
        });
        c.setQueueDepth(5);
        c.setShowsCursor(true);
        if audio {
            c.setCapturesAudio(true);
            c.setSampleRate(48_000);
            c.setChannelCount(2);
            c.setExcludesCurrentProcessAudio(true);
        }
        c
    }
}

fn arrancar(
    filtro: &SCContentFilter,
    config: &SCStreamConfiguration,
    ivars: IvarsSalida,
    video: bool,
    audio: bool,
    descripcion: String,
) -> Result<Captura, String> {
    let ranura = ivars.ranura.clone().unwrap_or_default();
    let salida = SalidaCaptura::nueva(ivars);
    let cola = DispatchQueue::new("com.brayanrojast.elpoderosoobs.captura", None);
    unsafe {
        let stream = SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            filter_ref(filtro),
            config,
            None,
        );
        let proto: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(&*salida);
        if video {
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    proto,
                    SCStreamOutputType::Screen,
                    Some(&cola),
                )
                .map_err(|e| e.localizedDescription().to_string())?;
        }
        if audio {
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    proto,
                    SCStreamOutputType::Audio,
                    Some(&cola),
                )
                .map_err(|e| e.localizedDescription().to_string())?;
        }
        esperar(|b| stream.startCaptureWithCompletionHandler(Some(b)))?;
        log::info!("Captura iniciada: {descripcion}");
        Ok(Captura {
            stream,
            _salida: salida,
            _cola: cola,
            ranura,
            descripcion,
        })
    }
}

fn filter_ref(f: &SCContentFilter) -> &SCContentFilter {
    f
}

fn app_propia(c: &SCShareableContent) -> Option<Retained<SCRunningApplication>> {
    let propio = std::process::id() as i32;
    unsafe { c.applications().iter().find(|a| a.processID() == propio) }
}

impl Captura {
    /// Captura una pantalla completa (sin las ventanas de esta app, para evitar el efecto espejo).
    pub fn pantalla(display_id: u32, fps: u32) -> Result<Captura, String> {
        let c = contenido()?;
        // macOS cambia el número de la pantalla al alternar entre la GPU integrada y la dedicada
        // (o al reiniciar): si ya no existe, se usa la pantalla principal.
        let d: Retained<SCDisplay> =
            match unsafe { c.displays().iter().find(|d| d.displayID() == display_id) } {
                Some(d) => d,
                None => {
                    let principal = objc2_core_graphics::CGMainDisplayID();
                    let d = unsafe {
                        c.displays()
                            .iter()
                            .find(|d| d.displayID() == principal)
                            .or_else(|| c.displays().iter().next())
                    }
                    .ok_or("no hay pantallas conectadas")?;
                    log::warn!(
                        "La pantalla {display_id} ya no existe: se usa la {}",
                        unsafe { d.displayID() }
                    );
                    d
                }
            };
        let excluir: Vec<Retained<SCRunningApplication>> = app_propia(&c).into_iter().collect();
        let excluir = NSArray::from_retained_slice(&excluir);
        let ninguna: Retained<NSArray<SCWindow>> = NSArray::new();
        let filtro = unsafe {
            SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                SCContentFilter::alloc(),
                &d,
                &excluir,
                &ninguna,
            )
        };
        let (w, h) = unsafe { tamano(d.width() as f64, d.height() as f64) };
        let config = configuracion(w, h, fps, false);
        arrancar(
            &filtro,
            &config,
            IvarsSalida {
                ranura: Some(Arc::new(Ranura::default())),
                audio: None,
            },
            true,
            false,
            format!("pantalla {display_id} {w}×{h}"),
        )
    }

    /// Captura una ventana aunque esté detrás de otras.
    pub fn ventana(window_id: u32, fps: u32) -> Result<Captura, String> {
        let c = contenido()?;
        let v: Retained<SCWindow> =
            unsafe { c.windows().iter().find(|w| w.windowID() == window_id) }
                .ok_or("la ventana ya no existe")?;
        let filtro = unsafe {
            SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &v)
        };
        let marco = unsafe { v.frame() };
        let (w, h) = tamano(marco.size.width, marco.size.height);
        let config = configuracion(w, h, fps, false);
        arrancar(
            &filtro,
            &config,
            IvarsSalida {
                ranura: Some(Arc::new(Ranura::default())),
                audio: None,
            },
            true,
            false,
            format!("ventana {window_id} {w}×{h}"),
        )
    }

    /// Audio del sistema (todo lo que suena, menos esta app).
    pub fn audio_sistema(entrada: Arc<Mutex<EntradaAudio>>) -> Result<Captura, String> {
        let c = contenido()?;
        let d: Retained<SCDisplay> =
            unsafe { c.displays().iter().next() }.ok_or("no hay pantallas")?;
        let ninguna: Retained<NSArray<SCWindow>> = NSArray::new();
        let filtro = unsafe {
            SCContentFilter::initWithDisplay_excludingWindows(
                SCContentFilter::alloc(),
                &d,
                &ninguna,
            )
        };
        // Video mínimo: ScreenCaptureKit exige una pantalla aunque solo queramos audio.
        let config = configuracion(2, 2, 1, true);
        arrancar(
            &filtro,
            &config,
            IvarsSalida {
                ranura: None,
                audio: Some(entrada),
            },
            // También se registra la salida de video (se ignora): sin ella ScreenCaptureKit llena el log de errores.
            true,
            true,
            "audio del sistema".into(),
        )
    }

    pub fn detener(&self) {
        let _ = esperar(|b| unsafe { self.stream.stopCaptureWithCompletionHandler(Some(b)) });
        log::info!("Captura detenida: {}", self.descripcion);
    }
}

impl Drop for Captura {
    fn drop(&mut self) {
        self.detener();
        self.ranura.limpiar();
    }
}
