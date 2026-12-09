//! Mezcla de audio: funciones sin locks ni allocations (se llaman desde el hilo de audio).

/// Frecuencia de trabajo de todo el audio.
pub const SAMPLE_RATE: u32 = 48_000;
pub const CANALES: usize = 2;
/// Muestras por bloque de mezcla (= frame AAC).
pub const BLOQUE: usize = 1024;

/// Suma `fuente * ganancia` en `destino` (intercalado estéreo).
#[inline]
pub fn mezclar_en(destino: &mut [f32], fuente: &[f32], ganancia: f32) {
    for (d, s) in destino.iter_mut().zip(fuente) {
        *d += s * ganancia;
    }
}

/// Limita a [-1, 1] con una curva suave cerca del techo (evita clipping duro).
#[inline]
pub fn limitar(buf: &mut [f32]) {
    for x in buf.iter_mut() {
        let a = x.abs();
        if a > 0.9 {
            let s = x.signum();
            // 0.9 + 0.1 * tanh((a-0.9)/0.1)
            let t = (a - 0.9) / 0.1;
            let th = t / (1.0 + t.abs()); // aproximación de tanh sin libm
            *x = s * (0.9 + 0.1 * th);
        }
        if !x.is_finite() {
            *x = 0.0;
        }
    }
}

/// Pico por canal de un bloque intercalado.
#[inline]
pub fn picos(buf: &[f32]) -> [f32; CANALES] {
    let mut p = [0f32; CANALES];
    for frame in buf.as_chunks::<CANALES>().0 {
        for (pc, x) in p.iter_mut().zip(frame) {
            let a = x.abs();
            if a > *pc {
                *pc = a;
            }
        }
    }
    p
}

/// Convierte amplitud a dBFS (mínimo -90).
pub fn a_db(x: f32) -> f32 {
    if x <= 0.000_031_6 {
        -90.0
    } else {
        20.0 * x.log10()
    }
}

/// Medidor con caída suave para la interfaz. Se guarda como bits en atómicos.
pub fn caer(anterior: f32, nuevo: f32, factor: f32) -> f32 {
    if nuevo >= anterior {
        nuevo
    } else {
        anterior * factor + nuevo * (1.0 - factor)
    }
}

/// Planar (L…, R…) → intercalado (LRLR…). Si es mono, duplica.
pub fn intercalar(planos: &[&[f32]], destino: &mut [f32]) -> usize {
    match planos.len() {
        0 => 0,
        1 => {
            let n = planos[0].len().min(destino.len() / 2);
            for i in 0..n {
                destino[2 * i] = planos[0][i];
                destino[2 * i + 1] = planos[0][i];
            }
            n
        }
        _ => {
            let n = planos[0].len().min(planos[1].len()).min(destino.len() / 2);
            for i in 0..n {
                destino[2 * i] = planos[0][i];
                destino[2 * i + 1] = planos[1][i];
            }
            n
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mezcla_y_limita() {
        let mut d = [0.5f32, 0.5];
        mezclar_en(&mut d, &[0.8, -0.2], 1.0);
        assert!((d[0] - 1.3).abs() < 1e-6);
        limitar(&mut d);
        assert!(d[0] <= 1.0 && d[0] > 0.9);
        assert!((d[1] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn limita_nan() {
        let mut d = [f32::NAN, f32::INFINITY];
        limitar(&mut d);
        assert!(d.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn picos_y_db() {
        let p = picos(&[0.1, -0.5, -0.3, 0.2]);
        assert_eq!(p, [0.3, 0.5]);
        assert!((a_db(1.0)).abs() < 1e-6);
        assert_eq!(a_db(0.0), -90.0);
    }

    #[test]
    fn intercala_mono_y_estereo() {
        let mut d = [0f32; 6];
        assert_eq!(intercalar(&[&[1.0, 2.0, 3.0]], &mut d), 3);
        assert_eq!(d, [1.0, 1.0, 2.0, 2.0, 3.0, 3.0]);
        assert_eq!(intercalar(&[&[1.0], &[9.0]], &mut d), 1);
        assert_eq!(&d[..2], &[1.0, 9.0]);
    }
}
