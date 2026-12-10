//! Retraso de seguridad: la transmisión sale N segundos tarde. Con «Tapar» se borra lo que
//! todavía no salió y la transmisión sigue desde el siguiente keyframe, sin hueco en los tiempos.

use crate::media::Paquete;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Control compartido con la interfaz.
#[derive(Default)]
pub struct ControlRetraso {
    /// Cada vez que sube, se tapa lo que está en espera.
    pub tapadas: AtomicU64,
}

/// Cola con retraso (lógica pura, sin hilos: se puede probar).
pub struct Retraso {
    retraso: Duration,
    cola: VecDeque<(Duration, Paquete)>,
    /// Tras tapar: se espera un keyframe para seguir.
    esperando_clave: bool,
    /// Tiempo (pts) que se resta a todo lo que sale, para no dejar hueco.
    desfase_us: i64,
    /// Último pts de video enviado (ya con desfase).
    ultimo_us: Option<i64>,
    /// Pts original del keyframe desde el que se siguió: el audio anterior se descarta.
    desde_us: Option<i64>,
}

/// Duración aproximada de un frame (para que el siguiente no caiga en el mismo instante).
const FRAME_US: i64 = 33_333;

impl Retraso {
    pub fn nuevo(retraso: Duration) -> Retraso {
        Retraso {
            retraso,
            cola: VecDeque::new(),
            esperando_clave: false,
            desfase_us: 0,
            ultimo_us: None,
            desde_us: None,
        }
    }

    pub fn meter(&mut self, ahora: Duration, p: Paquete) {
        self.cola.push_back((ahora, p));
    }

    /// Paquetes en espera que no son configuración (para avisar cuántos se taparon).
    pub fn en_espera(&self) -> usize {
        self.cola
            .iter()
            .filter(|(_, p)| matches!(p, Paquete::Video(_) | Paquete::Audio(_)))
            .count()
    }

    /// Borra todo lo que no salió (salvo la configuración) y sigue desde el próximo keyframe.
    pub fn tapar(&mut self) {
        self.cola
            .retain(|(_, p)| matches!(p, Paquete::ConfigVideo(_) | Paquete::ConfigAudio(_)));
        self.esperando_clave = true;
    }

    /// Paquetes que ya cumplieron el retraso, listos para salir.
    pub fn sacar(&mut self, ahora: Duration) -> Vec<Paquete> {
        let mut salen = Vec::new();
        while let Some((t, _)) = self.cola.front() {
            if ahora.saturating_sub(*t) < self.retraso {
                break;
            }
            let Some((_, p)) = self.cola.pop_front() else {
                break;
            };
            if let Some(p) = self.ajustar(p) {
                salen.push(p);
            }
        }
        salen
    }

    fn ajustar(&mut self, p: Paquete) -> Option<Paquete> {
        match p {
            Paquete::Video(mut v) => {
                if self.esperando_clave {
                    if !v.clave {
                        return None;
                    }
                    self.esperando_clave = false;
                    // Seguir justo después del último frame que salió.
                    if let Some(u) = self.ultimo_us {
                        self.desfase_us = v.pts_us - (u + FRAME_US);
                    }
                    self.desde_us = Some(v.pts_us);
                }
                v.pts_us -= self.desfase_us;
                v.dts_us -= self.desfase_us;
                self.ultimo_us = Some(self.ultimo_us.map_or(v.pts_us, |u| u.max(v.pts_us)));
                Some(Paquete::Video(v))
            }
            Paquete::Audio(mut a) => {
                if self.esperando_clave || self.desde_us.is_some_and(|d| a.pts_us < d) {
                    return None;
                }
                a.pts_us -= self.desfase_us;
                Some(Paquete::Audio(a))
            }
            otro => Some(otro),
        }
    }
}

/// Pone un retraso entre el distribuidor y un destino. Devuelve el nuevo lado receptor.
pub fn con_retraso(
    rx: Receiver<Paquete>,
    segundos: u32,
    control: Arc<ControlRetraso>,
) -> Receiver<Paquete> {
    let (tx, salida) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("retraso".into())
        .spawn(move || {
            let inicio = Instant::now();
            let mut r = Retraso::nuevo(Duration::from_secs(segundos as u64));
            let mut tapadas = control.tapadas.load(Ordering::Relaxed);
            loop {
                match rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(p) => r.meter(inicio.elapsed(), p),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                let t = control.tapadas.load(Ordering::Relaxed);
                if t != tapadas {
                    tapadas = t;
                    log::warn!(
                        "Retraso: tapados {} paquetes que no salieron al aire",
                        r.en_espera()
                    );
                    r.tapar();
                }
                for p in r.sacar(inicio.elapsed()) {
                    if tx.send(p).is_err() {
                        return;
                    }
                }
            }
        });
    salida
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{PaqueteAudio, PaqueteVideo};

    fn v(pts_ms: i64, clave: bool) -> Paquete {
        Paquete::Video(PaqueteVideo {
            pts_us: pts_ms * 1000,
            dts_us: pts_ms * 1000,
            clave,
            datos: Arc::from(&[0u8][..]),
        })
    }

    fn a(pts_ms: i64) -> Paquete {
        Paquete::Audio(PaqueteAudio {
            pts_us: pts_ms * 1000,
            datos: Arc::from(&[0u8][..]),
        })
    }

    fn ms(x: u64) -> Duration {
        Duration::from_millis(x)
    }

    fn pts(p: &Paquete) -> i64 {
        match p {
            Paquete::Video(v) => v.pts_us / 1000,
            Paquete::Audio(a) => a.pts_us / 1000,
            _ => -1,
        }
    }

    #[test]
    fn sale_con_retraso() {
        let mut r = Retraso::nuevo(ms(1000));
        r.meter(ms(0), v(0, true));
        r.meter(ms(500), v(500, false));
        assert!(r.sacar(ms(999)).is_empty());
        assert_eq!(r.sacar(ms(1000)).len(), 1);
        assert_eq!(r.sacar(ms(1500)).len(), 1);
    }

    #[test]
    fn tapar_borra_y_sigue_sin_hueco() {
        let mut r = Retraso::nuevo(ms(1000));
        r.meter(ms(0), v(0, true));
        r.meter(ms(0), a(0));
        assert_eq!(r.sacar(ms(1000)).len(), 2);
        // Lo que dijo el invitado: todavía no salió.
        r.meter(ms(100), v(100, false));
        r.meter(ms(100), a(100));
        r.tapar();
        assert_eq!(r.en_espera(), 0);
        // Sigue: un P-frame (se descarta), audio previo al keyframe (se descarta) y el keyframe.
        r.meter(ms(2000), v(2000, false));
        r.meter(ms(2010), a(2010));
        r.meter(ms(2050), v(2050, true));
        r.meter(ms(2060), a(2060));
        let s = r.sacar(ms(4000));
        let t: Vec<i64> = s.iter().map(pts).collect();
        // El keyframe sale pegado al último frame (0 + 33 ms) y el audio con el mismo desfase.
        assert_eq!(t, vec![33, 43]);
    }

    #[test]
    fn config_no_se_borra() {
        let mut r = Retraso::nuevo(ms(0));
        r.meter(
            ms(0),
            Paquete::ConfigAudio(crate::media::ConfigAudio {
                sample_rate: 48000,
                canales: 2,
                bitrate_kbps: 160,
            }),
        );
        r.tapar();
        assert_eq!(r.sacar(ms(0)).len(), 1);
    }
}
