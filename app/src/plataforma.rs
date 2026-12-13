//! El único lugar donde la app elige el sistema. El resto de la app usa solo la interfaz
//! común de `obs-platform` (`Sistema` y `MotorApi`).

pub use obs_platform::*;

#[cfg(target_os = "macos")]
pub use platform_macos::{Mac as Sis, Motor, Ranura as Vista};
#[cfg(windows)]
pub use platform_windows::{Motor, Vista, Windows as Sis};

// El motor y la vista son los que el sistema declara en la interfaz común.
const _: fn() = || {
    fn exige<S: Sistema<Motor = M>, M: MotorApi<Vista = V>, V>() {}
    exige::<Sis, Motor, Vista>();
};

/// El último cuadro de un lienzo, listo para dibujar a tamaño completo.
/// En macOS es el mismo CVPixelBuffer del motor (sin copiar).
#[cfg(target_os = "macos")]
pub fn cuadro(v: &Vista) -> Option<gpui::AnyElement> {
    use core_foundation::base::TCFType;
    use gpui::{IntoElement, Styled};
    let pb = v.tomar()?;
    // SAFETY: el puntero es un CVPixelBuffer válido; wrap_under_get_rule suma su propia referencia.
    let cv =
        unsafe { core_video::pixel_buffer::CVPixelBuffer::wrap_under_get_rule(pb.como_ptr() as _) };
    Some(gpui::surface(cv).absolute().size_full().into_any_element())
}

/// En Windows la vista previa llega con la composición en Direct3D 11.
#[cfg(windows)]
pub fn cuadro(_v: &Vista) -> Option<gpui::AnyElement> {
    None
}
