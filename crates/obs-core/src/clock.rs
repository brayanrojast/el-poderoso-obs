//! Reloj maestro: todos los timestamps (video y audio) son microsegundos desde `inicio`.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Reloj {
    inicio: Instant,
}

impl Reloj {
    pub fn nuevo() -> Self {
        Reloj {
            inicio: Instant::now(),
        }
    }

    pub fn desde(inicio: Instant) -> Self {
        Reloj { inicio }
    }

    pub fn inicio(&self) -> Instant {
        self.inicio
    }

    /// Microsegundos transcurridos.
    pub fn ahora_us(&self) -> i64 {
        self.us_de(Instant::now())
    }

    pub fn us_de(&self, t: Instant) -> i64 {
        if t >= self.inicio {
            (t - self.inicio).as_micros() as i64
        } else {
            -((self.inicio - t).as_micros() as i64)
        }
    }

    pub fn instante_de(&self, us: i64) -> Instant {
        if us >= 0 {
            self.inicio + Duration::from_micros(us as u64)
        } else {
            self.inicio - Duration::from_micros((-us) as u64)
        }
    }
}

impl Default for Reloj {
    fn default() -> Self {
        Self::nuevo()
    }
}

/// Marca de tiempo de frames a ritmo fijo (por ejemplo 30 fps) sin acumular error.
#[derive(Debug, Clone, Copy)]
pub struct RitmoFijo {
    pub fps: u32,
    pub frame: u64,
}

impl RitmoFijo {
    pub fn nuevo(fps: u32) -> Self {
        RitmoFijo { fps, frame: 0 }
    }

    /// Tiempo (us) del frame número `n`.
    pub fn us_frame(&self, n: u64) -> i64 {
        (n as i128 * 1_000_000 / self.fps.max(1) as i128) as i64
    }

    /// Duración de un frame en us (redondeada).
    pub fn periodo_us(&self) -> i64 {
        1_000_000 / self.fps.max(1) as i64
    }
}

/// Convierte microsegundos a otra escala (por ejemplo 90000 Hz) redondeando hacia abajo.
pub fn us_a_escala(us: i64, escala: u32) -> i64 {
    (us as i128 * escala as i128).div_euclid(1_000_000) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ritmo_sin_deriva() {
        let r = RitmoFijo::nuevo(30);
        assert_eq!(r.us_frame(0), 0);
        assert_eq!(r.us_frame(30), 1_000_000);
        assert_eq!(r.us_frame(30 * 3600), 3_600_000_000);
    }

    #[test]
    fn escala() {
        assert_eq!(us_a_escala(1_000_000, 90_000), 90_000);
        assert_eq!(us_a_escala(33_333, 90_000), 2_999);
        assert_eq!(us_a_escala(-1, 1000), -1);
    }

    #[test]
    fn instante_ida_y_vuelta() {
        let r = Reloj::nuevo();
        let t = r.instante_de(12_345);
        assert_eq!(r.us_de(t), 12_345);
    }
}
