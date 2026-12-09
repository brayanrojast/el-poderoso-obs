//! Permisos de grabación de pantalla, cámara y micrófono.

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio, AVMediaTypeVideo,
};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};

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

pub fn pantalla() -> Permiso {
    if CGPreflightScreenCaptureAccess() {
        Permiso::Concedido
    } else {
        Permiso::SinPreguntar
    }
}

/// Muestra el aviso del sistema (solo la primera vez; luego hay que ir a Ajustes).
pub fn pedir_pantalla() -> bool {
    CGRequestScreenCaptureAccess()
}

fn av(audio: bool) -> Permiso {
    let tipo = unsafe {
        if audio {
            AVMediaTypeAudio
        } else {
            AVMediaTypeVideo
        }
    };
    let Some(tipo) = tipo else {
        return Permiso::Denegado;
    };
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(tipo) } {
        AVAuthorizationStatus::Authorized => Permiso::Concedido,
        AVAuthorizationStatus::NotDetermined => Permiso::SinPreguntar,
        _ => Permiso::Denegado,
    }
}

pub fn camara() -> Permiso {
    av(false)
}

pub fn microfono() -> Permiso {
    av(true)
}

/// Pide permiso de cámara o micrófono. `listo` se llama en otro hilo con el resultado.
pub fn pedir_av(audio: bool, listo: impl Fn(bool) + Send + Sync + 'static) {
    let tipo = unsafe {
        if audio {
            AVMediaTypeAudio
        } else {
            AVMediaTypeVideo
        }
    };
    let Some(tipo) = tipo else { return };
    let bloque = RcBlock::new(move |ok: Bool| listo(ok.as_bool()));
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(tipo, &bloque) };
}

/// Abre Ajustes del Sistema en la sección de privacidad indicada.
pub fn abrir_ajustes(seccion: &str) {
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{seccion}");
    let _ = std::process::Command::new("open").arg(url).spawn();
}

pub const AJUSTES_PANTALLA: &str = "Privacy_ScreenCapture";
pub const AJUSTES_CAMARA: &str = "Privacy_Camera";
pub const AJUSTES_MICROFONO: &str = "Privacy_Microphone";
