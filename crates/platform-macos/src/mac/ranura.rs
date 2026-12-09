//! Último frame de una fuente (pantalla, cámara, lienzo). Se reemplaza en cada frame nuevo.

use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

/// CVPixelBuffer retenido que puede pasar entre hilos (CoreVideo es thread-safe para retain/release).
#[derive(Clone)]
pub struct PixelBuffer(pub CFRetained<CVPixelBuffer>);
unsafe impl Send for PixelBuffer {}
unsafe impl Sync for PixelBuffer {}

impl PixelBuffer {
    /// Puntero crudo (para entregarlo a gpui sin copiar).
    pub fn como_ptr(&self) -> *mut std::ffi::c_void {
        CFRetained::as_ptr(&self.0).as_ptr().cast()
    }

    pub fn ancho(&self) -> usize {
        objc2_core_video::CVPixelBufferGetWidth(&self.0)
    }

    pub fn alto(&self) -> usize {
        objc2_core_video::CVPixelBufferGetHeight(&self.0)
    }
}

#[derive(Default)]
pub struct Ranura {
    actual: Mutex<Option<PixelBuffer>>,
    pub frames: AtomicU64,
    pub ancho: AtomicU32,
    pub alto: AtomicU32,
}

impl Ranura {
    pub fn poner(&self, pb: PixelBuffer) {
        self.ancho.store(pb.ancho() as u32, Ordering::Relaxed);
        self.alto.store(pb.alto() as u32, Ordering::Relaxed);
        if let Ok(mut g) = self.actual.lock() {
            *g = Some(pb);
        }
        self.frames.fetch_add(1, Ordering::Relaxed);
    }

    pub fn tomar(&self) -> Option<PixelBuffer> {
        self.actual.lock().ok().and_then(|g| g.clone())
    }

    pub fn limpiar(&self) {
        if let Ok(mut g) = self.actual.lock() {
            *g = None;
        }
    }

    /// Aspecto (ancho/alto) del último frame, si se conoce.
    pub fn aspecto(&self) -> Option<f32> {
        let a = self.ancho.load(Ordering::Relaxed);
        let h = self.alto.load(Ordering::Relaxed);
        (a > 0 && h > 0).then(|| a as f32 / h as f32)
    }
}
