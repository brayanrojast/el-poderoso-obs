//! AMF0: codificación de comandos RTMP y metadatos FLV.

#[derive(Debug, Clone, PartialEq)]
pub enum Amf0 {
    Numero(f64),
    Bool(bool),
    Texto(String),
    Objeto(Vec<(String, Amf0)>),
    Nulo,
    Indefinido,
    ArregloEcma(Vec<(String, Amf0)>),
    ArregloEstricto(Vec<Amf0>),
}

impl Amf0 {
    pub fn texto(s: &str) -> Self {
        Amf0::Texto(s.to_string())
    }

    pub fn como_texto(&self) -> Option<&str> {
        match self {
            Amf0::Texto(s) => Some(s),
            _ => None,
        }
    }

    pub fn como_numero(&self) -> Option<f64> {
        match self {
            Amf0::Numero(n) => Some(*n),
            _ => None,
        }
    }

    /// Busca una propiedad en un objeto o arreglo ECMA.
    pub fn propiedad(&self, clave: &str) -> Option<&Amf0> {
        match self {
            Amf0::Objeto(p) | Amf0::ArregloEcma(p) => {
                p.iter().find(|(k, _)| k == clave).map(|(_, v)| v)
            }
            _ => None,
        }
    }
}

fn escribir_texto_corto(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    let n = b.len().min(u16::MAX as usize);
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&b[..n]);
}

fn escribir_propiedades(out: &mut Vec<u8>, props: &[(String, Amf0)]) {
    for (k, v) in props {
        escribir_texto_corto(out, k);
        codificar_en(out, v);
    }
    out.extend_from_slice(&[0, 0, 9]);
}

pub fn codificar_en(out: &mut Vec<u8>, v: &Amf0) {
    match v {
        Amf0::Numero(n) => {
            out.push(0);
            out.extend_from_slice(&n.to_be_bytes());
        }
        Amf0::Bool(b) => {
            out.push(1);
            out.push(*b as u8);
        }
        Amf0::Texto(s) => {
            if s.len() > u16::MAX as usize {
                out.push(0x0C);
                out.extend_from_slice(&(s.len() as u32).to_be_bytes());
                out.extend_from_slice(s.as_bytes());
            } else {
                out.push(2);
                escribir_texto_corto(out, s);
            }
        }
        Amf0::Objeto(p) => {
            out.push(3);
            escribir_propiedades(out, p);
        }
        Amf0::Nulo => out.push(5),
        Amf0::Indefinido => out.push(6),
        Amf0::ArregloEcma(p) => {
            out.push(8);
            out.extend_from_slice(&(p.len() as u32).to_be_bytes());
            escribir_propiedades(out, p);
        }
        Amf0::ArregloEstricto(items) => {
            out.push(0x0A);
            out.extend_from_slice(&(items.len() as u32).to_be_bytes());
            for i in items {
                codificar_en(out, i);
            }
        }
    }
}

pub fn codificar(valores: &[Amf0]) -> Vec<u8> {
    let mut out = Vec::new();
    for v in valores {
        codificar_en(&mut out, v);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorAmf(pub &'static str);

impl std::fmt::Display for ErrorAmf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AMF0: {}", self.0)
    }
}
impl std::error::Error for ErrorAmf {}

struct Lector<'a> {
    d: &'a [u8],
    i: usize,
}

impl<'a> Lector<'a> {
    fn tomar(&mut self, n: usize) -> Result<&'a [u8], ErrorAmf> {
        let fin = self.i.checked_add(n).ok_or(ErrorAmf("desborde"))?;
        if fin > self.d.len() {
            return Err(ErrorAmf("datos truncados"));
        }
        let s = &self.d[self.i..fin];
        self.i = fin;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, ErrorAmf> {
        Ok(self.tomar(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, ErrorAmf> {
        let b = self.tomar(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, ErrorAmf> {
        let b = self.tomar(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn texto_corto(&mut self) -> Result<String, ErrorAmf> {
        let n = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.tomar(n)?).into_owned())
    }
    fn propiedades(&mut self, prof: u32) -> Result<Vec<(String, Amf0)>, ErrorAmf> {
        let mut p = Vec::new();
        loop {
            let k = self.texto_corto()?;
            if k.is_empty() && self.d.get(self.i) == Some(&9) {
                self.i += 1;
                return Ok(p);
            }
            let v = self.valor(prof + 1)?;
            p.push((k, v));
        }
    }
    fn valor(&mut self, prof: u32) -> Result<Amf0, ErrorAmf> {
        if prof > 32 {
            return Err(ErrorAmf("anidamiento excesivo"));
        }
        Ok(match self.u8()? {
            0 => {
                let b = self.tomar(8)?;
                Amf0::Numero(f64::from_be_bytes(b.try_into().unwrap()))
            }
            1 => Amf0::Bool(self.u8()? != 0),
            2 => Amf0::Texto(self.texto_corto()?),
            3 => Amf0::Objeto(self.propiedades(prof)?),
            5 => Amf0::Nulo,
            6 => Amf0::Indefinido,
            8 => {
                let _n = self.u32()?;
                Amf0::ArregloEcma(self.propiedades(prof)?)
            }
            0x0A => {
                let n = self.u32()? as usize;
                let mut v = Vec::with_capacity(n.min(1024));
                for _ in 0..n {
                    v.push(self.valor(prof + 1)?);
                }
                Amf0::ArregloEstricto(v)
            }
            0x0C => {
                let n = self.u32()? as usize;
                Amf0::Texto(String::from_utf8_lossy(self.tomar(n)?).into_owned())
            }
            _ => return Err(ErrorAmf("tipo no soportado")),
        })
    }
}

/// Decodifica todos los valores consecutivos.
pub fn decodificar(d: &[u8]) -> Result<Vec<Amf0>, ErrorAmf> {
    let mut l = Lector { d, i: 0 };
    let mut v = Vec::new();
    while l.i < d.len() {
        v.push(l.valor(0)?);
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta() {
        let vals = vec![
            Amf0::texto("connect"),
            Amf0::Numero(1.0),
            Amf0::Objeto(vec![
                ("app".into(), Amf0::texto("app")),
                ("fpad".into(), Amf0::Bool(false)),
            ]),
            Amf0::Nulo,
            Amf0::ArregloEcma(vec![("width".into(), Amf0::Numero(1920.0))]),
            Amf0::ArregloEstricto(vec![Amf0::Numero(2.0)]),
        ];
        let b = codificar(&vals);
        assert_eq!(decodificar(&b).unwrap(), vals);
    }

    #[test]
    fn bytes_conocidos() {
        assert_eq!(
            codificar(&[Amf0::texto("ab")]),
            vec![0x02, 0x00, 0x02, b'a', b'b']
        );
        assert_eq!(codificar(&[Amf0::Nulo]), vec![5]);
    }

    #[test]
    fn truncado_es_error() {
        assert!(decodificar(&[0x00, 1, 2]).is_err());
        assert!(decodificar(&[0x03, 0, 1, b'a']).is_err());
    }

    #[test]
    fn propiedad() {
        let o = Amf0::Objeto(vec![(
            "code".into(),
            Amf0::texto("NetStream.Publish.Start"),
        )]);
        assert_eq!(
            o.propiedad("code").and_then(|c| c.como_texto()),
            Some("NetStream.Publish.Start")
        );
    }
}
