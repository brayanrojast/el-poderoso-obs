//! Handshake RTMP simple (versión 3, C0+C1 → S0+S1+S2 → C2).

use std::io::{self, Read, Write};

pub const TAM: usize = 1536;

/// Bytes pseudoaleatorios sin dependencias (no hace falta criptografía).
fn relleno(semilla: u64, buf: &mut [u8]) {
    let mut x = semilla | 1;
    for b in buf.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = x as u8;
    }
}

pub fn hacer<S: Read + Write>(s: &mut S) -> io::Result<()> {
    let semilla = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E3779B97F4A7C15);
    let mut c0c1 = vec![0u8; 1 + TAM];
    c0c1[0] = 3;
    // tiempo (4) + ceros (4) + aleatorio
    relleno(semilla, &mut c0c1[9..]);
    s.write_all(&c0c1)?;
    s.flush()?;

    let mut s0 = [0u8; 1];
    s.read_exact(&mut s0)?;
    if s0[0] != 3 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("versión RTMP del servidor no soportada: {}", s0[0]),
        ));
    }
    let mut s1 = vec![0u8; TAM];
    s.read_exact(&mut s1)?;
    // C2 = eco de S1
    s.write_all(&s1)?;
    s.flush()?;
    let mut s2 = vec![0u8; TAM];
    s.read_exact(&mut s2)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Flujo falso: lee de `entrada`, guarda lo escrito.
    struct Falso {
        entrada: Cursor<Vec<u8>>,
        salida: Vec<u8>,
    }
    impl Read for Falso {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.entrada.read(b)
        }
    }
    impl Write for Falso {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.salida.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn handshake_ok() {
        let mut srv = vec![3u8];
        srv.extend(std::iter::repeat_n(7u8, TAM));
        srv.extend(std::iter::repeat_n(0u8, TAM));
        let mut f = Falso {
            entrada: Cursor::new(srv),
            salida: vec![],
        };
        hacer(&mut f).unwrap();
        assert_eq!(f.salida.len(), 1 + TAM + TAM);
        assert_eq!(f.salida[0], 3);
        assert!(f.salida[1 + TAM..].iter().all(|&b| b == 7));
    }

    #[test]
    fn version_mala() {
        let mut f = Falso {
            entrada: Cursor::new(vec![6u8; 1 + 2 * TAM]),
            salida: vec![],
        };
        assert!(hacer(&mut f).is_err());
    }
}
