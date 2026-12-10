//! Videos (MP4, MOV, M4V) con AVPlayer.
//!
//! - La imagen sale de `AVPlayerItemVideoOutput` como CVPixelBuffer con IOSurface: va directo a la GPU.
//! - El audio se saca con un `MTAudioProcessingTap` y entra a la mezcla del directo (a 48 kHz).
//!   Por defecto no suena en los parlantes del Mac (así el micrófono no lo vuelve a captar).
//! - AVPlayer y AVPlayerItem solo se tocan en el hilo principal.

use super::audio::EntradaMedia;
use super::ranura::PixelBuffer;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_av_foundation::{
    AVMediaTypeAudio, AVMediaTypeVideo, AVMutableAudioMix, AVMutableAudioMixInputParameters,
    AVPlayer, AVPlayerActionAtItemEnd, AVPlayerItem, AVPlayerItemStatus, AVPlayerItemVideoOutput,
    AVPlayerTimeControlStatus, AVURLAsset,
};
use objc2_core_audio_types::{
    kAudioFormatFlagIsFloat, kAudioFormatFlagIsNonInterleaved, AudioBuffer, AudioBufferList,
    AudioStreamBasicDescription,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMItemCount, CMTime, CMTimeFlags};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, NSURL};
use objc2_media_toolbox::{
    kMTAudioProcessingTapCallbacksVersion_0, kMTAudioProcessingTapCreationFlag_PostEffects,
    MTAudioProcessingTap, MTAudioProcessingTapCallbacks, MTAudioProcessingTapFlags,
};
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Extensiones que se ofrecen al elegir un video.
pub const EXTENSIONES: &[&str] = &["mp4", "mov", "m4v"];

/// Lo que solo se puede usar en el hilo principal.
struct Jugador {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
}
// SAFETY: solo se usa dentro de `en_principal` (con MainThreadMarker) o se suelta en el hilo principal.
unsafe impl Send for Jugador {}
unsafe impl Sync for Jugador {}

/// La salida de imagen se puede leer desde cualquier hilo.
struct Salida(Retained<AVPlayerItemVideoOutput>);
unsafe impl Send for Salida {}
unsafe impl Sync for Salida {}

struct Compartido {
    jugador: Mutex<Option<Jugador>>,
    salida: Mutex<Option<Salida>>,
    ultimo: Mutex<Option<PixelBuffer>>,
    duracion_ms: AtomicU64,
    /// Ancho y alto del video (0 hasta que se conocen).
    tamano: Mutex<(f32, f32)>,
    bucle: AtomicBool,
    escuchar: Arc<AtomicBool>,
    /// Ya terminó y está esperando volver a empezar (para no pedirlo dos veces).
    reiniciando: AtomicBool,
    /// Ya se pidió el primer cuadro (un «seek» a 0 cuando el video está listo).
    preparado: AtomicBool,
    error: Mutex<Option<String>>,
}

/// Estado para la barra de controles.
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

pub struct Video {
    c: Arc<Compartido>,
}

fn tiempo(ms: u64) -> CMTime {
    CMTime {
        value: ms as i64,
        timescale: 1000,
        flags: CMTimeFlags::Valid,
        epoch: 0,
    }
}

fn a_ms(t: CMTime) -> u64 {
    if !t.flags.contains(CMTimeFlags::Valid) || t.timescale <= 0 || t.value < 0 {
        return 0;
    }
    (t.value as i128 * 1000 / t.timescale as i128) as u64
}

fn en_principal(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    match MainThreadMarker::new() {
        Some(mtm) => f(mtm),
        None => DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                f(mtm);
            }
        }),
    }
}

impl Video {
    pub fn abrir(ruta: &str, media: Arc<EntradaMedia>) -> Result<Video, String> {
        if !std::path::Path::new(ruta).is_file() {
            return Err("no se encontró el archivo del video".into());
        }
        let c = Arc::new(Compartido {
            jugador: Mutex::new(None),
            salida: Mutex::new(None),
            ultimo: Mutex::new(None),
            duracion_ms: AtomicU64::new(0),
            tamano: Mutex::new((0.0, 0.0)),
            bucle: AtomicBool::new(false),
            escuchar: Arc::new(AtomicBool::new(false)),
            reiniciando: AtomicBool::new(false),
            preparado: AtomicBool::new(false),
            error: Mutex::new(None),
        });
        let c2 = c.clone();
        let ruta = ruta.to_string();
        en_principal(move |mtm| {
            if let Err(e) = crear(mtm, &ruta, &c2, media) {
                log::warn!("Video: {e}");
                if let Ok(mut g) = c2.error.lock() {
                    *g = Some(e);
                }
            }
        });
        Ok(Video { c })
    }

    /// Desde el principio, sin mostrar el último cuadro de la vez anterior (stinger).
    pub fn lanzar(&self) {
        if let Ok(mut u) = self.c.ultimo.lock() {
            *u = None;
        }
        let c = self.c.clone();
        en_principal(move |_| {
            if let Ok(g) = c.jugador.lock() {
                if let Some(j) = g.as_ref() {
                    unsafe {
                        j.player.seekToTime_toleranceBefore_toleranceAfter(
                            tiempo(0),
                            tiempo(0),
                            tiempo(0),
                        );
                        j.player.play();
                    }
                }
            }
        });
    }

    /// Último cuadro del video (lo pide el compositor en cada frame).
    pub fn cuadro(&self) -> Option<PixelBuffer> {
        if let Ok(g) = self.c.salida.lock() {
            if let Some(s) = g.as_ref() {
                let ahora = objc2_quartz_core::CACurrentMediaTime();
                let t = unsafe { s.0.itemTimeForHostTime(ahora) };
                if unsafe { s.0.hasNewPixelBufferForItemTime(t) } {
                    let pb = unsafe {
                        s.0.copyPixelBufferForItemTime_itemTimeForDisplay(t, ptr::null_mut())
                    };
                    if let Some(pb) = pb {
                        let crudo = Retained::into_raw(pb);
                        if let Some(nn) = NonNull::new(crudo) {
                            // SAFETY: `copy…` devuelve +1; pasa a manos de CFRetained.
                            let cf = unsafe { CFRetained::from_raw(nn) };
                            if let Ok(mut u) = self.c.ultimo.lock() {
                                *u = Some(PixelBuffer(cf));
                            }
                        }
                    }
                }
                // Al terminar: volver a empezar si está en bucle.
                let dur = self.c.duracion_ms.load(Ordering::Relaxed);
                if self.c.bucle.load(Ordering::Relaxed)
                    && dur > 0
                    && a_ms(t) + 60 >= dur
                    && !self.c.reiniciando.swap(true, Ordering::Relaxed)
                {
                    let c = self.c.clone();
                    en_principal(move |_| {
                        if let Ok(g) = c.jugador.lock() {
                            if let Some(j) = g.as_ref() {
                                unsafe {
                                    j.player.seekToTime_toleranceBefore_toleranceAfter(
                                        tiempo(0),
                                        tiempo(0),
                                        tiempo(0),
                                    );
                                    j.player.play();
                                }
                            }
                        }
                        c.reiniciando.store(false, Ordering::Relaxed);
                    });
                }
            }
        }
        self.c.ultimo.lock().ok().and_then(|g| g.clone())
    }

    pub fn aspecto(&self) -> Option<f32> {
        let (w, h) = *self.c.tamano.lock().ok()?;
        (w > 0.0 && h > 0.0).then(|| w / h)
    }

    pub fn error(&self) -> Option<String> {
        self.c.error.lock().ok().and_then(|g| g.clone())
    }

    /// Estado para la interfaz. Llamar desde el hilo principal.
    pub fn estado(&self) -> EstadoVideo {
        let mut e = EstadoVideo {
            duracion_ms: self.c.duracion_ms.load(Ordering::Relaxed),
            bucle: self.c.bucle.load(Ordering::Relaxed),
            escuchar: self.c.escuchar.load(Ordering::Relaxed),
            ..Default::default()
        };
        if MainThreadMarker::new().is_some() {
            if let Ok(g) = self.c.jugador.lock() {
                if let Some(j) = g.as_ref() {
                    unsafe {
                        let estado_item = j.item.status();
                        if estado_item == AVPlayerItemStatus::ReadyToPlay
                            && !self.c.preparado.swap(true, Ordering::Relaxed)
                        {
                            // Con el video pausado, un seek hace que entregue el primer cuadro.
                            j.player.seekToTime_toleranceBefore_toleranceAfter(
                                tiempo(0),
                                tiempo(0),
                                tiempo(0),
                            );
                        }
                        if estado_item == AVPlayerItemStatus::Failed {
                            if let Ok(mut err) = self.c.error.lock() {
                                if err.is_none() {
                                    *err = Some("macOS no puede reproducir este video".into());
                                }
                            }
                        }
                        e.posicion_ms = a_ms(j.player.currentTime()).min(e.duracion_ms);
                        e.reproduciendo =
                            j.player.timeControlStatus() != AVPlayerTimeControlStatus::Paused;
                    }
                }
            }
        }
        e
    }

    pub fn controlar(&self, a: AccionVideo) {
        match a {
            AccionVideo::Bucle => {
                self.c.bucle.fetch_xor(true, Ordering::Relaxed);
                return;
            }
            AccionVideo::Escuchar => {
                self.c.escuchar.fetch_xor(true, Ordering::Relaxed);
                return;
            }
            _ => {}
        }
        let c = self.c.clone();
        en_principal(move |_| {
            let Ok(g) = c.jugador.lock() else {
                return;
            };
            let Some(j) = g.as_ref() else {
                return;
            };
            let dur = c.duracion_ms.load(Ordering::Relaxed);
            let p = &j.player;
            unsafe {
                let actual = a_ms(p.currentTime());
                let ir = |ms: u64| {
                    let ms = if dur > 0 { ms.min(dur) } else { ms };
                    p.seekToTime_toleranceBefore_toleranceAfter(tiempo(ms), tiempo(0), tiempo(0));
                };
                match a {
                    AccionVideo::Alternar => {
                        if p.timeControlStatus() == AVPlayerTimeControlStatus::Paused {
                            // Terminado: empezar de nuevo.
                            if dur > 0 && actual + 100 >= dur {
                                ir(0);
                            }
                            p.play();
                        } else {
                            p.pause();
                        }
                    }
                    AccionVideo::Saltar(s) => {
                        ir((actual as i64 + s * 1000).max(0) as u64);
                    }
                    AccionVideo::Ir(f) => ir((f.clamp(0.0, 1.0) as f64 * dur as f64) as u64),
                    AccionVideo::Reiniciar => {
                        p.pause();
                        ir(0);
                    }
                    AccionVideo::Bucle | AccionVideo::Escuchar => {}
                }
            }
        });
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        let j = self.c.jugador.lock().ok().and_then(|mut g| g.take());
        if let Ok(mut g) = self.c.salida.lock() {
            *g = None;
        }
        if let Some(j) = j {
            // Pausar y soltar en el hilo principal.
            en_principal(move |_| {
                unsafe { j.player.pause() };
                drop(j);
            });
        }
    }
}

fn crear(
    mtm: MainThreadMarker,
    ruta: &str,
    c: &Arc<Compartido>,
    media: Arc<EntradaMedia>,
) -> Result<(), String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(ruta));
    let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
    let item = unsafe { AVPlayerItem::playerItemWithAsset(&asset, mtm) };

    // Imagen: BGRA con IOSurface, lista para Metal.
    let claves = [
        NSString::from_str("PixelFormatType"),
        NSString::from_str("MetalCompatibility"),
        NSString::from_str("IOSurfaceProperties"),
    ];
    let bgra = NSNumber::new_u32(u32::from_be_bytes(*b"BGRA"));
    let si = NSNumber::new_bool(true);
    let vacio = NSDictionary::<NSString, AnyObject>::new();
    let claves_ref: Vec<&NSString> = claves.iter().map(|k| &**k).collect();
    let valores: [&AnyObject; 3] = [bgra.as_ref(), si.as_ref(), vacio.as_ref()];
    let atributos = NSDictionary::<NSString, AnyObject>::from_slices(&claves_ref, &valores);
    let salida = unsafe {
        AVPlayerItemVideoOutput::initWithPixelBufferAttributes(
            AVPlayerItemVideoOutput::alloc(),
            Some(&atributos),
        )
    };
    unsafe { item.addOutput(&salida) };

    #[allow(deprecated)]
    unsafe {
        if let Some(tipo) = AVMediaTypeVideo {
            if let Some(v) = asset.tracksWithMediaType(tipo).firstObject() {
                let n = v.naturalSize();
                let t = v.preferredTransform();
                // Video grabado en vertical (celular): el ancho y el alto vienen girados.
                let girado = t.b.abs() > 0.5 && t.c.abs() > 0.5;
                let (w, h) = if girado {
                    (n.height, n.width)
                } else {
                    (n.width, n.height)
                };
                if let Ok(mut g) = c.tamano.lock() {
                    *g = (w as f32, h as f32);
                }
            }
        }
        c.duracion_ms
            .store(a_ms(asset.duration()), Ordering::Relaxed);
        // Audio: tap hacia la mezcla del directo.
        if let Some(tipo) = AVMediaTypeAudio {
            if let Some(pista) = asset.tracksWithMediaType(tipo).firstObject() {
                match crear_tap(media, c.escuchar.clone()) {
                    Some(tap) => {
                        let params =
                            AVMutableAudioMixInputParameters::audioMixInputParametersWithTrack(
                                Some(&pista),
                            );
                        params.setAudioTapProcessor(Some(&tap));
                        let mezcla = AVMutableAudioMix::audioMix();
                        let lista = NSArray::from_retained_slice(&[Retained::into_super(params)]);
                        mezcla.setInputParameters(&lista);
                        item.setAudioMix(Some(&mezcla));
                    }
                    None => log::warn!("Video: no se pudo enganchar el audio"),
                }
            }
        }
    }

    let player = unsafe { AVPlayer::playerWithPlayerItem(Some(&item), mtm) };
    unsafe { player.setActionAtItemEnd(AVPlayerActionAtItemEnd::Pause) };
    if let Ok(mut g) = c.salida.lock() {
        *g = Some(Salida(salida));
    }
    if let Ok(mut g) = c.jugador.lock() {
        *g = Some(Jugador { player, item });
    }
    log::info!(
        "Video abierto: {} s",
        c.duracion_ms.load(Ordering::Relaxed) / 1000
    );
    Ok(())
}

// ---------- Audio: MTAudioProcessingTap ----------

/// Estado del tap (vive en su "storage" hasta `finalize`).
struct Tap {
    media: Arc<EntradaMedia>,
    escuchar: Arc<AtomicBool>,
    tasa: f64,
    float: bool,
    planar: bool,
    canales: usize,
    /// Posición fraccionaria del remuestreo, relativa al bloque actual (≥ -1).
    fase: f64,
    previo: [f32; 2],
    entrada: Vec<f32>,
    salida: Vec<f32>,
}

fn crear_tap(
    media: Arc<EntradaMedia>,
    escuchar: Arc<AtomicBool>,
) -> Option<CFRetained<MTAudioProcessingTap>> {
    let estado = Box::new(Tap {
        media,
        escuchar,
        tasa: 48_000.0,
        float: true,
        planar: true,
        canales: 2,
        fase: 0.0,
        previo: [0.0; 2],
        entrada: Vec::new(),
        salida: Vec::new(),
    });
    let mut cb = MTAudioProcessingTapCallbacks {
        version: kMTAudioProcessingTapCallbacksVersion_0,
        clientInfo: Box::into_raw(estado).cast(),
        init: Some(tap_init),
        finalize: Some(tap_finalize),
        prepare: Some(tap_prepare),
        unprepare: Some(tap_unprepare),
        process: Some(tap_process),
    };
    let mut tap: *const MTAudioProcessingTap = ptr::null();
    let st = unsafe {
        MTAudioProcessingTap::create(
            None,
            NonNull::from(&mut cb),
            kMTAudioProcessingTapCreationFlag_PostEffects,
            NonNull::from(&mut tap),
        )
    };
    if st != 0 || tap.is_null() {
        // El tap no se creó: liberar el estado nosotros.
        drop(unsafe { Box::from_raw(cb.clientInfo as *mut Tap) });
        return None;
    }
    // SAFETY: MTAudioProcessingTapCreate devuelve +1.
    Some(unsafe { CFRetained::from_raw(NonNull::new_unchecked(tap as *mut _)) })
}

unsafe fn estado_de<'a>(tap: NonNull<MTAudioProcessingTap>) -> &'a mut Tap {
    &mut *(tap.as_ref().storage().as_ptr() as *mut Tap)
}

unsafe extern "C-unwind" fn tap_init(
    _tap: NonNull<MTAudioProcessingTap>,
    client_info: *mut c_void,
    storage_out: NonNull<*mut c_void>,
) {
    *storage_out.as_ptr() = client_info;
}

unsafe extern "C-unwind" fn tap_finalize(tap: NonNull<MTAudioProcessingTap>) {
    let p = tap.as_ref().storage().as_ptr() as *mut Tap;
    drop(Box::from_raw(p));
}

unsafe extern "C-unwind" fn tap_prepare(
    tap: NonNull<MTAudioProcessingTap>,
    max_frames: CMItemCount,
    formato: NonNull<AudioStreamBasicDescription>,
) {
    let e = estado_de(tap);
    let f = *formato.as_ptr();
    e.tasa = if f.mSampleRate > 1000.0 {
        f.mSampleRate
    } else {
        48_000.0
    };
    e.float = f.mFormatFlags & kAudioFormatFlagIsFloat != 0 && f.mBitsPerChannel == 32;
    e.planar = f.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0;
    e.canales = f.mChannelsPerFrame.max(1) as usize;
    e.fase = 0.0;
    e.previo = [0.0; 2];
    let max = (max_frames.max(512) as usize) + 8;
    let razon = (48_000.0 / e.tasa).max(1.0);
    // Aquí se reserva memoria una sola vez (no en el hilo de audio de cada bloque).
    e.entrada = vec![0.0; max * 2];
    e.salida = vec![0.0; ((max as f64 * razon).ceil() as usize + 8) * 2];
}

unsafe extern "C-unwind" fn tap_unprepare(_tap: NonNull<MTAudioProcessingTap>) {}

unsafe extern "C-unwind" fn tap_process(
    tap: NonNull<MTAudioProcessingTap>,
    frames: CMItemCount,
    _flags: MTAudioProcessingTapFlags,
    lista: NonNull<AudioBufferList>,
    frames_out: NonNull<CMItemCount>,
    flags_out: NonNull<MTAudioProcessingTapFlags>,
) {
    let st = tap.as_ref().source_audio(
        frames,
        lista,
        flags_out.as_ptr(),
        ptr::null_mut(),
        frames_out.as_ptr(),
    );
    if st != 0 {
        return;
    }
    let e = estado_de(tap);
    let n = (*frames_out.as_ptr()).max(0) as usize;
    let n = n.min(e.entrada.len() / 2);
    let l = lista.as_ptr();
    let nb = (*l).mNumberBuffers as usize;
    let bufs = (*l).mBuffers.as_ptr();
    if nb > 0 && n > 0 && e.float {
        let b0: &AudioBuffer = &*bufs;
        let b1: &AudioBuffer = if nb > 1 { &*bufs.add(1) } else { b0 };
        let leer = |b: &AudioBuffer, i: usize| -> f32 {
            let total = b.mDataByteSize as usize / 4;
            if b.mData.is_null() || i >= total {
                0.0
            } else {
                *(b.mData as *const f32).add(i)
            }
        };
        for f in 0..n {
            let (izq, der) = if e.planar {
                (leer(b0, f), leer(b1, f))
            } else if e.canales >= 2 {
                (leer(b0, f * e.canales), leer(b0, f * e.canales + 1))
            } else {
                let m = leer(b0, f);
                (m, m)
            };
            e.entrada[2 * f] = izq;
            e.entrada[2 * f + 1] = der;
        }
        // Remuestreo lineal a 48 kHz.
        let paso = e.tasa / 48_000.0;
        let mut t = e.fase;
        let mut k = 0usize;
        let ultimo = (n - 1) as f64;
        while t <= ultimo && k + 2 <= e.salida.len() {
            let i = t.floor();
            let fr = (t - i) as f32;
            let i = i as isize;
            for ch in 0..2 {
                let a = if i < 0 {
                    e.previo[ch]
                } else {
                    e.entrada[2 * i as usize + ch]
                };
                let b = if (i + 1) as usize >= n {
                    a
                } else {
                    e.entrada[2 * (i + 1) as usize + ch]
                };
                e.salida[k + ch] = a + (b - a) * fr;
            }
            k += 2;
            t += paso;
        }
        e.fase = t - n as f64;
        e.previo = [e.entrada[2 * (n - 1)], e.entrada[2 * (n - 1) + 1]];
        if let Ok(mut p) = e.media.productor.try_lock() {
            let m = k.min(p.slots()) & !1;
            if let Ok(mut ch) = p.write_chunk_uninit(m) {
                let (a, b) = ch.as_mut_slices();
                let la = a.len();
                for (i, x) in a.iter_mut().enumerate() {
                    x.write(e.salida[i]);
                }
                for (i, x) in b.iter_mut().enumerate() {
                    x.write(e.salida[la + i]);
                }
                ch.commit_all();
            }
        }
    }
    // Sin "escuchar": silencio en los parlantes (el directo igual lo recibe).
    if !e.escuchar.load(Ordering::Relaxed) {
        for i in 0..nb {
            let b = &*bufs.add(i);
            if !b.mData.is_null() {
                ptr::write_bytes(b.mData as *mut u8, 0, b.mDataByteSize as usize);
            }
        }
    }
}
