//! Dispositivo Metal. Por defecto la misma GPU que usa gpui para la ventana (la integrada en un
//! MacBook Pro con dos GPU): así la vista previa no cruza de una GPU a otra y la dedicada puede apagarse.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLCommandQueue, MTLCopyAllDevices, MTLCreateSystemDefaultDevice, MTLDevice};

pub struct Gpu {
    pub device: Retained<ProtocolObject<dyn MTLDevice>>,
    pub cola: Retained<ProtocolObject<dyn MTLCommandQueue>>,
}

unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

impl Gpu {
    /// `dedicada`: usar la GPU dedicada (más potencia, más calor) en vez de la de gpui.
    pub fn nueva(dedicada: bool) -> Option<Gpu> {
        // Mismo orden que gpui (metal_renderer.rs): la ventana usa la ÚLTIMA de esta lista,
        // es decir la integrada de bajo consumo si existe.
        let todos = MTLCopyAllDevices();
        let mut lista: Vec<Retained<ProtocolObject<dyn MTLDevice>>> = todos.iter().collect();
        lista.sort_by_key(|d| (d.isRemovable(), d.isLowPower()));
        let elegida = if dedicada {
            lista.into_iter().next()
        } else {
            lista.pop()
        };
        let device = elegida.or_else(|| MTLCreateSystemDefaultDevice())?;
        let cola = device.newCommandQueue()?;
        log::info!("GPU para composición: {}", device.name());
        Some(Gpu { device, cola })
    }

    pub fn nombre(&self) -> String {
        self.device.name().to_string()
    }
}
