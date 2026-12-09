//! Conexión TCP o TLS (rtmps) hacia el servidor.

use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub enum Conexion {
    Plana(TcpStream),
    #[cfg(feature = "tls")]
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Conexion {
    pub fn conectar(host: &str, puerto: u16, tls: bool, timeout: Duration) -> io::Result<Self> {
        let mut ultimo = io::Error::new(io::ErrorKind::NotFound, "no se pudo resolver el servidor");
        let mut tcp = None;
        for addr in (host, puerto).to_socket_addrs()? {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(s) => {
                    tcp = Some(s);
                    break;
                }
                Err(e) => ultimo = e,
            }
        }
        let tcp = tcp.ok_or(ultimo)?;
        tcp.set_nodelay(true)?;
        tcp.set_read_timeout(Some(timeout))?;
        tcp.set_write_timeout(Some(timeout))?;
        if tls {
            return Self::tls(host, tcp);
        }
        Ok(Conexion::Plana(tcp))
    }

    #[cfg(feature = "tls")]
    fn tls(host: &str, tcp: TcpStream) -> io::Result<Self> {
        use std::sync::Arc;
        let raices = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        #[allow(deprecated)]
        let proveedor = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(proveedor)
            .with_safe_default_protocol_versions()
            .map_err(|e| io::Error::other(e.to_string()))?
            .with_root_certificates(raices)
            .with_no_client_auth();
        let nombre = rustls::pki_types::ServerName::try_from(host.to_string())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        let con = rustls::ClientConnection::new(Arc::new(config), nombre)
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Conexion::Tls(Box::new(rustls::StreamOwned::new(con, tcp))))
    }

    #[cfg(not(feature = "tls"))]
    fn tls(_host: &str, _tcp: TcpStream) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "rtmps no está disponible en esta compilación",
        ))
    }

    fn tcp(&self) -> &TcpStream {
        match self {
            Conexion::Plana(s) => s,
            #[cfg(feature = "tls")]
            Conexion::Tls(s) => s.get_ref(),
        }
    }

    pub fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        self.tcp().set_read_timeout(t)
    }

    pub fn cerrar(&self) {
        let _ = self.tcp().shutdown(std::net::Shutdown::Both);
    }
}

impl Read for Conexion {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Conexion::Plana(s) => s.read(buf),
            #[cfg(feature = "tls")]
            Conexion::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Conexion {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Conexion::Plana(s) => s.write(buf),
            #[cfg(feature = "tls")]
            Conexion::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Conexion::Plana(s) => s.flush(),
            #[cfg(feature = "tls")]
            Conexion::Tls(s) => s.flush(),
        }
    }
}
