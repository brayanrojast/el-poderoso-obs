//! Capa de chunks RTMP: escritura (siempre fmt 0 + continuaciones fmt 3) y lectura incremental.

use std::collections::HashMap;

pub const TIPO_SET_CHUNK_SIZE: u8 = 1;
pub const TIPO_ABORT: u8 = 2;
pub const TIPO_ACK: u8 = 3;
pub const TIPO_USER_CONTROL: u8 = 4;
pub const TIPO_WINDOW_ACK: u8 = 5;
pub const TIPO_PEER_BW: u8 = 6;
pub const TIPO_AUDIO: u8 = 8;
pub const TIPO_VIDEO: u8 = 9;
pub const TIPO_DATOS_AMF3: u8 = 15;
pub const TIPO_COMANDO_AMF3: u8 = 17;
pub const TIPO_DATOS_AMF0: u8 = 18;
pub const TIPO_COMANDO_AMF0: u8 = 20;

/// Tamaño máximo de mensaje que aceptamos del servidor.
const MAX_MENSAJE: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mensaje {
    pub csid: u32,
    pub tipo: u8,
    pub stream_id: u32,
    pub timestamp: u32,
    pub datos: Vec<u8>,
}

/// Escribe mensajes divididos en chunks.
#[derive(Debug, Clone)]
pub struct Escritor {
    pub tam_chunk: usize,
}

impl Default for Escritor {
    fn default() -> Self {
        Escritor { tam_chunk: 128 }
    }
}

fn cabecera_basica(out: &mut Vec<u8>, fmt: u8, csid: u32) {
    debug_assert!((2..64).contains(&csid));
    out.push((fmt << 6) | (csid as u8 & 0x3F));
}

impl Escritor {
    pub fn escribir(
        &self,
        out: &mut Vec<u8>,
        csid: u32,
        tipo: u8,
        stream_id: u32,
        timestamp: u32,
        datos: &[u8],
    ) {
        let extendido = timestamp >= 0xFF_FFFF;
        let ts3 = if extendido { 0xFF_FFFF } else { timestamp };
        cabecera_basica(out, 0, csid);
        out.extend_from_slice(&ts3.to_be_bytes()[1..]);
        out.extend_from_slice(&(datos.len() as u32).to_be_bytes()[1..]);
        out.push(tipo);
        out.extend_from_slice(&stream_id.to_le_bytes());
        if extendido {
            out.extend_from_slice(&timestamp.to_be_bytes());
        }
        let tam = self.tam_chunk.max(1);
        let mut primero = true;
        for parte in datos.chunks(tam) {
            if !primero {
                cabecera_basica(out, 3, csid);
                if extendido {
                    out.extend_from_slice(&timestamp.to_be_bytes());
                }
            }
            out.extend_from_slice(parte);
            primero = false;
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Cabecera {
    timestamp: u32,
    delta: u32,
    longitud: usize,
    tipo: u8,
    stream_id: u32,
    extendido: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorChunk(pub String);

impl std::fmt::Display for ErrorChunk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RTMP chunk: {}", self.0)
    }
}
impl std::error::Error for ErrorChunk {}

/// Lector incremental: se le dan bytes con `alimentar` y devuelve mensajes completos.
#[derive(Debug)]
pub struct Lector {
    pub tam_chunk: usize,
    buf: Vec<u8>,
    pos: usize,
    cabeceras: HashMap<u32, Cabecera>,
    parciales: HashMap<u32, Vec<u8>>,
}

impl Default for Lector {
    fn default() -> Self {
        Lector {
            tam_chunk: 128,
            buf: Vec::new(),
            pos: 0,
            cabeceras: HashMap::new(),
            parciales: HashMap::new(),
        }
    }
}

fn u24(b: &[u8]) -> u32 {
    ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32
}

impl Lector {
    pub fn alimentar(&mut self, datos: &[u8]) {
        if self.pos > 0 && self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        } else if self.pos > 64 * 1024 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        self.buf.extend_from_slice(datos);
    }

    /// Siguiente mensaje completo, o `None` si faltan bytes.
    pub fn siguiente(&mut self) -> Result<Option<Mensaje>, ErrorChunk> {
        loop {
            match self.un_chunk()? {
                None => return Ok(None),
                Some(Some(m)) => return Ok(Some(m)),
                Some(None) => continue,
            }
        }
    }

    /// None = faltan bytes; Some(None) = chunk leído sin completar mensaje.
    #[allow(clippy::option_option)]
    fn un_chunk(&mut self) -> Result<Option<Option<Mensaje>>, ErrorChunk> {
        let b = &self.buf[self.pos..];
        if b.is_empty() {
            return Ok(None);
        }
        let fmt = b[0] >> 6;
        let (csid, mut i) = match b[0] & 0x3F {
            0 => {
                if b.len() < 2 {
                    return Ok(None);
                }
                (64 + b[1] as u32, 2)
            }
            1 => {
                if b.len() < 3 {
                    return Ok(None);
                }
                (64 + b[1] as u32 + 256 * b[2] as u32, 3)
            }
            c => (c as u32, 1),
        };
        let previa = self.cabeceras.get(&csid).copied();
        let en_curso = self
            .parciales
            .get(&csid)
            .map(|p| !p.is_empty())
            .unwrap_or(false);
        let mut cab = previa.unwrap_or_default();
        let tam_cab = [11, 7, 3, 0][fmt as usize];
        if b.len() < i + tam_cab {
            return Ok(None);
        }
        let h = &b[i..i + tam_cab];
        let mut campo_ts = None;
        match fmt {
            0 => {
                campo_ts = Some(u24(&h[0..3]));
                cab.longitud = u24(&h[3..6]) as usize;
                cab.tipo = h[6];
                cab.stream_id = u32::from_le_bytes([h[7], h[8], h[9], h[10]]);
            }
            1 => {
                campo_ts = Some(u24(&h[0..3]));
                cab.longitud = u24(&h[3..6]) as usize;
                cab.tipo = h[6];
            }
            2 => campo_ts = Some(u24(&h[0..3])),
            _ => {
                if previa.is_none() {
                    return Err(ErrorChunk(format!(
                        "chunk fmt 3 sin cabecera previa (csid {csid})"
                    )));
                }
            }
        }
        i += tam_cab;
        let extendido = match campo_ts {
            Some(t) => t == 0xFF_FFFF,
            None => cab.extendido,
        };
        let mut ts_ext = None;
        if extendido {
            if b.len() < i + 4 {
                return Ok(None);
            }
            ts_ext = Some(u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]));
            i += 4;
        }
        if cab.longitud > MAX_MENSAJE {
            return Err(ErrorChunk(format!(
                "mensaje demasiado grande: {}",
                cab.longitud
            )));
        }
        let ya = self.parciales.get(&csid).map(|p| p.len()).unwrap_or(0);
        let ya = if fmt < 3 && en_curso { 0 } else { ya };
        let falta = cab.longitud.saturating_sub(ya);
        let n = falta.min(self.tam_chunk.max(1));
        if b.len() < i + n {
            return Ok(None);
        }

        // Hay chunk completo: aplicar estado.
        let valor_ts = ts_ext.or(campo_ts);
        match fmt {
            0 => {
                cab.timestamp = valor_ts.unwrap_or(0);
                cab.delta = 0;
            }
            1 | 2 => {
                cab.delta = valor_ts.unwrap_or(0);
                cab.timestamp = cab.timestamp.wrapping_add(cab.delta);
            }
            _ => {
                if !en_curso {
                    cab.timestamp = cab.timestamp.wrapping_add(cab.delta);
                }
            }
        }
        cab.extendido = extendido;
        let carga = b[i..i + n].to_vec();
        self.pos += i + n;
        self.cabeceras.insert(csid, cab);
        let parcial = self.parciales.entry(csid).or_default();
        if fmt < 3 {
            parcial.clear();
        }
        parcial.extend_from_slice(&carga);
        if parcial.len() >= cab.longitud {
            let datos = std::mem::take(parcial);
            return Ok(Some(Some(Mensaje {
                csid,
                tipo: cab.tipo,
                stream_id: cab.stream_id,
                timestamp: cab.timestamp,
                datos,
            })));
        }
        Ok(Some(None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ida_y_vuelta(tam: usize, ts: u32, largo: usize) {
        let datos: Vec<u8> = (0..largo).map(|i| i as u8).collect();
        let mut out = vec![];
        Escritor { tam_chunk: tam }.escribir(&mut out, 6, TIPO_VIDEO, 1, ts, &datos);
        let mut l = Lector {
            tam_chunk: tam,
            ..Default::default()
        };
        // Alimentar byte a byte para probar el modo incremental.
        let mut msg = None;
        for b in &out {
            l.alimentar(std::slice::from_ref(b));
            if let Some(m) = l.siguiente().unwrap() {
                msg = Some(m);
            }
        }
        let m = msg.expect("mensaje completo");
        assert_eq!(m.datos, datos);
        assert_eq!(m.timestamp, ts);
        assert_eq!(m.tipo, TIPO_VIDEO);
        assert_eq!(m.stream_id, 1);
        assert_eq!(m.csid, 6);
    }

    #[test]
    fn mensajes_varios_tamanos() {
        ida_y_vuelta(128, 0, 0);
        ida_y_vuelta(128, 1000, 127);
        ida_y_vuelta(128, 1000, 128);
        ida_y_vuelta(128, 1000, 129);
        ida_y_vuelta(4096, 5, 20000);
    }

    #[test]
    fn timestamp_extendido() {
        ida_y_vuelta(128, 0xFF_FFFF, 300);
        ida_y_vuelta(128, 0x1234_5678, 1000);
    }

    #[test]
    fn varios_mensajes_seguidos_y_fmt1() {
        let mut out = vec![];
        let e = Escritor { tam_chunk: 128 };
        e.escribir(&mut out, 3, TIPO_COMANDO_AMF0, 0, 10, &[1, 2, 3]);
        // fmt 1 a mano: delta 5, largo 2, tipo 20
        out.extend_from_slice(&[0x43, 0, 0, 5, 0, 0, 2, 20, 9, 9]);
        // fmt 3 nuevo mensaje: repite delta
        out.extend_from_slice(&[0xC3, 7, 7]);
        let mut l = Lector::default();
        l.alimentar(&out);
        let a = l.siguiente().unwrap().unwrap();
        let b = l.siguiente().unwrap().unwrap();
        let c = l.siguiente().unwrap().unwrap();
        assert_eq!(a.timestamp, 10);
        assert_eq!(b.timestamp, 15);
        assert_eq!(b.datos, vec![9, 9]);
        assert_eq!(c.timestamp, 20);
        assert_eq!(c.datos, vec![7, 7]);
        assert!(l.siguiente().unwrap().is_none());
    }

    #[test]
    fn csid_largo() {
        // csid 70 con cabecera de 2 bytes: fmt 0
        let mut out = vec![0x00, 6, 0, 0, 1, 0, 0, 1, 20, 0, 0, 0, 0, 0xAB];
        let mut l = Lector::default();
        l.alimentar(&out);
        let m = l.siguiente().unwrap().unwrap();
        assert_eq!(m.csid, 70);
        assert_eq!(m.datos, vec![0xAB]);
        out.clear();
    }

    #[test]
    fn fmt3_sin_previa_es_error() {
        let mut l = Lector::default();
        l.alimentar(&[0xC5, 1]);
        assert!(l.siguiente().is_err());
    }
}
