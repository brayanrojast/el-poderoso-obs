//! Motor de audio: mezcla mic + sistema a 48 kHz estéreo, sincronizado con el reloj maestro, y codifica AAC.
//!
//! - Las capturas empujan PCM a ring buffers SPSC (rtrb).
//! - El hilo de mezcla (tiempo real) no usa locks ni allocations: buffers fijos y atómicos.
//! - El hilo del encoder AAC lee bloques mezclados y produce paquetes con su timestamp.

use super::entrada_audio::EntradaAudio;
use objc2_audio_toolbox::{
    kAudioConverterEncodeBitRate, kAudioConverterPrimeInfo,
    kAudioConverterPropertyMaximumOutputPacketSize, AudioConverterDispose,
    AudioConverterFillComplexBuffer, AudioConverterGetProperty, AudioConverterNew,
    AudioConverterPrimeInfo, AudioConverterRef, AudioConverterSetProperty,
};
use objc2_core_audio_types::{
    kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked, kAudioFormatLinearPCM, kAudioFormatMPEG4AAC,
    AudioBuffer, AudioBufferList, AudioStreamBasicDescription, AudioStreamPacketDescription,
};
use obs_core::aac::MUESTRAS_POR_FRAME;
use obs_core::audio::{self, BLOQUE, CANALES, SAMPLE_RATE};
use obs_core::clock::Reloj;
use obs_core::media::{ConfigAudio, Paquete, PaqueteAudio};
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MUESTRAS_BLOQUE: usize = BLOQUE * CANALES;
/// Retraso del mezclador respecto al reloj: margen para que lleguen las muestras.
const LATENCIA_US: i64 = 40_000;
/// Si una fuente acumula más que esto, se descarta lo viejo (resincroniza).
const MAX_ACUMULADO: usize = SAMPLE_RATE as usize * CANALES * 15 / 100;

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

/// Controles y medidores compartidos con la interfaz.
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
    /// Bloques que no llegaron al encoder (Mac en reposo, desborde): se suman al tiempo para no desincronizar.
    pub bloques_saltados: AtomicU64,
    pub detener: AtomicBool,
}

pub type SalidaPaquetes = Arc<Mutex<Option<Arc<dyn Fn(Paquete) + Send + Sync>>>>;

pub struct MotorAudio {
    pub control: Arc<ControlAudio>,
    /// Donde el encoder entrega paquetes AAC (None = no se está codificando).
    pub salida: SalidaPaquetes,
    pub bitrate_kbps: Arc<AtomicU32>,
    hilos: Vec<std::thread::JoinHandle<()>>,
}

/// Entrada de audio de los videos. La escriben los hilos de reproducción de AVFoundation
/// (con `try_lock`: si está ocupada se pierde ese pedazo, nunca se bloquea el audio).
pub struct EntradaMedia {
    pub productor: Mutex<rtrb::Producer<f32>>,
}

pub type EntradaCompartida = Arc<Mutex<EntradaAudio>>;

fn ring() -> (rtrb::Producer<f32>, rtrb::Consumer<f32>) {
    rtrb::RingBuffer::new(SAMPLE_RATE as usize * CANALES * 2)
}

impl MotorAudio {
    /// Devuelve el motor y las entradas para el micrófono, el audio del sistema y los videos.
    pub fn nuevo(
        reloj: Reloj,
    ) -> (
        MotorAudio,
        EntradaCompartida,
        EntradaCompartida,
        Arc<EntradaMedia>,
    ) {
        let control = Arc::new(ControlAudio {
            vol_mic: AtomicF32::nuevo(1.0),
            vol_sistema: AtomicF32::nuevo(1.0),
            vol_media: AtomicF32::nuevo(1.0),
            pico_mic: [AtomicF32::nuevo(0.0), AtomicF32::nuevo(0.0)],
            pico_sistema: [AtomicF32::nuevo(0.0), AtomicF32::nuevo(0.0)],
            pico_media: [AtomicF32::nuevo(0.0), AtomicF32::nuevo(0.0)],
            pico_master: [AtomicF32::nuevo(0.0), AtomicF32::nuevo(0.0)],
            bloques: AtomicU64::new(0),
            subidas_desborde: AtomicU64::new(0),
            bloques_saltados: AtomicU64::new(0),
            detener: AtomicBool::new(false),
        });
        let (p_mic, c_mic) = ring();
        let (p_sis, c_sis) = ring();
        let (p_med, c_med) = ring();
        let (p_mez, c_mez) = rtrb::RingBuffer::<f32>::new(MUESTRAS_BLOQUE * 64);
        let inicio_us = reloj.ahora_us();
        let salida: SalidaPaquetes = Arc::new(Mutex::new(None));
        let bitrate = Arc::new(AtomicU32::new(160));

        let c1 = control.clone();
        let mezcla = std::thread::Builder::new()
            .name("audio-mezcla".into())
            .spawn(move || hilo_mezcla(reloj, inicio_us, [c_mic, c_sis, c_med], p_mez, c1))
            .expect("hilo audio");
        let c2 = control.clone();
        let s2 = salida.clone();
        let b2 = bitrate.clone();
        let enc = std::thread::Builder::new()
            .name("audio-aac".into())
            .spawn(move || hilo_encoder(inicio_us, c_mez, s2, b2, c2))
            .expect("hilo aac");
        (
            MotorAudio {
                control,
                salida,
                bitrate_kbps: bitrate,
                hilos: vec![mezcla, enc],
            },
            Arc::new(Mutex::new(EntradaAudio::nueva(p_mic))),
            Arc::new(Mutex::new(EntradaAudio::nueva(p_sis))),
            Arc::new(EntradaMedia {
                productor: Mutex::new(p_med),
            }),
        )
    }
}

impl Drop for MotorAudio {
    fn drop(&mut self) {
        self.control.detener.store(true, Ordering::Relaxed);
        for h in self.hilos.drain(..) {
            let _ = h.join();
        }
    }
}

/// Lee un bloque de una fuente al buffer `destino`; si falta, rellena con silencio. Sin allocations.
fn leer_fuente(c: &mut rtrb::Consumer<f32>, destino: &mut [f32; MUESTRAS_BLOQUE]) -> bool {
    let mut disponibles = c.slots();
    if disponibles > MAX_ACUMULADO {
        // Demasiado atrasada: tirar lo viejo y quedarse con lo reciente.
        let tirar = (disponibles - MUESTRAS_BLOQUE * 2) & !1;
        if let Ok(ch) = c.read_chunk(tirar) {
            ch.commit_all();
        }
        disponibles = c.slots();
    }
    let n = disponibles.min(MUESTRAS_BLOQUE) & !1;
    if let Ok(ch) = c.read_chunk(n) {
        let (a, b) = ch.as_slices();
        destino[..a.len()].copy_from_slice(a);
        destino[a.len()..a.len() + b.len()].copy_from_slice(b);
        ch.commit_all();
    }
    for x in destino[n..].iter_mut() {
        *x = 0.0;
    }
    n > 0
}

fn hilo_mezcla(
    reloj: Reloj,
    inicio_us: i64,
    fuentes: [rtrb::Consumer<f32>; 3],
    mut salida: rtrb::Producer<f32>,
    control: Arc<ControlAudio>,
) {
    let [mut mic, mut sis, mut med] = fuentes;
    let mut b_mic = [0f32; MUESTRAS_BLOQUE];
    let mut b_sis = [0f32; MUESTRAS_BLOQUE];
    let mut b_med = [0f32; MUESTRAS_BLOQUE];
    let mut mezcla = [0f32; MUESTRAS_BLOQUE];
    let mut hechos: u64 = 0;
    let periodo_us = BLOQUE as f64 * 1e6 / SAMPLE_RATE as f64;
    while !control.detener.load(Ordering::Relaxed) {
        let ahora = reloj.ahora_us() - inicio_us - LATENCIA_US;
        let objetivo = if ahora > 0 {
            (ahora as f64 / periodo_us) as u64
        } else {
            0
        };
        // Si el hilo se durmió mucho (por ejemplo, el Mac en reposo), saltar en vez de mezclar en ráfaga.
        if objetivo > hechos + 50 {
            control
                .bloques_saltados
                .fetch_add(objetivo - hechos, Ordering::Relaxed);
            hechos = objetivo;
        }
        while hechos < objetivo {
            let hay_mic = leer_fuente(&mut mic, &mut b_mic);
            let hay_sis = leer_fuente(&mut sis, &mut b_sis);
            let hay_med = leer_fuente(&mut med, &mut b_med);
            let (gm, gs) = (control.vol_mic.leer(), control.vol_sistema.leer());
            let gv = control.vol_media.leer();
            mezcla.fill(0.0);
            audio::mezclar_en(&mut mezcla, &b_mic, gm);
            audio::mezclar_en(&mut mezcla, &b_sis, gs);
            audio::mezclar_en(&mut mezcla, &b_med, gv);
            let pv = audio::picos(&b_med);
            audio::limitar(&mut mezcla);
            let pm = audio::picos(&b_mic);
            let ps = audio::picos(&b_sis);
            let pt = audio::picos(&mezcla);
            let caida = 0.85;
            for c in 0..2 {
                control.pico_mic[c].poner(audio::caer(
                    control.pico_mic[c].leer(),
                    if hay_mic { pm[c] * gm } else { 0.0 },
                    caida,
                ));
                control.pico_sistema[c].poner(audio::caer(
                    control.pico_sistema[c].leer(),
                    if hay_sis { ps[c] * gs } else { 0.0 },
                    caida,
                ));
                control.pico_media[c].poner(audio::caer(
                    control.pico_media[c].leer(),
                    if hay_med { pv[c] * gv } else { 0.0 },
                    caida,
                ));
                control.pico_master[c].poner(audio::caer(
                    control.pico_master[c].leer(),
                    pt[c],
                    caida,
                ));
            }
            // Siempre se entrega un bloque por periodo: así el encoder cuenta el tiempo exacto.
            match salida.write_chunk_uninit(MUESTRAS_BLOQUE) {
                Ok(mut ch) => {
                    let (a, b) = ch.as_mut_slices();
                    let la = a.len();
                    for (i, x) in a.iter_mut().enumerate() {
                        x.write(mezcla[i]);
                    }
                    for (i, x) in b.iter_mut().enumerate() {
                        x.write(mezcla[la + i]);
                    }
                    // SAFETY: se escribieron todas las posiciones del chunk.
                    unsafe { ch.commit_all() };
                }
                Err(_) => {
                    control.subidas_desborde.fetch_add(1, Ordering::Relaxed);
                    control.bloques_saltados.fetch_add(1, Ordering::Relaxed);
                }
            }
            hechos += 1;
            control.bloques.store(hechos, Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Estado que lee la función de entrada del AudioConverter.
struct Entrada {
    pcm: [f32; MUESTRAS_BLOQUE],
    disponible: bool,
}

const SIN_DATOS: i32 = 0x6e6f6474; // 'nodt'

unsafe extern "C-unwind" fn proveer(
    _conv: AudioConverterRef,
    paquetes: NonNull<u32>,
    datos: NonNull<AudioBufferList>,
    _desc: *mut *mut AudioStreamPacketDescription,
    usuario: *mut c_void,
) -> i32 {
    let e = &mut *(usuario as *mut Entrada);
    if !e.disponible {
        *paquetes.as_ptr() = 0;
        return SIN_DATOS;
    }
    let l = datos.as_ptr();
    (*l).mNumberBuffers = 1;
    (*l).mBuffers[0] = AudioBuffer {
        mNumberChannels: CANALES as u32,
        mDataByteSize: (MUESTRAS_BLOQUE * 4) as u32,
        mData: e.pcm.as_mut_ptr().cast(),
    };
    *paquetes.as_ptr() = BLOQUE as u32;
    e.disponible = false;
    0
}

struct Aac {
    conv: AudioConverterRef,
    entrada: Box<Entrada>,
    salida: Vec<u8>,
    adelanto: u32,
    bitrate_kbps: u32,
}

impl Aac {
    fn nuevo(bitrate_kbps: u32) -> Result<Aac, String> {
        let mut origen = AudioStreamBasicDescription {
            mSampleRate: SAMPLE_RATE as f64,
            mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
            mBytesPerPacket: (CANALES * 4) as u32,
            mFramesPerPacket: 1,
            mBytesPerFrame: (CANALES * 4) as u32,
            mChannelsPerFrame: CANALES as u32,
            mBitsPerChannel: 32,
            mReserved: 0,
        };
        let mut destino = AudioStreamBasicDescription {
            mSampleRate: SAMPLE_RATE as f64,
            mFormatID: kAudioFormatMPEG4AAC,
            mFormatFlags: 2, // kMPEG4Object_AAC_LC
            mBytesPerPacket: 0,
            mFramesPerPacket: MUESTRAS_POR_FRAME,
            mBytesPerFrame: 0,
            mChannelsPerFrame: CANALES as u32,
            mBitsPerChannel: 0,
            mReserved: 0,
        };
        let mut conv: AudioConverterRef = ptr::null_mut();
        let st = unsafe {
            AudioConverterNew(
                NonNull::from(&mut origen),
                NonNull::from(&mut destino),
                NonNull::from(&mut conv),
            )
        };
        if st != 0 || conv.is_null() {
            return Err(format!("AudioConverterNew: {st}"));
        }
        let mut bps: u32 = bitrate_kbps * 1000;
        unsafe {
            let st = AudioConverterSetProperty(
                conv,
                kAudioConverterEncodeBitRate,
                4,
                NonNull::from(&mut bps).cast(),
            );
            if st != 0 {
                log::warn!("AAC: bitrate {bitrate_kbps} kbps no aceptado ({st})");
            }
        }
        let mut max: u32 = 0;
        let mut tam: u32 = 4;
        unsafe {
            AudioConverterGetProperty(
                conv,
                kAudioConverterPropertyMaximumOutputPacketSize,
                NonNull::from(&mut tam),
                NonNull::from(&mut max).cast(),
            );
        }
        let mut prime = AudioConverterPrimeInfo {
            leadingFrames: 2112,
            trailingFrames: 0,
        };
        let mut tam = std::mem::size_of::<AudioConverterPrimeInfo>() as u32;
        unsafe {
            AudioConverterGetProperty(
                conv,
                kAudioConverterPrimeInfo,
                NonNull::from(&mut tam),
                NonNull::from(&mut prime).cast(),
            );
        }
        log::info!(
            "AAC-LC 48 kHz estéreo {bitrate_kbps} kbps (adelanto {} muestras)",
            prime.leadingFrames
        );
        Ok(Aac {
            conv,
            entrada: Box::new(Entrada {
                pcm: [0.0; MUESTRAS_BLOQUE],
                disponible: false,
            }),
            salida: vec![0u8; (max as usize).max(1536)],
            adelanto: prime.leadingFrames,
            bitrate_kbps,
        })
    }

    /// Codifica un bloque; devuelve los paquetes AAC que salgan (0 o más).
    fn codificar(&mut self, bloque: &[f32], mut emitir: impl FnMut(&[u8])) {
        self.entrada.pcm.copy_from_slice(bloque);
        self.entrada.disponible = true;
        loop {
            let mut lista = AudioBufferList {
                mNumberBuffers: 1,
                mBuffers: [AudioBuffer {
                    mNumberChannels: CANALES as u32,
                    mDataByteSize: self.salida.len() as u32,
                    mData: self.salida.as_mut_ptr().cast(),
                }],
            };
            let mut paquetes: u32 = 1;
            let mut desc = AudioStreamPacketDescription {
                mStartOffset: 0,
                mVariableFramesInPacket: 0,
                mDataByteSize: 0,
            };
            let st = unsafe {
                AudioConverterFillComplexBuffer(
                    self.conv,
                    Some(proveer),
                    (&mut *self.entrada as *mut Entrada).cast(),
                    NonNull::from(&mut paquetes),
                    NonNull::from(&mut lista),
                    &mut desc,
                )
            };
            if paquetes == 0 {
                if st != 0 && st != SIN_DATOS {
                    log::warn!("AAC: error {st}");
                }
                break;
            }
            let n = (desc.mDataByteSize as usize)
                .min(lista.mBuffers[0].mDataByteSize as usize)
                .min(self.salida.len());
            emitir(&self.salida[..n]);
            if st == SIN_DATOS {
                break;
            }
        }
    }
}

impl Drop for Aac {
    fn drop(&mut self) {
        unsafe {
            AudioConverterDispose(self.conv);
        }
    }
}

fn hilo_encoder(
    inicio_us: i64,
    mut entrada: rtrb::Consumer<f32>,
    salida: SalidaPaquetes,
    bitrate: Arc<AtomicU32>,
    control: Arc<ControlAudio>,
) {
    let mut bloque = vec![0f32; MUESTRAS_BLOQUE];
    // Número de bloque desde el inicio (define el tiempo exacto de cada muestra).
    let mut n_bloque: u64 = 0;
    let mut aac: Option<Aac> = None;
    // Muestras de entrada desde que arrancó este encoder, y paquetes producidos.
    let mut base_muestras: i64 = 0;
    let mut paquetes: i64 = 0;
    while !control.detener.load(Ordering::Relaxed) {
        if entrada.slots() < MUESTRAS_BLOQUE {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if let Ok(ch) = entrada.read_chunk(MUESTRAS_BLOQUE) {
            let (a, b) = ch.as_slices();
            bloque[..a.len()].copy_from_slice(a);
            bloque[a.len()..].copy_from_slice(b);
            ch.commit_all();
        }
        let destino = salida.lock().ok().and_then(|g| g.clone());
        match (&destino, aac.is_some()) {
            (Some(_), false) => {
                let kbps = bitrate.load(Ordering::Relaxed);
                match Aac::nuevo(kbps) {
                    Ok(a) => {
                        if let Some(d) = &destino {
                            d(Paquete::ConfigAudio(ConfigAudio {
                                sample_rate: SAMPLE_RATE,
                                canales: CANALES as u8,
                                bitrate_kbps: a.bitrate_kbps,
                            }));
                        }
                        aac = Some(a);
                        base_muestras = n_bloque as i64 * BLOQUE as i64;
                        paquetes = 0;
                    }
                    Err(e) => log::error!("No se pudo crear el encoder AAC: {e}"),
                }
            }
            (None, true) => aac = None,
            _ => {}
        }
        // Los bloques perdidos cuentan como tiempo transcurrido.
        let saltados = control.bloques_saltados.load(Ordering::Relaxed) as i64 * BLOQUE as i64;
        if let (Some(a), Some(d)) = (aac.as_mut(), &destino) {
            let adelanto = a.adelanto as i64 - saltados;
            a.codificar(&bloque, |datos| {
                let muestra = base_muestras + paquetes * MUESTRAS_POR_FRAME as i64 - adelanto;
                let pts = inicio_us + muestra * 1_000_000 / SAMPLE_RATE as i64;
                paquetes += 1;
                d(Paquete::Audio(PaqueteAudio {
                    pts_us: pts,
                    datos: Arc::from(datos),
                }));
            });
        }
        n_bloque += 1;
    }
}
