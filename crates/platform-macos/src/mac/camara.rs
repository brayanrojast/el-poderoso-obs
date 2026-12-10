//! Cámara y micrófono con AVFoundation.

use super::entrada_audio::EntradaAudio;
use super::ranura::{PixelBuffer, Ranura};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass};
use objc2_av_foundation::{
    AVCaptureAudioDataOutput, AVCaptureAudioDataOutputSampleBufferDelegate, AVCaptureConnection,
    AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput, AVCaptureSession,
    AVCaptureSessionPreset1280x720, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeAudio, AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_foundation::{NSDictionary, NSNumber, NSObject, NSObjectProtocol, NSString};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct InfoDispositivo {
    pub id: String,
    pub nombre: String,
}

fn listar(tipo: &objc2_av_foundation::AVMediaType) -> Vec<InfoDispositivo> {
    unsafe {
        #[allow(deprecated)]
        AVCaptureDevice::devicesWithMediaType(tipo)
            .iter()
            .map(|d| InfoDispositivo {
                id: d.uniqueID().to_string(),
                nombre: d.localizedName().to_string(),
            })
            .collect()
    }
}

pub fn listar_camaras() -> Vec<InfoDispositivo> {
    unsafe { AVMediaTypeVideo }.map(listar).unwrap_or_default()
}

pub fn listar_microfonos() -> Vec<InfoDispositivo> {
    unsafe { AVMediaTypeAudio }.map(listar).unwrap_or_default()
}

fn dispositivo(
    id: Option<&str>,
    tipo: &objc2_av_foundation::AVMediaType,
) -> Option<Retained<AVCaptureDevice>> {
    unsafe {
        if let Some(id) = id {
            if let Some(d) = AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)) {
                return Some(d);
            }
        }
        AVCaptureDevice::defaultDeviceWithMediaType(tipo)
    }
}

fn como_objeto(n: &NSNumber) -> &AnyObject {
    n.as_ref()
}

pub struct IvarsVideo {
    ranura: Arc<Ranura>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "EPOSalidaCamara"]
    #[ivars = IvarsVideo]
    struct SalidaCamara;

    unsafe impl NSObjectProtocol for SalidaCamara {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for SalidaCamara {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn recibir(&self, _o: &AVCaptureOutput, sb: &CMSampleBuffer, _c: &AVCaptureConnection) {
            if let Some(img) = unsafe { sb.image_buffer() } {
                self.ivars().ranura.poner(PixelBuffer(img));
            }
        }
    }
);

pub struct IvarsAudio {
    entrada: Arc<Mutex<EntradaAudio>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "EPOSalidaMicrofono"]
    #[ivars = IvarsAudio]
    struct SalidaMicrofono;

    unsafe impl NSObjectProtocol for SalidaMicrofono {}

    unsafe impl AVCaptureAudioDataOutputSampleBufferDelegate for SalidaMicrofono {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn recibir(&self, _o: &AVCaptureOutput, sb: &CMSampleBuffer, _c: &AVCaptureConnection) {
            if let Ok(mut e) = self.ivars().entrada.lock() {
                e.empujar(sb);
            }
            super::subtitulos::alimentar(sb);
        }
    }
);

/// Sesión de captura de AVFoundation en marcha (cámara o micrófono). Se detiene al soltarla.
pub struct SesionAv {
    sesion: Retained<AVCaptureSession>,
    _delegado: Retained<NSObject>,
    _cola: DispatchRetained<DispatchQueue>,
    pub ranura: Arc<Ranura>,
    pub nombre: String,
}

unsafe impl Send for SesionAv {}
unsafe impl Sync for SesionAv {}

impl SesionAv {
    pub fn camara(id: &str) -> Result<SesionAv, String> {
        let tipo = unsafe { AVMediaTypeVideo }.ok_or("AVFoundation no disponible")?;
        let dev = dispositivo(Some(id), tipo).ok_or("no hay cámara")?;
        let nombre = unsafe { dev.localizedName().to_string() };
        unsafe {
            let entrada = AVCaptureDeviceInput::deviceInputWithDevice_error(&dev)
                .map_err(|e| e.localizedDescription().to_string())?;
            let sesion = AVCaptureSession::new();
            sesion.beginConfiguration();
            if sesion.canSetSessionPreset(AVCaptureSessionPreset1280x720) {
                sesion.setSessionPreset(AVCaptureSessionPreset1280x720);
            }
            if !sesion.canAddInput(&entrada) {
                sesion.commitConfiguration();
                return Err("no se pudo usar la cámara".into());
            }
            sesion.addInput(&entrada);
            let salida = AVCaptureVideoDataOutput::new();
            // Formato nativo de la cámara (NV12): sin conversión en la CPU; el shader lo pasa a RGB.
            let bgra = NSNumber::new_u32(super::compositor::NV12_VIDEO);
            let clave: &NSString = &*(objc2_core_video::kCVPixelBufferPixelFormatTypeKey as *const _
                as *const NSString);
            let ajustes =
                NSDictionary::<NSString, AnyObject>::from_slices(&[clave], &[como_objeto(&bgra)]);
            salida.setVideoSettings(Some(&ajustes));
            salida.setAlwaysDiscardsLateVideoFrames(true);
            let ranura = Arc::new(Ranura::default());
            let delegado = SalidaCamara::nueva(IvarsVideo {
                ranura: ranura.clone(),
            });
            let cola = DispatchQueue::new("com.brayanrojast.elpoderosoobs.camara", None);
            salida.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*delegado)),
                Some(&cola),
            );
            if !sesion.canAddOutput(&salida) {
                sesion.commitConfiguration();
                return Err("no se pudo leer la cámara".into());
            }
            sesion.addOutput(&salida);
            sesion.commitConfiguration();
            sesion.startRunning();
            log::info!("Cámara iniciada: {nombre}");
            Ok(SesionAv {
                sesion,
                _delegado: Retained::into_super(delegado),
                _cola: cola,
                ranura,
                nombre,
            })
        }
    }

    pub fn microfono(
        id: Option<&str>,
        entrada_audio: Arc<Mutex<EntradaAudio>>,
    ) -> Result<SesionAv, String> {
        let tipo = unsafe { AVMediaTypeAudio }.ok_or("AVFoundation no disponible")?;
        let dev = dispositivo(id, tipo).ok_or("no hay micrófono")?;
        let nombre = unsafe { dev.localizedName().to_string() };
        unsafe {
            let entrada = AVCaptureDeviceInput::deviceInputWithDevice_error(&dev)
                .map_err(|e| e.localizedDescription().to_string())?;
            let sesion = AVCaptureSession::new();
            sesion.beginConfiguration();
            if !sesion.canAddInput(&entrada) {
                sesion.commitConfiguration();
                return Err("no se pudo usar el micrófono".into());
            }
            sesion.addInput(&entrada);
            let salida = AVCaptureAudioDataOutput::new();
            // PCM float intercalado, 48 kHz estéreo: así no hace falta convertir.
            let lpcm = NSNumber::new_u32(u32::from_be_bytes(*b"lpcm"));
            let sr = NSNumber::new_f64(48_000.0);
            let ch = NSNumber::new_u32(2);
            let bits = NSNumber::new_u32(32);
            let si = NSNumber::new_bool(true);
            let no = NSNumber::new_bool(false);
            let claves = [
                NSString::from_str("AVFormatIDKey"),
                NSString::from_str("AVSampleRateKey"),
                NSString::from_str("AVNumberOfChannelsKey"),
                NSString::from_str("AVLinearPCMBitDepthKey"),
                NSString::from_str("AVLinearPCMIsFloatKey"),
                NSString::from_str("AVLinearPCMIsNonInterleaved"),
                NSString::from_str("AVLinearPCMIsBigEndianKey"),
            ];
            let claves_ref: Vec<&NSString> = claves.iter().map(|c| &**c).collect();
            let valores = [
                como_objeto(&lpcm),
                como_objeto(&sr),
                como_objeto(&ch),
                como_objeto(&bits),
                como_objeto(&si),
                como_objeto(&no),
                como_objeto(&no),
            ];
            let ajustes = NSDictionary::<NSString, AnyObject>::from_slices(&claves_ref, &valores);
            salida.setAudioSettings(Some(&ajustes));
            let delegado = SalidaMicrofono::nueva(IvarsAudio {
                entrada: entrada_audio,
            });
            let cola = DispatchQueue::new("com.brayanrojast.elpoderosoobs.mic", None);
            salida.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*delegado)),
                Some(&cola),
            );
            if !sesion.canAddOutput(&salida) {
                sesion.commitConfiguration();
                return Err("no se pudo leer el micrófono".into());
            }
            sesion.addOutput(&salida);
            sesion.commitConfiguration();
            sesion.startRunning();
            log::info!("Micrófono iniciado: {nombre}");
            Ok(SesionAv {
                sesion,
                _delegado: Retained::into_super(delegado),
                _cola: cola,
                ranura: Arc::new(Ranura::default()),
                nombre,
            })
        }
    }
}

impl SalidaCamara {
    fn nueva(ivars: IvarsVideo) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ivars);
        unsafe { msg_send![super(this), init] }
    }
}

impl SalidaMicrofono {
    fn nueva(ivars: IvarsAudio) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ivars);
        unsafe { msg_send![super(this), init] }
    }
}

impl Drop for SesionAv {
    fn drop(&mut self) {
        unsafe { self.sesion.stopRunning() };
        self.ranura.limpiar();
        log::info!("Detenido: {}", self.nombre);
    }
}
