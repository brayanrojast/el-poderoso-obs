#![allow(deprecated)]
//! Composición en Metal. El lienzo vive en la GPU: capas → textura BGRA privada → NV12 (IOSurface).
//! El NV12 resultante se muestra en la preview (gpui) y se entrega al encoder sin copias.

use super::gpu::Gpu;
use super::ranura::PixelBuffer;
use super::texturas::ImagenCpu;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CFRetained, CFType};
use objc2_core_video::{
    kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2,
    kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2,
    kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2, kCVPixelBufferHeightKey,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, CVAttachmentMode,
    CVBufferSetAttachment, CVMetalTexture, CVMetalTextureCache, CVMetalTextureGetTexture,
    CVPixelBuffer, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    CVPixelBufferPool, CVPixelBufferPoolCreatePixelBuffer,
};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLDevice,
    MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType, MTLRegion,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLSamplerAddressMode, MTLSamplerDescriptor, MTLSamplerMinMagFilter,
    MTLSamplerState, MTLSize, MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor,
    MTLTextureUsage,
};
use std::collections::HashMap;
use std::ptr::{self, NonNull};
use std::sync::Arc;

/// kCVPixelFormatType_420YpCbCr8BiPlanarFullRange ('420f'): lo que pide gpui para mostrar y lo que prefiere VideoToolbox.
pub const NV12_COMPLETO: u32 = u32::from_be_bytes(*b"420f");

/// kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange ('420v'): formato nativo de las cámaras.
pub const NV12_VIDEO: u32 = u32::from_be_bytes(*b"420v");

type Textura = Retained<ProtocolObject<dyn MTLTexture>>;

#[repr(C)]
#[derive(Clone, Copy)]
struct ParamYuv {
    rango_completo: f32,
    bt709: f32,
}

/// Textura(s) de una capa: BGRA, o luma + croma de un NV12.
enum TexCapa {
    Rgb(Textura),
    Yuv(Textura, Textura, ParamYuv),
}

/// Parámetros del filtro de croma (mismo orden que `Croma` en shaders.metal).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ParamCroma {
    /// rgb del color a quitar; el cuarto valor es 1 si el filtro está activo.
    pub color: [f32; 4],
    pub similitud: f32,
    pub suavidad: f32,
    /// 1 si la textura trae alfa sin premultiplicar (videos con transparencia).
    pub premultiplicar: f32,
    pub _relleno: f32,
    /// rgb del borde; el cuarto valor es el grosor en píxeles de un lienzo de 1080 de alto.
    pub borde: [f32; 4],
    /// [tipo (1 rectángulo, 2 redondeada, 3 círculo), -, -, 1 si hay forma o borde].
    /// El compositor lo convierte a [radio, ancho, alto] en píxeles del lienzo.
    pub forma: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ParamCapa {
    rect: [f32; 4],
    uv: [f32; 4],
    opacidad: f32,
    _relleno: [f32; 3],
}

/// Lo que se dibuja en un frame.
pub enum OrigenCapa {
    /// Frame de cámara o captura (BGRA, IOSurface).
    Pixel(PixelBuffer),
    /// Imagen o texto ya rasterizado en CPU (se sube a la GPU una sola vez).
    Imagen(Arc<ImagenCpu>),
}

pub struct CapaDibujo {
    pub origen: OrigenCapa,
    /// Rect normalizado en el lienzo.
    pub rect: [f32; 4],
    /// Región de la textura (u, v, du, dv); du negativo voltea (espejo).
    pub uv: [f32; 4],
    pub opacidad: f32,
    pub croma: ParamCroma,
}

/// Lienzo de salida: pool de pixel buffers NV12 + textura intermedia BGRA.
pub struct Lienzo {
    pub ancho: usize,
    pub alto: usize,
    pool: CFRetained<CVPixelBufferPool>,
    intermedia: Textura,
}

pub struct Compositor {
    gpu: Arc<Gpu>,
    cache: CFRetained<CVMetalTextureCache>,
    pipeline_capa: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    pipeline_capa_yuv: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    pipeline_luma: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    pipeline_croma: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    muestreo: Retained<ProtocolObject<dyn MTLSamplerState>>,
    /// Texturas de imágenes/texto ya subidas, por puntero del Arc.
    subidas: HashMap<usize, (std::sync::Weak<ImagenCpu>, Textura)>,
    /// Texturas de imágenes que ya no se usan, para reutilizarlas con el mismo tamaño
    /// (el chat y el temporizador cambian de imagen seguido: crear una textura nueva cada vez cuesta).
    libres: Vec<Textura>,
    /// Tiempos del último `componer` (µs): subir imágenes y esperar a la GPU.
    pub us_subida: u64,
    pub us_gpu: u64,
    frames: u64,
}

unsafe impl Send for Compositor {}

fn cf<T: objc2_core_foundation::Type>(x: &T) -> &CFType {
    // Todos los tipos CF son CFType.
    unsafe { &*(x as *const T as *const CFType) }
}

impl Compositor {
    pub fn nuevo(gpu: Arc<Gpu>) -> Result<Compositor, String> {
        let dev = &gpu.device;
        let fuente = NSString::from_str(include_str!("shaders.metal"));
        let lib = dev
            .newLibraryWithSource_options_error(&fuente, None)
            .map_err(|e| format!("shaders: {}", e.localizedDescription()))?;
        let funcion = |n: &str| {
            lib.newFunctionWithName(&NSString::from_str(n))
                .ok_or_else(|| format!("falta la función {n}"))
        };
        let pipeline =
            |vs: &str, fs: &str, formato: MTLPixelFormat, mezcla: bool| -> Result<_, String> {
                let d = MTLRenderPipelineDescriptor::new();
                let fv = funcion(vs)?;
                let ff = funcion(fs)?;
                d.setVertexFunction(Some(&fv));
                d.setFragmentFunction(Some(&ff));
                let a = unsafe { d.colorAttachments().objectAtIndexedSubscript(0) };
                a.setPixelFormat(formato);
                if mezcla {
                    a.setBlendingEnabled(true);
                    a.setSourceRGBBlendFactor(MTLBlendFactor::One);
                    a.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                    a.setSourceAlphaBlendFactor(MTLBlendFactor::One);
                    a.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                }
                dev.newRenderPipelineStateWithDescriptor_error(&d)
                    .map_err(|e| format!("pipeline {fs}: {}", e.localizedDescription()))
            };
        let pipeline_capa = pipeline("vs_capa", "fs_capa", MTLPixelFormat::BGRA8Unorm, true)?;
        let pipeline_capa_yuv =
            pipeline("vs_capa", "fs_capa_yuv", MTLPixelFormat::BGRA8Unorm, true)?;
        let pipeline_luma = pipeline("vs_completo", "fs_luma", MTLPixelFormat::R8Unorm, false)?;
        let pipeline_croma = pipeline("vs_completo", "fs_croma", MTLPixelFormat::RG8Unorm, false)?;

        let sd = MTLSamplerDescriptor::new();
        sd.setMinFilter(MTLSamplerMinMagFilter::Linear);
        sd.setMagFilter(MTLSamplerMinMagFilter::Linear);
        sd.setSAddressMode(MTLSamplerAddressMode::ClampToEdge);
        sd.setTAddressMode(MTLSamplerAddressMode::ClampToEdge);
        let muestreo = dev
            .newSamplerStateWithDescriptor(&sd)
            .ok_or("no se pudo crear el sampler")?;

        let mut cache_ptr: *mut CVMetalTextureCache = ptr::null_mut();
        let st = unsafe {
            CVMetalTextureCache::create(None, None, dev, None, NonNull::from(&mut cache_ptr))
        };
        let cache = NonNull::new(cache_ptr)
            .filter(|_| st == 0)
            .map(|p| unsafe { CFRetained::from_raw(p) })
            .ok_or_else(|| format!("CVMetalTextureCache: {st}"))?;

        Ok(Compositor {
            gpu,
            cache,
            pipeline_capa,
            pipeline_capa_yuv,
            pipeline_luma,
            pipeline_croma,
            muestreo,
            subidas: HashMap::new(),
            libres: Vec::new(),
            us_subida: 0,
            us_gpu: 0,
            frames: 0,
        })
    }

    pub fn nuevo_lienzo(&self, ancho: usize, alto: usize) -> Result<Lienzo, String> {
        let (ancho, alto) = (ancho & !1, alto & !1);
        let fmt = objc2_core_foundation::CFNumber::new_i32(NV12_COMPLETO as i32);
        let w = objc2_core_foundation::CFNumber::new_i32(ancho as i32);
        let h = objc2_core_foundation::CFNumber::new_i32(alto as i32);
        let vacio = super::cf::dic(&[]);
        let atributos = unsafe {
            super::cf::dic(&[
                (kCVPixelBufferPixelFormatTypeKey, cf(&*fmt)),
                (kCVPixelBufferWidthKey, cf(&*w)),
                (kCVPixelBufferHeightKey, cf(&*h)),
                (kCVPixelBufferIOSurfacePropertiesKey, cf(&*vacio)),
                (
                    kCVPixelBufferMetalCompatibilityKey,
                    cf(super::cf::booleano(true)),
                ),
            ])
        };
        let mut pool_ptr: *mut CVPixelBufferPool = ptr::null_mut();
        let st = unsafe {
            objc2_core_video::CVPixelBufferPoolCreate(
                None,
                None,
                Some(&atributos),
                NonNull::from(&mut pool_ptr),
            )
        };
        let pool = NonNull::new(pool_ptr)
            .filter(|_| st == 0)
            .map(|p| unsafe { CFRetained::from_raw(p) })
            .ok_or_else(|| format!("CVPixelBufferPool: {st}"))?;

        let td = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                ancho,
                alto,
                false,
            )
        };
        td.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        td.setStorageMode(MTLStorageMode::Private);
        let intermedia = self
            .gpu
            .device
            .newTextureWithDescriptor(&td)
            .ok_or("no se pudo crear la textura del lienzo")?;
        Ok(Lienzo {
            ancho,
            alto,
            pool,
            intermedia,
        })
    }

    fn textura_de(
        &self,
        pb: &CVPixelBuffer,
        formato: MTLPixelFormat,
        ancho: usize,
        alto: usize,
        plano: usize,
    ) -> Option<(CFRetained<CVMetalTexture>, Textura)> {
        let mut t: *mut CVMetalTexture = ptr::null_mut();
        let st = unsafe {
            CVMetalTextureCache::create_texture_from_image(
                None,
                &self.cache,
                pb,
                None,
                formato,
                ancho,
                alto,
                plano,
                NonNull::from(&mut t),
            )
        };
        if st != 0 {
            return None;
        }
        let cvt = unsafe { CFRetained::from_raw(NonNull::new(t)?) };
        let mtl = CVMetalTextureGetTexture(&cvt)?;
        Some((cvt, mtl))
    }

    fn subir(&mut self, img: &Arc<ImagenCpu>) -> Option<Textura> {
        let clave = Arc::as_ptr(img) as usize;
        if let Some((w, t)) = self.subidas.get(&clave) {
            if w.upgrade().is_some() {
                return Some(t.clone());
            }
        }
        let t0 = std::time::Instant::now();
        let r = self.subir_nueva(img, clave);
        self.us_subida += t0.elapsed().as_micros() as u64;
        r
    }

    fn subir_nueva(&mut self, img: &Arc<ImagenCpu>, clave: usize) -> Option<Textura> {
        let t = match self
            .libres
            .iter()
            .position(|t| t.width() == img.ancho && t.height() == img.alto)
        {
            Some(i) => self.libres.swap_remove(i),
            None => self.textura_nueva(img)?,
        };
        let region = MTLRegion {
            origin: MTLOrigin { x: 0, y: 0, z: 0 },
            size: MTLSize {
                width: img.ancho,
                height: img.alto,
                depth: 1,
            },
        };
        unsafe {
            t.replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                region,
                0,
                NonNull::new(img.bgra.as_ptr() as *mut _)?,
                img.ancho * 4,
            );
        }
        self.subidas.insert(clave, (Arc::downgrade(img), t.clone()));
        Some(t)
    }

    fn textura_nueva(&self, img: &ImagenCpu) -> Option<Textura> {
        let td = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                img.ancho,
                img.alto,
                false,
            )
        };
        td.setUsage(MTLTextureUsage::ShaderRead);
        // Managed: la CPU escribe una vez, la GPU dedicada guarda su copia.
        td.setStorageMode(MTLStorageMode::Managed);
        self.gpu.device.newTextureWithDescriptor(&td)
    }

    /// Dibuja las capas y devuelve el frame NV12 listo para la preview y el encoder.
    pub fn componer(&mut self, lienzo: &Lienzo, capas: &[CapaDibujo]) -> Option<PixelBuffer> {
        self.us_subida = 0;
        self.us_gpu = 0;
        // Limpiar texturas de imágenes que ya no se usan.
        // La GPU ya terminó el frame anterior (`componer` la espera), así que se pueden reutilizar.
        let libres = &mut self.libres;
        self.subidas.retain(|_, (w, t)| {
            let viva = w.strong_count() > 0;
            if !viva {
                libres.push(t.clone());
            }
            viva
        });
        // Guardar pocas: las más recientes.
        if self.libres.len() > 6 {
            let sobran = self.libres.len() - 6;
            self.libres.drain(..sobran);
        }

        let mut salida: *mut CVPixelBuffer = ptr::null_mut();
        let st = unsafe {
            CVPixelBufferPoolCreatePixelBuffer(None, &lienzo.pool, NonNull::from(&mut salida))
        };
        if st != 0 {
            return None;
        }
        let salida = unsafe { CFRetained::from_raw(NonNull::new(salida)?) };
        unsafe {
            CVBufferSetAttachment(
                &salida,
                kCVImageBufferYCbCrMatrixKey,
                cf(kCVImageBufferYCbCrMatrix_ITU_R_709_2),
                CVAttachmentMode::ShouldPropagate,
            );
            CVBufferSetAttachment(
                &salida,
                kCVImageBufferColorPrimariesKey,
                cf(kCVImageBufferColorPrimaries_ITU_R_709_2),
                CVAttachmentMode::ShouldPropagate,
            );
            CVBufferSetAttachment(
                &salida,
                kCVImageBufferTransferFunctionKey,
                cf(kCVImageBufferTransferFunction_ITU_R_709_2),
                CVAttachmentMode::ShouldPropagate,
            );
        }
        let (y_cv, y_tex) = self.textura_de(
            &salida,
            MTLPixelFormat::R8Unorm,
            lienzo.ancho,
            lienzo.alto,
            0,
        )?;
        let (c_cv, c_tex) = self.textura_de(
            &salida,
            MTLPixelFormat::RG8Unorm,
            lienzo.ancho / 2,
            lienzo.alto / 2,
            1,
        )?;

        // Texturas de las capas (se mantienen vivas hasta terminar el command buffer).
        let mut vivas: Vec<CFRetained<CVMetalTexture>> = vec![y_cv, c_cv];
        let mut dibujos: Vec<(TexCapa, ParamCapa, ParamCroma)> = Vec::with_capacity(capas.len());
        for c in capas {
            let tex = match &c.origen {
                OrigenCapa::Pixel(pb) => {
                    let w = CVPixelBufferGetWidth(&pb.0);
                    let h = CVPixelBufferGetHeight(&pb.0);
                    let formato = CVPixelBufferGetPixelFormatType(&pb.0);
                    if formato == NV12_VIDEO || formato == NV12_COMPLETO {
                        let y = self.textura_de(&pb.0, MTLPixelFormat::R8Unorm, w, h, 0);
                        let c = self.textura_de(&pb.0, MTLPixelFormat::RG8Unorm, w / 2, h / 2, 1);
                        match (y, c) {
                            (Some((ycv, yt)), Some((ccv, ct))) => {
                                vivas.push(ycv);
                                vivas.push(ccv);
                                TexCapa::Yuv(
                                    yt,
                                    ct,
                                    ParamYuv {
                                        rango_completo: if formato == NV12_COMPLETO {
                                            1.0
                                        } else {
                                            0.0
                                        },
                                        bt709: if h >= 720 { 1.0 } else { 0.0 },
                                    },
                                )
                            }
                            _ => continue,
                        }
                    } else {
                        match self.textura_de(&pb.0, MTLPixelFormat::BGRA8Unorm, w, h, 0) {
                            Some((cv, t)) => {
                                vivas.push(cv);
                                TexCapa::Rgb(t)
                            }
                            None => continue,
                        }
                    }
                }
                OrigenCapa::Imagen(img) => match self.subir(img) {
                    Some(t) => TexCapa::Rgb(t),
                    None => continue,
                },
            };
            let mut k = c.croma;
            if k.forma[3] > 0.5 {
                let escala = lienzo.alto as f32 / 1080.0;
                let w = c.rect[2] * lienzo.ancho as f32;
                let h = c.rect[3] * lienzo.alto as f32;
                let radio = match k.forma[0] as u32 {
                    2 => w.min(h) * 0.12,
                    3 => w.max(h),
                    _ => 0.0,
                };
                k.forma = [radio, w, h, 1.0];
                k.borde[3] *= escala;
            }
            dibujos.push((
                tex,
                ParamCapa {
                    rect: c.rect,
                    uv: c.uv,
                    opacidad: c.opacidad.clamp(0.0, 1.0),
                    _relleno: [0.0; 3],
                },
                k,
            ));
        }

        let cola = &self.gpu.cola;
        let cb = cola.commandBuffer()?;

        // 1) Capas sobre el lienzo BGRA.
        let rp = MTLRenderPassDescriptor::new();
        let a = unsafe { rp.colorAttachments().objectAtIndexedSubscript(0) };
        a.setTexture(Some(&lienzo.intermedia));
        a.setLoadAction(MTLLoadAction::Clear);
        a.setStoreAction(MTLStoreAction::Store);
        a.setClearColor(MTLClearColor {
            red: 0.0,
            green: 0.0,
            blue: 0.0,
            alpha: 1.0,
        });
        let enc = cb.renderCommandEncoderWithDescriptor(&rp)?;
        unsafe { enc.setFragmentSamplerState_atIndex(Some(&self.muestreo), 0) };
        for (tex, p, k) in &dibujos {
            if p.opacidad <= 0.0 {
                continue;
            }
            unsafe {
                enc.setVertexBytes_length_atIndex(
                    NonNull::from(p).cast(),
                    std::mem::size_of::<ParamCapa>(),
                    0,
                );
                enc.setFragmentBytes_length_atIndex(
                    NonNull::from(k).cast(),
                    std::mem::size_of::<ParamCroma>(),
                    1,
                );
                match tex {
                    TexCapa::Rgb(t) => {
                        enc.setRenderPipelineState(&self.pipeline_capa);
                        enc.setFragmentTexture_atIndex(Some(t), 0);
                    }
                    TexCapa::Yuv(ty, tc, py) => {
                        enc.setRenderPipelineState(&self.pipeline_capa_yuv);
                        enc.setFragmentTexture_atIndex(Some(ty), 0);
                        enc.setFragmentTexture_atIndex(Some(tc), 1);
                        enc.setFragmentBytes_length_atIndex(
                            NonNull::from(py).cast(),
                            std::mem::size_of::<ParamYuv>(),
                            0,
                        );
                    }
                }
                enc.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
            }
        }
        enc.endEncoding();

        // 2) BGRA → Y y CbCr.
        for (destino, pipeline) in [
            (&y_tex, &self.pipeline_luma),
            (&c_tex, &self.pipeline_croma),
        ] {
            let rp = MTLRenderPassDescriptor::new();
            let a = unsafe { rp.colorAttachments().objectAtIndexedSubscript(0) };
            a.setTexture(Some(destino));
            a.setLoadAction(MTLLoadAction::DontCare);
            a.setStoreAction(MTLStoreAction::Store);
            let enc = cb.renderCommandEncoderWithDescriptor(&rp)?;
            enc.setRenderPipelineState(pipeline);
            unsafe {
                enc.setFragmentSamplerState_atIndex(Some(&self.muestreo), 0);
                enc.setFragmentTexture_atIndex(Some(&lienzo.intermedia), 0);
                enc.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::TriangleStrip, 0, 4);
            }
            enc.endEncoding();
        }
        cb.commit();
        // Esperar a la GPU (no copia nada a la CPU): el buffer queda listo para gpui y VideoToolbox.
        let t0 = std::time::Instant::now();
        cb.waitUntilCompleted();
        self.us_gpu = t0.elapsed().as_micros() as u64;
        drop(vivas);
        self.frames += 1;
        if self.frames.is_multiple_of(300) {
            self.cache.flush(0);
        }
        Some(PixelBuffer(salida))
    }
}
