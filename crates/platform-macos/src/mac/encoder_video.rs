//! H.264 por hardware con VideoToolbox. Recibe el NV12 (IOSurface) del compositor sin copias.
#![allow(deprecated)]

use super::ranura::PixelBuffer;
use objc2_core_foundation::{CFArray, CFBoolean, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    kCMVideoCodecType_H264, CMSampleBuffer, CMTime, CMTimeFlags,
    CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
};
use objc2_video_toolbox::{
    kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_AverageBitRate,
    kVTCompressionPropertyKey_DataRateLimits, kVTCompressionPropertyKey_ExpectedFrameRate,
    kVTCompressionPropertyKey_MaxKeyFrameInterval,
    kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration, kVTCompressionPropertyKey_ProfileLevel,
    kVTCompressionPropertyKey_RealTime,
    kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder,
    kVTProfileLevel_H264_High_AutoLevel,
    kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder,
    kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder, VTCompressionSession,
    VTEncodeInfoFlags, VTSession, VTSessionCopyProperty, VTSessionSetProperty,
};
use obs_core::h264;
use obs_core::media::{ConfigVideo, Paquete, PaqueteVideo};
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub type Salida = Arc<dyn Fn(Paquete) + Send + Sync>;

struct Estado {
    salida: Salida,
    base: ConfigVideo,
    parametros: Mutex<Option<(Vec<u8>, Vec<u8>)>>,
    errores: AtomicU64,
    pub frames: AtomicU64,
}

pub struct EncoderVideo {
    sesion: CFRetained<VTCompressionSession>,
    estado: Arc<Estado>,
    pub hardware: bool,
    ultimo_pts: i64,
}

unsafe impl Send for EncoderVideo {}

fn cf<T: objc2_core_foundation::Type>(x: &T) -> &CFType {
    unsafe { &*(x as *const T as *const CFType) }
}

fn tiempo_us(us: i64) -> CMTime {
    CMTime {
        value: us,
        timescale: 1_000_000,
        flags: CMTimeFlags::Valid,
        epoch: 0,
    }
}

fn a_us(t: CMTime) -> Option<i64> {
    if !t.flags.contains(CMTimeFlags::Valid) || t.timescale <= 0 {
        return None;
    }
    Some((t.value as i128 * 1_000_000 / t.timescale as i128) as i64)
}

unsafe extern "C-unwind" fn al_codificar(
    refcon: *mut c_void,
    _frame_refcon: *mut c_void,
    status: i32,
    _flags: VTEncodeInfoFlags,
    sb: *mut CMSampleBuffer,
) {
    let estado = &*(refcon as *const Estado);
    if status != 0 || sb.is_null() {
        if estado.errores.fetch_add(1, Ordering::Relaxed) < 5 {
            log::warn!("VideoToolbox: frame con error {status}");
        }
        return;
    }
    let sb = &*sb;
    // Parámetros SPS/PPS (cambian solo al reconfigurar).
    if let Some(fd) = sb.format_description() {
        let leer = |i: usize| -> Option<Vec<u8>> {
            let mut p: *const u8 = ptr::null();
            let mut n: usize = 0;
            let st = CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                &fd,
                i,
                &mut p,
                &mut n,
                ptr::null_mut(),
                ptr::null_mut(),
            );
            (st == 0 && !p.is_null()).then(|| std::slice::from_raw_parts(p, n).to_vec())
        };
        if let (Some(sps), Some(pps)) = (leer(0), leer(1)) {
            let mut g = estado.parametros.lock().unwrap();
            if g.as_ref() != Some(&(sps.clone(), pps.clone())) {
                *g = Some((sps.clone(), pps.clone()));
                let mut cfg = estado.base.clone();
                cfg.sps = sps;
                cfg.pps = pps;
                (estado.salida)(Paquete::ConfigVideo(Arc::new(cfg)));
            }
        }
    }
    let Some(bloque) = sb.data_buffer() else {
        return;
    };
    let n = bloque.data_length();
    if n == 0 {
        return;
    }
    let mut datos = vec![0u8; n];
    if bloque.copy_data_bytes(0, n, NonNull::new_unchecked(datos.as_mut_ptr().cast())) != 0 {
        return;
    }
    let pts = a_us(sb.presentation_time_stamp()).unwrap_or(0);
    let dts = a_us(sb.decode_time_stamp()).unwrap_or(pts);
    let clave = h264::es_idr(&datos);
    estado.frames.fetch_add(1, Ordering::Relaxed);
    (estado.salida)(Paquete::Video(PaqueteVideo {
        pts_us: pts,
        dts_us: dts,
        clave,
        datos: Arc::from(datos),
    }));
}

fn poner(s: &VTCompressionSession, clave: &CFString, valor: &CFType) {
    let sesion: &VTSession = unsafe { &*(s as *const VTCompressionSession as *const VTSession) };
    let st = unsafe { VTSessionSetProperty(sesion, clave, Some(valor)) };
    if st != 0 {
        log::warn!("VideoToolbox: no se pudo poner {clave}: {st}");
    }
}

impl EncoderVideo {
    pub fn nuevo(
        ancho: u32,
        alto: u32,
        fps: u32,
        bitrate_kbps: u32,
        salida: Salida,
    ) -> Result<EncoderVideo, String> {
        let estado = Arc::new(Estado {
            salida,
            base: ConfigVideo {
                ancho,
                alto,
                fps,
                bitrate_kbps,
                sps: vec![],
                pps: vec![],
            },
            parametros: Mutex::new(None),
            errores: AtomicU64::new(0),
            frames: AtomicU64::new(0),
        });
        let crear = |requerir: bool| -> Result<CFRetained<VTCompressionSession>, i32> {
            let clave = unsafe {
                if requerir {
                    kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder
                } else {
                    kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder
                }
            };
            let spec = super::cf::dic(&[(clave, cf(CFBoolean::new(true)))]);
            let mut s: *mut VTCompressionSession = ptr::null_mut();
            let st = unsafe {
                VTCompressionSession::create(
                    None,
                    ancho as i32,
                    alto as i32,
                    kCMVideoCodecType_H264,
                    Some(&spec),
                    None,
                    None,
                    Some(al_codificar),
                    Arc::as_ptr(&estado) as *mut c_void,
                    NonNull::from(&mut s),
                )
            };
            match NonNull::new(s) {
                Some(p) if st == 0 => Ok(unsafe { CFRetained::from_raw(p) }),
                _ => Err(st),
            }
        };
        let (sesion, forzado) = match crear(true) {
            Ok(s) => (s, true),
            Err(e) => {
                log::warn!(
                    "Encoder por hardware obligatorio no disponible ({e}); se intenta preferido"
                );
                (
                    crear(false)
                        .map_err(|e| format!("VideoToolbox no pudo crear el encoder: {e}"))?,
                    false,
                )
            }
        };
        unsafe {
            poner(
                &sesion,
                kVTCompressionPropertyKey_RealTime,
                cf(CFBoolean::new(true)),
            );
            poner(
                &sesion,
                kVTCompressionPropertyKey_ProfileLevel,
                cf(kVTProfileLevel_H264_High_AutoLevel),
            );
            poner(
                &sesion,
                kVTCompressionPropertyKey_AllowFrameReordering,
                cf(CFBoolean::new(false)),
            );
            let bps = CFNumber::new_i32((bitrate_kbps * 1000) as i32);
            poner(&sesion, kVTCompressionPropertyKey_AverageBitRate, cf(&*bps));
            // Tope: 1,5× el promedio en ventanas de 1 s (los servicios de streaming castigan los picos).
            let bytes = CFNumber::new_i32((bitrate_kbps * 1000 / 8 * 3 / 2) as i32);
            let seg = CFNumber::new_f64(1.0);
            let limites = CFArray::from_CFTypes(&[cf(&*bytes), cf(&*seg)]);
            poner(
                &sesion,
                kVTCompressionPropertyKey_DataRateLimits,
                cf(&*limites),
            );
            let gop = CFNumber::new_i32((fps * 2) as i32);
            poner(
                &sesion,
                kVTCompressionPropertyKey_MaxKeyFrameInterval,
                cf(&*gop),
            );
            let dos = CFNumber::new_f64(2.0);
            poner(
                &sesion,
                kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration,
                cf(&*dos),
            );
            let fpsn = CFNumber::new_i32(fps as i32);
            poner(
                &sesion,
                kVTCompressionPropertyKey_ExpectedFrameRate,
                cf(&*fpsn),
            );
        }
        let mut hardware = forzado;
        unsafe {
            let sesion_vt: &VTSession =
                &*(&*sesion as *const VTCompressionSession as *const VTSession);
            let mut v: *const c_void = ptr::null();
            if VTSessionCopyProperty(
                sesion_vt,
                kVTCompressionPropertyKey_UsingHardwareAcceleratedVideoEncoder,
                None,
                (&mut v as *mut *const c_void).cast(),
            ) == 0
                && !v.is_null()
            {
                let b = CFRetained::from_raw(NonNull::new_unchecked(v as *mut CFBoolean));
                hardware = b.as_bool();
            }
        }
        log::info!(
            "Encoder H.264 {ancho}×{alto}@{fps} {bitrate_kbps} kbps — hardware: {}",
            if hardware { "sí" } else { "NO" }
        );
        Ok(EncoderVideo {
            sesion,
            estado,
            hardware,
            ultimo_pts: i64::MIN,
        })
    }

    /// Codifica un frame. `pts_us` debe crecer siempre.
    pub fn codificar(&mut self, pb: &PixelBuffer, pts_us: i64, duracion_us: i64) {
        if pts_us <= self.ultimo_pts {
            return;
        }
        self.ultimo_pts = pts_us;
        let mut flags = VTEncodeInfoFlags(0);
        let st = unsafe {
            self.sesion.encode_frame(
                &pb.0,
                tiempo_us(pts_us),
                tiempo_us(duracion_us),
                None,
                ptr::null_mut(),
                &mut flags,
            )
        };
        if st != 0 && self.estado.errores.fetch_add(1, Ordering::Relaxed) < 5 {
            log::warn!("VideoToolbox: encode_frame {st}");
        }
    }

    pub fn frames(&self) -> u64 {
        self.estado.frames.load(Ordering::Relaxed)
    }
}

impl Drop for EncoderVideo {
    fn drop(&mut self) {
        unsafe {
            let _ = self.sesion.complete_frames(CMTime {
                value: 0,
                timescale: 0,
                flags: CMTimeFlags(0),
                epoch: 0,
            });
            self.sesion.invalidate();
        }
    }
}
