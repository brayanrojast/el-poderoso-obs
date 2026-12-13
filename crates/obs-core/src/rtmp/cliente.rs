//! Cliente RTMP para publicar: connect → createStream → publish → audio/video.

use super::chunk::{self, Escritor, Lector, Mensaje};
use super::conexion::Conexion;
use super::handshake;
use super::url::UrlRtmp;
use crate::amf0::{self, Amf0};
use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

const CSID_CONTROL: u32 = 2;
const CSID_COMANDO: u32 = 3;
const CSID_AUDIO: u32 = 4;
const CSID_DATOS: u32 = 5;
const CSID_VIDEO: u32 = 6;
const TAM_CHUNK: usize = 4096;
const VENTANA_ACK: u32 = 2_500_000;

#[derive(Debug)]
pub enum ErrorRtmp {
    Io(io::Error),
    Protocolo(String),
    /// El servidor rechazó la conexión o la clave.
    Rechazado(String),
    Tiempo(&'static str),
}

impl std::fmt::Display for ErrorRtmp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorRtmp::Io(e) => write!(f, "red: {e}"),
            ErrorRtmp::Protocolo(e) => write!(f, "protocolo: {e}"),
            ErrorRtmp::Rechazado(e) => write!(f, "el servidor rechazó: {e}"),
            ErrorRtmp::Tiempo(e) => write!(f, "tiempo agotado esperando {e}"),
        }
    }
}
impl std::error::Error for ErrorRtmp {}

impl From<io::Error> for ErrorRtmp {
    fn from(e: io::Error) -> Self {
        ErrorRtmp::Io(e)
    }
}
impl From<chunk::ErrorChunk> for ErrorRtmp {
    fn from(e: chunk::ErrorChunk) -> Self {
        ErrorRtmp::Protocolo(e.0)
    }
}
impl From<amf0::ErrorAmf> for ErrorRtmp {
    fn from(e: amf0::ErrorAmf) -> Self {
        ErrorRtmp::Protocolo(e.to_string())
    }
}

pub struct ClienteRtmp {
    con: Conexion,
    escritor: Escritor,
    lector: Lector,
    stream_id: u32,
    recibidos: u64,
    ultimo_ack: u64,
    ventana_servidor: u32,
    salida: Vec<u8>,
    pub enviados: u64,
}

fn es_espera(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

impl ClienteRtmp {
    /// Conecta y deja el stream listo para enviar medios.
    pub fn publicar(url: &UrlRtmp, clave: &str, timeout: Duration) -> Result<Self, ErrorRtmp> {
        let mut c = Self::conectar(url, timeout)?;
        c.iniciar_publicacion(clave, timeout)?;
        Ok(c)
    }

    /// Prueba de conexión: TCP (o TLS), handshake y `connect` a la app, sin publicar ni usar
    /// la clave. Si responde, el servidor y la app de la URL son correctos.
    pub fn probar(url: &UrlRtmp, timeout: Duration) -> Result<(), ErrorRtmp> {
        let c = Self::conectar(url, timeout)?;
        c.con.cerrar();
        Ok(())
    }

    /// TCP/TLS, handshake y `connect` a la app.
    fn conectar(url: &UrlRtmp, timeout: Duration) -> Result<Self, ErrorRtmp> {
        let mut con = Conexion::conectar(&url.host, url.puerto, url.tls, timeout)?;
        handshake::hacer(&mut con)?;
        // A partir de aquí las lecturas son cortas; las esperas se controlan con plazos.
        con.set_read_timeout(Some(Duration::from_millis(5)))?;
        let mut c = ClienteRtmp {
            con,
            escritor: Escritor::default(),
            lector: Lector::default(),
            stream_id: 0,
            recibidos: 0,
            ultimo_ack: 0,
            ventana_servidor: VENTANA_ACK,
            salida: Vec::with_capacity(64 * 1024),
            enviados: 0,
        };
        c.conectar_app(url, timeout)?;
        Ok(c)
    }

    fn conectar_app(&mut self, url: &UrlRtmp, timeout: Duration) -> Result<(), ErrorRtmp> {
        self.enviar_control(
            chunk::TIPO_SET_CHUNK_SIZE,
            &(TAM_CHUNK as u32).to_be_bytes(),
        )?;
        self.escritor.tam_chunk = TAM_CHUNK;

        self.comando(
            0,
            &[
                Amf0::texto("connect"),
                Amf0::Numero(1.0),
                Amf0::Objeto(vec![
                    ("app".into(), Amf0::texto(&url.app)),
                    ("type".into(), Amf0::texto("nonprivate")),
                    (
                        "flashVer".into(),
                        Amf0::texto("FMLE/3.0 (compatible; FMSc/1.0)"),
                    ),
                    ("swfUrl".into(), Amf0::texto(&url.tc_url)),
                    ("tcUrl".into(), Amf0::texto(&url.tc_url)),
                ]),
            ],
        )?;
        self.esperar_resultado(1.0, timeout, "respuesta a connect")?;
        Ok(())
    }

    fn iniciar_publicacion(&mut self, clave: &str, timeout: Duration) -> Result<(), ErrorRtmp> {
        self.comando(
            0,
            &[
                Amf0::texto("releaseStream"),
                Amf0::Numero(2.0),
                Amf0::Nulo,
                Amf0::texto(clave),
            ],
        )?;
        self.comando(
            0,
            &[
                Amf0::texto("FCPublish"),
                Amf0::Numero(3.0),
                Amf0::Nulo,
                Amf0::texto(clave),
            ],
        )?;
        self.comando(
            0,
            &[Amf0::texto("createStream"), Amf0::Numero(4.0), Amf0::Nulo],
        )?;
        let r = self.esperar_resultado(4.0, timeout, "respuesta a createStream")?;
        self.stream_id = r
            .get(3)
            .and_then(|v| v.como_numero())
            .ok_or_else(|| ErrorRtmp::Protocolo("createStream sin id".into()))?
            as u32;

        self.comando(
            self.stream_id,
            &[
                Amf0::texto("publish"),
                Amf0::Numero(5.0),
                Amf0::Nulo,
                Amf0::texto(clave),
                Amf0::texto("live"),
            ],
        )?;
        self.esperar_publicacion(timeout)?;
        Ok(())
    }

    fn enviar_control(&mut self, tipo: u8, datos: &[u8]) -> Result<(), ErrorRtmp> {
        self.enviar(CSID_CONTROL, tipo, 0, 0, datos)
    }

    fn comando(&mut self, stream_id: u32, valores: &[Amf0]) -> Result<(), ErrorRtmp> {
        let d = amf0::codificar(valores);
        self.enviar(CSID_COMANDO, chunk::TIPO_COMANDO_AMF0, stream_id, 0, &d)
    }

    fn enviar(
        &mut self,
        csid: u32,
        tipo: u8,
        stream_id: u32,
        ts: u32,
        datos: &[u8],
    ) -> Result<(), ErrorRtmp> {
        self.salida.clear();
        self.escritor
            .escribir(&mut self.salida, csid, tipo, stream_id, ts, datos);
        self.con.write_all(&self.salida)?;
        self.enviados += self.salida.len() as u64;
        Ok(())
    }

    /// Lee lo que haya llegado (sin bloquear más de ~5 ms) y atiende mensajes de control.
    /// Devuelve los comandos AMF0 recibidos.
    fn leer_disponible(&mut self) -> Result<Vec<Vec<Amf0>>, ErrorRtmp> {
        let mut tmp = [0u8; 16 * 1024];
        let mut comandos = Vec::new();
        loop {
            match self.con.read(&mut tmp) {
                Ok(0) => {
                    return Err(ErrorRtmp::Io(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "el servidor cerró la conexión",
                    )))
                }
                Ok(n) => {
                    self.recibidos += n as u64;
                    self.lector.alimentar(&tmp[..n]);
                    if n < tmp.len() {
                        break;
                    }
                }
                Err(e) if es_espera(&e) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
        while let Some(m) = self.lector.siguiente()? {
            if let Some(c) = self.atender_mensaje(m)? {
                comandos.push(c);
            }
        }
        if self.recibidos - self.ultimo_ack >= self.ventana_servidor as u64 {
            self.ultimo_ack = self.recibidos;
            let seq = (self.recibidos & 0xFFFF_FFFF) as u32;
            self.enviar_control(chunk::TIPO_ACK, &seq.to_be_bytes())?;
        }
        Ok(comandos)
    }

    fn atender_mensaje(&mut self, m: Mensaje) -> Result<Option<Vec<Amf0>>, ErrorRtmp> {
        match m.tipo {
            chunk::TIPO_SET_CHUNK_SIZE if m.datos.len() >= 4 => {
                let t = u32::from_be_bytes([m.datos[0], m.datos[1], m.datos[2], m.datos[3]])
                    & 0x7FFF_FFFF;
                self.lector.tam_chunk = (t as usize).clamp(1, 16 * 1024 * 1024);
            }
            chunk::TIPO_WINDOW_ACK if m.datos.len() >= 4 => {
                self.ventana_servidor =
                    u32::from_be_bytes([m.datos[0], m.datos[1], m.datos[2], m.datos[3]]).max(1);
            }
            chunk::TIPO_PEER_BW => {
                self.enviar_control(chunk::TIPO_WINDOW_ACK, &VENTANA_ACK.to_be_bytes())?;
            }
            chunk::TIPO_USER_CONTROL if m.datos.len() >= 6 => {
                let evento = u16::from_be_bytes([m.datos[0], m.datos[1]]);
                if evento == 6 {
                    // PingRequest → PingResponse
                    let mut r = vec![0, 7];
                    r.extend_from_slice(&m.datos[2..6]);
                    self.enviar_control(chunk::TIPO_USER_CONTROL, &r)?;
                }
            }
            chunk::TIPO_COMANDO_AMF0 => return Ok(Some(amf0::decodificar(&m.datos)?)),
            chunk::TIPO_COMANDO_AMF3 if !m.datos.is_empty() => {
                return Ok(Some(amf0::decodificar(&m.datos[1..])?))
            }
            _ => {}
        }
        Ok(None)
    }

    fn esperar_resultado(
        &mut self,
        txid: f64,
        timeout: Duration,
        que: &'static str,
    ) -> Result<Vec<Amf0>, ErrorRtmp> {
        let limite = Instant::now() + timeout;
        while Instant::now() < limite {
            for c in self.leer_disponible()? {
                let nombre = c.first().and_then(|v| v.como_texto()).unwrap_or("");
                let id = c.get(1).and_then(|v| v.como_numero());
                if id == Some(txid) {
                    match nombre {
                        "_result" => return Ok(c),
                        "_error" => return Err(ErrorRtmp::Rechazado(describir(&c))),
                        _ => {}
                    }
                }
            }
        }
        Err(ErrorRtmp::Tiempo(que))
    }

    fn esperar_publicacion(&mut self, timeout: Duration) -> Result<(), ErrorRtmp> {
        let limite = Instant::now() + timeout;
        while Instant::now() < limite {
            for c in self.leer_disponible()? {
                let nombre = c.first().and_then(|v| v.como_texto()).unwrap_or("");
                if nombre == "onStatus" {
                    let codigo = c
                        .iter()
                        .find_map(|v| v.propiedad("code").and_then(|x| x.como_texto()))
                        .unwrap_or("");
                    if codigo == "NetStream.Publish.Start" {
                        return Ok(());
                    }
                    if codigo.contains("BadName")
                        || codigo.contains("Failed")
                        || codigo.contains("Rejected")
                        || codigo.contains("Denied")
                    {
                        return Err(ErrorRtmp::Rechazado(describir(&c)));
                    }
                } else if nombre == "_error" {
                    return Err(ErrorRtmp::Rechazado(describir(&c)));
                }
            }
        }
        Err(ErrorRtmp::Tiempo("NetStream.Publish.Start"))
    }

    pub fn enviar_metadatos(&mut self, cuerpo: &[u8]) -> Result<(), ErrorRtmp> {
        self.enviar(
            CSID_DATOS,
            chunk::TIPO_DATOS_AMF0,
            self.stream_id,
            0,
            cuerpo,
        )
    }

    pub fn enviar_video(&mut self, ts_ms: u32, cuerpo: &[u8]) -> Result<(), ErrorRtmp> {
        self.enviar(CSID_VIDEO, chunk::TIPO_VIDEO, self.stream_id, ts_ms, cuerpo)
    }

    pub fn enviar_audio(&mut self, ts_ms: u32, cuerpo: &[u8]) -> Result<(), ErrorRtmp> {
        self.enviar(CSID_AUDIO, chunk::TIPO_AUDIO, self.stream_id, ts_ms, cuerpo)
    }

    /// Atiende pings/acks del servidor. Llamar con frecuencia mientras se transmite.
    pub fn atender(&mut self) -> Result<(), ErrorRtmp> {
        for c in self.leer_disponible()? {
            let nombre = c.first().and_then(|v| v.como_texto()).unwrap_or("");
            if nombre == "onStatus" {
                let codigo = c
                    .iter()
                    .find_map(|v| v.propiedad("code").and_then(|x| x.como_texto()))
                    .unwrap_or("");
                if codigo.contains("Unpublish") || codigo.contains("Failed") {
                    return Err(ErrorRtmp::Rechazado(describir(&c)));
                }
            }
        }
        Ok(())
    }

    /// Cierre ordenado (best effort).
    pub fn cerrar(mut self, clave: &str) {
        let _ = self.comando(
            0,
            &[
                Amf0::texto("FCUnpublish"),
                Amf0::Numero(6.0),
                Amf0::Nulo,
                Amf0::texto(clave),
            ],
        );
        let sid = self.stream_id as f64;
        let _ = self.comando(
            0,
            &[
                Amf0::texto("deleteStream"),
                Amf0::Numero(7.0),
                Amf0::Nulo,
                Amf0::Numero(sid),
            ],
        );
        let _ = self.con.flush();
        self.con.cerrar();
    }
}

/// Texto legible de un _error/onStatus (sin incluir la clave).
fn describir(c: &[Amf0]) -> String {
    for v in c {
        let cod = v.propiedad("code").and_then(|x| x.como_texto());
        let desc = v.propiedad("description").and_then(|x| x.como_texto());
        if cod.is_some() || desc.is_some() {
            return format!("{} {}", cod.unwrap_or(""), desc.unwrap_or(""))
                .trim()
                .to_string();
        }
    }
    "sin detalle".into()
}

#[cfg(test)]
pub(crate) mod servidor_prueba {
    //! Servidor RTMP mínimo para tests: acepta una publicación y guarda los mensajes.
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;

    pub struct Recibido {
        pub comandos: Vec<String>,
        pub medios: Vec<Mensaje>,
    }

    /// `rechazar`: responde BadName al publish.
    pub fn iniciar(rechazar: bool, max_medios: usize) -> (u16, mpsc::Receiver<Recibido>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let puerto = l.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut c0c1 = vec![0u8; 1 + handshake::TAM];
            s.read_exact(&mut c0c1).unwrap();
            let mut r = vec![3u8];
            r.extend(std::iter::repeat_n(1u8, handshake::TAM));
            r.extend_from_slice(&c0c1[1..]);
            s.write_all(&r).unwrap();
            let mut c2 = vec![0u8; handshake::TAM];
            s.read_exact(&mut c2).unwrap();

            let esc = Escritor { tam_chunk: 128 };
            let mut lec = Lector::default();
            let mut rec = Recibido {
                comandos: vec![],
                medios: vec![],
            };
            let mut buf = [0u8; 8192];
            let mut out = vec![];
            // El servidor manda un ping y un set peer bandwidth para probar el cliente.
            esc.escribir(
                &mut out,
                2,
                chunk::TIPO_USER_CONTROL,
                0,
                0,
                &[0, 6, 0, 0, 0, 9],
            );
            esc.escribir(&mut out, 2, chunk::TIPO_PEER_BW, 0, 0, &[0, 0, 0x10, 0, 2]);
            s.write_all(&out).unwrap();
            loop {
                let n = match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                lec.alimentar(&buf[..n]);
                while let Some(m) = lec.siguiente().unwrap() {
                    match m.tipo {
                        chunk::TIPO_SET_CHUNK_SIZE => {
                            lec.tam_chunk =
                                u32::from_be_bytes(m.datos[..4].try_into().unwrap()) as usize
                        }
                        chunk::TIPO_COMANDO_AMF0 => {
                            let v = amf0::decodificar(&m.datos).unwrap();
                            let nombre = v[0].como_texto().unwrap().to_string();
                            let tx_id = v[1].como_numero().unwrap();
                            rec.comandos.push(nombre.clone());
                            let resp = match nombre.as_str() {
                                "connect" => Some(vec![
                                    Amf0::texto("_result"),
                                    Amf0::Numero(tx_id),
                                    Amf0::Objeto(vec![]),
                                    Amf0::Objeto(vec![(
                                        "code".into(),
                                        Amf0::texto("NetConnection.Connect.Success"),
                                    )]),
                                ]),
                                "createStream" => Some(vec![
                                    Amf0::texto("_result"),
                                    Amf0::Numero(tx_id),
                                    Amf0::Nulo,
                                    Amf0::Numero(1.0),
                                ]),
                                "publish" => Some(vec![
                                    Amf0::texto("onStatus"),
                                    Amf0::Numero(0.0),
                                    Amf0::Nulo,
                                    Amf0::Objeto(vec![(
                                        "code".into(),
                                        Amf0::texto(if rechazar {
                                            "NetStream.Publish.BadName"
                                        } else {
                                            "NetStream.Publish.Start"
                                        }),
                                    )]),
                                ]),
                                _ => None,
                            };
                            if let Some(resp) = resp {
                                let mut out = vec![];
                                esc.escribir(
                                    &mut out,
                                    3,
                                    chunk::TIPO_COMANDO_AMF0,
                                    0,
                                    0,
                                    &amf0::codificar(&resp),
                                );
                                s.write_all(&out).unwrap();
                            }
                        }
                        chunk::TIPO_AUDIO | chunk::TIPO_VIDEO | chunk::TIPO_DATOS_AMF0 => {
                            rec.medios.push(m)
                        }
                        _ => {}
                    }
                }
                if rec.medios.len() >= max_medios {
                    break;
                }
            }
            let _ = tx.send(rec);
        });
        (puerto, rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publica_contra_servidor_local() {
        let (puerto, rx) = servidor_prueba::iniciar(false, 3);
        let url = UrlRtmp::parse(&format!("rtmp://127.0.0.1:{puerto}/app")).unwrap();
        let mut c = ClienteRtmp::publicar(&url, "clave", Duration::from_secs(5)).unwrap();
        c.enviar_metadatos(&[2, 0, 1, b'x']).unwrap();
        let grande = vec![7u8; 10_000];
        c.enviar_video(0, &grande).unwrap();
        c.enviar_audio(21, &[0xAF, 1, 5]).unwrap();
        // El servidor de prueba cierra al recibir 3 mensajes: atender puede ver EOF.
        let _ = c.atender();
        let r = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            r.comandos,
            vec![
                "connect",
                "releaseStream",
                "FCPublish",
                "createStream",
                "publish"
            ]
        );
        assert_eq!(r.medios.len(), 3);
        assert_eq!(r.medios[1].datos, grande);
        assert_eq!(r.medios[1].stream_id, 1);
        assert_eq!(r.medios[2].timestamp, 21);
    }

    #[test]
    fn clave_rechazada() {
        let (puerto, _rx) = servidor_prueba::iniciar(true, 1);
        let url = UrlRtmp::parse(&format!("rtmp://127.0.0.1:{puerto}/app")).unwrap();
        match ClienteRtmp::publicar(&url, "mala", Duration::from_secs(5)) {
            Err(ErrorRtmp::Rechazado(m)) => assert!(m.contains("BadName")),
            Err(e) => panic!("error inesperado: {e}"),
            Ok(_) => panic!("debió rechazar"),
        }
    }
}
