//! Reparte los paquetes codificados a N salidas (destinos RTMP, grabación) sin que una lenta frene a las demás.

use crate::media::{ConfigAudio, ConfigVideo, Paquete};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;

/// Capacidad de la cola de cada salida (~4 s de video+audio a 30 fps).
pub const CAPACIDAD: usize = 400;

struct Sumidero {
    id: u64,
    tx: SyncSender<Paquete>,
    /// Tras perder un paquete, se descarta todo hasta el próximo keyframe.
    esperando_clave: bool,
    descartados: Arc<AtomicU64>,
}

/// Distribuidor de un flujo (una pista de video + una de audio).
#[derive(Default)]
pub struct Distribuidor {
    sumideros: Vec<Sumidero>,
    config_video: Option<Arc<ConfigVideo>>,
    config_audio: Option<ConfigAudio>,
    siguiente_id: u64,
}

/// Lado receptor de una salida.
pub struct Suscripcion {
    pub id: u64,
    pub rx: Receiver<Paquete>,
    pub descartados: Arc<AtomicU64>,
}

impl Distribuidor {
    pub fn nuevo() -> Self {
        Self::default()
    }

    /// Agrega una salida. Recibe primero las configuraciones conocidas y luego espera un keyframe.
    pub fn suscribir(&mut self) -> Suscripcion {
        let (tx, rx) = sync_channel(CAPACIDAD);
        if let Some(v) = &self.config_video {
            let _ = tx.try_send(Paquete::ConfigVideo(v.clone()));
        }
        if let Some(a) = self.config_audio {
            let _ = tx.try_send(Paquete::ConfigAudio(a));
        }
        let id = self.siguiente_id;
        self.siguiente_id += 1;
        let descartados = Arc::new(AtomicU64::new(0));
        self.sumideros.push(Sumidero {
            id,
            tx,
            esperando_clave: true,
            descartados: descartados.clone(),
        });
        Suscripcion {
            id,
            rx,
            descartados,
        }
    }

    pub fn quitar(&mut self, id: u64) {
        self.sumideros.retain(|s| s.id != id);
    }

    pub fn cantidad(&self) -> usize {
        self.sumideros.len()
    }

    pub fn enviar(&mut self, p: Paquete) {
        match &p {
            Paquete::ConfigVideo(v) => self.config_video = Some(v.clone()),
            Paquete::ConfigAudio(a) => self.config_audio = Some(*a),
            _ => {}
        }
        let clave = p.es_clave();
        let es_config = matches!(p, Paquete::ConfigVideo(_) | Paquete::ConfigAudio(_));
        self.sumideros.retain_mut(|s| {
            if s.esperando_clave && !clave && !es_config {
                if matches!(p, Paquete::Video(_)) {
                    s.descartados.fetch_add(1, Ordering::Relaxed);
                }
                return true;
            }
            match s.tx.try_send(p.clone()) {
                Ok(()) => {
                    if clave {
                        s.esperando_clave = false;
                    }
                    true
                }
                Err(TrySendError::Full(_)) => {
                    s.esperando_clave = true;
                    s.descartados.fetch_add(1, Ordering::Relaxed);
                    true
                }
                Err(TrySendError::Disconnected(_)) => false,
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{PaqueteAudio, PaqueteVideo};

    fn video(clave: bool) -> Paquete {
        Paquete::Video(PaqueteVideo {
            pts_us: 0,
            dts_us: 0,
            clave,
            datos: Arc::from(&[1u8][..]),
        })
    }

    #[test]
    fn espera_keyframe_y_recibe_config() {
        let mut d = Distribuidor::nuevo();
        d.enviar(Paquete::ConfigAudio(ConfigAudio {
            sample_rate: 48000,
            canales: 2,
            bitrate_kbps: 160,
        }));
        let s = d.suscribir();
        d.enviar(video(false));
        d.enviar(Paquete::Audio(PaqueteAudio {
            pts_us: 0,
            datos: Arc::from(&[0u8][..]),
        }));
        d.enviar(video(true));
        d.enviar(video(false));
        let v: Vec<_> = s.rx.try_iter().collect();
        assert!(matches!(v[0], Paquete::ConfigAudio(_)));
        assert!(v[1].es_clave());
        assert_eq!(v.len(), 3);
    }

    #[test]
    fn salida_lenta_no_bloquea_y_se_recupera() {
        let mut d = Distribuidor::nuevo();
        let lenta = d.suscribir();
        let rapida = d.suscribir();
        d.enviar(video(true));
        for _ in 0..CAPACIDAD + 10 {
            d.enviar(video(false));
            while rapida.rx.try_recv().is_ok() {}
        }
        assert!(lenta.descartados.load(Ordering::Relaxed) > 0);
        // Vaciar la lenta: no debe recibir nada hasta un keyframe.
        while lenta.rx.try_recv().is_ok() {}
        d.enviar(video(false));
        assert!(lenta.rx.try_recv().is_err());
        d.enviar(video(true));
        assert!(lenta.rx.try_recv().unwrap().es_clave());
    }

    #[test]
    fn quita_desconectadas() {
        let mut d = Distribuidor::nuevo();
        let s = d.suscribir();
        drop(s);
        d.enviar(video(true));
        assert_eq!(d.cantidad(), 0);
    }
}
