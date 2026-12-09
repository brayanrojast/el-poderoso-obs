//! Dispositivo Metal: la misma GPU que usa gpui (la dedicada en un MacBook Pro con dos GPU).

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
    pub fn nueva() -> Option<Gpu> {
        // Mismo criterio que gpui: no removible y no de bajo consumo primero.
        let todos = MTLCopyAllDevices();
        let mut lista: Vec<Retained<ProtocolObject<dyn MTLDevice>>> = todos.iter().collect();
        lista.sort_by_key(|d| (d.isRemovable(), d.isLowPower()));
        let device = lista
            .into_iter()
            .next()
            .or_else(|| MTLCreateSystemDefaultDevice())?;
        let cola = device.newCommandQueue()?;
        log::info!("GPU para composición: {}", device.name());
        Some(Gpu { device, cola })
    }

    pub fn nombre(&self) -> String {
        self.device.name().to_string()
    }
}
