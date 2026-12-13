//! Prueba de conexión y del equipo antes de transmitir: ping y conexión RTMP a cada destino,
//! subida real (medida mientras se transmite o con la prueba de ancho de banda de Twitch)
//! y un veredicto con el bitrate recomendado.

use crate::proyecto::{Ajustes, Destino, Lienzo};
use crate::rtmp::{ClienteRtmp, UrlRtmp};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Latencia hacia un servidor (ms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ping {
    pub minimo: f64,
    pub promedio: f64,
    /// Variación promedio entre una medida y la siguiente.
    pub jitter: f64,
    pub perdidos: u32,
}

/// Resume tiempos de conexión en ms (None = esa medida falló).
pub fn resumir_ping(medidas: &[Option<f64>]) -> Option<Ping> {
    let ok: Vec<f64> = medidas.iter().flatten().copied().collect();
    if ok.is_empty() {
        return None;
    }
    let minimo = ok.iter().copied().fold(f64::MAX, f64::min);
    let promedio = ok.iter().sum::<f64>() / ok.len() as f64;
    let jitter = if ok.len() > 1 {
        ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (ok.len() - 1) as f64
    } else {
        0.0
    };
    Some(Ping {
        minimo,
        promedio,
        jitter,
        perdidos: (medidas.len() - ok.len()) as u32,
    })
}

/// Ping por TCP: tiempo en abrir la conexión al puerto del servidor, `n` veces.
/// (El ping clásico ICMP necesita permisos de administrador; este mide lo mismo que sufre el stream.)
pub fn ping_tcp(host: &str, puerto: u16, n: usize, timeout: Duration) -> Result<Ping, String> {
    let addr = (host, puerto)
        .to_socket_addrs()
        .map_err(|e| format!("no se encontró {host}: {e}"))?
        .next()
        .ok_or_else(|| format!("no se encontró {host}"))?;
    let mut medidas = Vec::with_capacity(n);
    for i in 0..n {
        let t = Instant::now();
        let r = TcpStream::connect_timeout(&addr, timeout);
        medidas.push(r.ok().map(|_| t.elapsed().as_secs_f64() * 1000.0));
        if i + 1 < n {
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    resumir_ping(&medidas).ok_or_else(|| format!("{host} no responde"))
}

/// Resultado de probar un destino.
#[derive(Clone, Debug)]
pub struct PruebaDestino {
    pub ping: Ping,
    /// Tiempo de la conexión RTMP completa (TLS, handshake y `connect`), en ms.
    pub conexion_ms: f64,
}

/// Prueba un servidor RTMP: ping y conexión completa a la app (sin clave, sin salir al aire).
pub fn probar_destino(url: &str) -> Result<PruebaDestino, String> {
    let u = UrlRtmp::parse(url)?;
    let timeout = Duration::from_secs(6);
    let ping = ping_tcp(&u.host, u.puerto, 5, timeout)?;
    let t = Instant::now();
    ClienteRtmp::probar(&u, timeout).map_err(|e| e.to_string())?;
    Ok(PruebaDestino {
        ping,
        conexion_ms: t.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Subida que necesita la transmisión (kbps): cada destino activo recibe su propia copia del
/// video de su lienzo más el audio.
pub fn subida_necesaria(a: &Ajustes, destinos: &[Destino]) -> u32 {
    destinos
        .iter()
        .filter(|d| d.activo)
        .map(|d| {
            let video = match d.lienzo {
                Lienzo::Horizontal => a.bitrate_kbps,
                Lienzo::Vertical => a.bitrate_vertical_kbps,
            };
            video + a.audio_kbps
        })
        .sum()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nivel {
    Bien,
    Justo,
    Insuficiente,
}

impl Nivel {
    pub fn texto(self) -> &'static str {
        match self {
            Nivel::Bien => "Bien",
            Nivel::Justo => "Justo",
            Nivel::Insuficiente => "No alcanza",
        }
    }
}

/// Veredicto de una parte de la prueba.
#[derive(Clone, Debug, PartialEq)]
pub struct Veredicto {
    pub nivel: Nivel,
    pub mensaje: String,
}

/// ¿Alcanza la subida? Se pide un 50 % de margen (el internet de casa varía y hay picos).
/// `sugerido_kbps`: bitrate de video por destino que sí entraría, si hace falta bajarlo.
pub fn evaluar_subida(
    subida_mbps: f64,
    necesario_kbps: u32,
    destinos: usize,
) -> (Veredicto, Option<u32>) {
    let necesario = necesario_kbps as f64 / 1000.0;
    if necesario_kbps == 0 {
        return (
            Veredicto {
                nivel: Nivel::Bien,
                mensaje: format!(
                    "Subida de {subida_mbps:.1} Mbps. Activa un destino para saber si alcanza."
                ),
            },
            None,
        );
    }
    let margen = subida_mbps / necesario;
    let sugerido = || {
        // 70 % de la subida repartido entre los destinos, menos el audio, en pasos de 500.
        let por_destino = subida_mbps * 1000.0 * 0.7 / destinos.max(1) as f64 - 160.0;
        let k = ((por_destino / 500.0).floor() * 500.0).max(500.0) as u32;
        Some(k)
    };
    if margen >= 1.5 {
        (
            Veredicto {
                nivel: Nivel::Bien,
                mensaje: format!(
                    "Subida de {subida_mbps:.1} Mbps: sobra para los {necesario:.1} Mbps que usa la transmisión."
                ),
            },
            None,
        )
    } else if margen >= 1.0 {
        (
            Veredicto {
                nivel: Nivel::Justo,
                mensaje: format!(
                    "Subida de {subida_mbps:.1} Mbps para {necesario:.1} Mbps: alcanza, pero sin margen. Si el internet baja, se cortará."
                ),
            },
            sugerido(),
        )
    } else {
        (
            Veredicto {
                nivel: Nivel::Insuficiente,
                mensaje: format!(
                    "Subida de {subida_mbps:.1} Mbps y la transmisión usa {necesario:.1} Mbps: no alcanza. Baja la calidad o transmite a menos destinos."
                ),
            },
            sugerido(),
        )
    }
}

/// Latencia: importa la variación (jitter) más que el ping en sí.
pub fn evaluar_ping(p: &Ping) -> Veredicto {
    let base = format!(
        "{:.0} ms (variación {:.0} ms{})",
        p.promedio,
        p.jitter,
        if p.perdidos > 0 {
            format!(", {} sin respuesta", p.perdidos)
        } else {
            String::new()
        }
    );
    let (nivel, extra) = if p.perdidos > 1 || p.promedio > 250.0 || p.jitter > 80.0 {
        (
            Nivel::Insuficiente,
            "conexión inestable: usa cable en vez de wifi o cambia de servidor",
        )
    } else if p.perdidos == 1 || p.promedio > 120.0 || p.jitter > 30.0 {
        (Nivel::Justo, "aceptable; con cable sería más estable")
    } else {
        (Nivel::Bien, "estable")
    };
    Veredicto {
        nivel,
        mensaje: format!("{base}: {extra}."),
    }
}

/// Uso del equipo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Equipo {
    /// CPU de todo el sistema (0–100).
    pub cpu_total: f32,
    /// CPU de esta app (100 = un núcleo completo).
    pub cpu_app: f32,
    pub ram_total_mb: u64,
    pub ram_libre_mb: u64,
    /// RAM que usa esta app.
    pub ram_app_mb: u64,
    /// Tiempo de composición por frame y frames perdidos en la medición.
    pub ms_frame: u32,
    pub fps: u32,
    pub frames_perdidos: u64,
}

/// ¿El equipo aguanta? Mira CPU, RAM y si el video llega a tiempo.
pub fn evaluar_equipo(e: &Equipo) -> Vec<Veredicto> {
    let mut v = Vec::new();
    let cpu = format!("CPU al {:.0} %", e.cpu_total);
    v.push(if e.cpu_total >= 90.0 {
        Veredicto {
            nivel: Nivel::Insuficiente,
            mensaje: format!(
                "{cpu}: el equipo está saturado. Cierra programas pesados (juegos, navegador con muchas pestañas) o baja a 720p."
            ),
        }
    } else if e.cpu_total >= 70.0 {
        Veredicto {
            nivel: Nivel::Justo,
            mensaje: format!("{cpu}: queda poco margen. Cierra lo que no uses."),
        }
    } else {
        Veredicto {
            nivel: Nivel::Bien,
            mensaje: format!("{cpu}: hay margen."),
        }
    });
    if e.ram_total_mb > 0 {
        let gb = |mb: u64| mb as f64 / 1024.0;
        let ram = format!(
            "RAM libre {:.1} de {:.0} GB",
            gb(e.ram_libre_mb),
            gb(e.ram_total_mb)
        );
        v.push(if e.ram_libre_mb < 1024 {
            Veredicto {
                nivel: Nivel::Insuficiente,
                mensaje: format!("{ram}: muy poca. El sistema puede trabarse; cierra programas."),
            }
        } else if e.ram_libre_mb < 2048 {
            Veredicto {
                nivel: Nivel::Justo,
                mensaje: format!("{ram}: justa."),
            }
        } else {
            Veredicto {
                nivel: Nivel::Bien,
                mensaje: format!("{ram}: suficiente."),
            }
        });
    }
    if e.fps > 0 {
        let presupuesto = 1000.0 / e.fps as f64;
        let video = format!(
            "Video: {} ms por frame (máximo {:.0} ms a {} fps), {} frames perdidos",
            e.ms_frame, presupuesto, e.fps, e.frames_perdidos
        );
        v.push(
            if e.frames_perdidos > 0 || e.ms_frame as f64 > presupuesto * 0.9 {
                Veredicto {
                    nivel: Nivel::Insuficiente,
                    mensaje: format!(
                        "{video}: el equipo no alcanza a componer a tiempo. Baja a 720p, a 30 fps o quita fuentes."
                    ),
                }
            } else if e.ms_frame as f64 > presupuesto * 0.6 {
                Veredicto {
                    nivel: Nivel::Justo,
                    mensaje: format!("{video}: va al límite."),
                }
            } else {
                Veredicto {
                    nivel: Nivel::Bien,
                    mensaje: format!("{video}: sobrado."),
                }
            },
        );
    }
    v
}

/// Aviso de sobrecarga mientras se transmite (None = todo bien).
pub fn aviso_sobrecarga(e: &Equipo) -> Option<String> {
    if e.cpu_total >= 92.0 {
        Some(format!(
            "Equipo sobrecargado: CPU al {:.0} %. Cierra programas o baja la calidad.",
            e.cpu_total
        ))
    } else if e.ram_total_mb > 0 && e.ram_libre_mb < 700 {
        Some(format!(
            "Queda muy poca RAM ({} MB). Cierra programas para evitar cortes.",
            e.ram_libre_mb
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_resumen() {
        let p = resumir_ping(&[Some(20.0), Some(30.0), None, Some(25.0)]).unwrap();
        assert_eq!(p.minimo, 20.0);
        assert_eq!(p.promedio, 25.0);
        assert_eq!(p.jitter, 7.5);
        assert_eq!(p.perdidos, 1);
        assert!(resumir_ping(&[None, None]).is_none());
    }

    #[test]
    fn veredicto_de_ping() {
        let p = |prom, jit, perd| Ping {
            minimo: prom,
            promedio: prom,
            jitter: jit,
            perdidos: perd,
        };
        assert_eq!(evaluar_ping(&p(30.0, 3.0, 0)).nivel, Nivel::Bien);
        assert_eq!(evaluar_ping(&p(150.0, 3.0, 0)).nivel, Nivel::Justo);
        assert_eq!(evaluar_ping(&p(30.0, 100.0, 0)).nivel, Nivel::Insuficiente);
        assert_eq!(evaluar_ping(&p(30.0, 3.0, 2)).nivel, Nivel::Insuficiente);
    }

    fn destino(lienzo: Lienzo, activo: bool) -> Destino {
        Destino {
            id: 1,
            nombre: "x".into(),
            url: "rtmp://a/b".into(),
            lienzo,
            activo,
        }
    }

    #[test]
    fn subida_por_destino_y_lienzo() {
        let a = Ajustes {
            bitrate_kbps: 6000,
            bitrate_vertical_kbps: 4000,
            audio_kbps: 160,
            ..Ajustes::default()
        };
        let d = [
            destino(Lienzo::Horizontal, true),
            destino(Lienzo::Vertical, true),
            destino(Lienzo::Horizontal, false),
        ];
        assert_eq!(subida_necesaria(&a, &d), 6160 + 4160);
    }

    #[test]
    fn veredicto_de_subida() {
        assert_eq!(evaluar_subida(20.0, 6160, 1).0.nivel, Nivel::Bien);
        let (v, s) = evaluar_subida(7.0, 6160, 1);
        assert_eq!(v.nivel, Nivel::Justo);
        assert_eq!(s, Some(4500));
        let (v, s) = evaluar_subida(5.0, 12320, 2);
        assert_eq!(v.nivel, Nivel::Insuficiente);
        assert_eq!(s, Some(1500));
        assert_eq!(evaluar_subida(5.0, 0, 0).0.nivel, Nivel::Bien);
    }

    #[test]
    fn veredicto_de_equipo() {
        let e = Equipo {
            cpu_total: 40.0,
            ram_total_mb: 16384,
            ram_libre_mb: 6000,
            ms_frame: 8,
            fps: 30,
            ..Equipo::default()
        };
        assert!(evaluar_equipo(&e).iter().all(|v| v.nivel == Nivel::Bien));
        let mal = Equipo {
            cpu_total: 95.0,
            ram_libre_mb: 500,
            ms_frame: 40,
            frames_perdidos: 3,
            ..e
        };
        assert!(evaluar_equipo(&mal)
            .iter()
            .all(|v| v.nivel == Nivel::Insuficiente));
        assert!(aviso_sobrecarga(&e).is_none());
        assert!(aviso_sobrecarga(&mal).is_some());
    }

    #[test]
    fn ping_y_conexion_locales() {
        // Ping: un puerto que acepta conexiones.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        std::thread::spawn(move || for _ in l.incoming() {});
        let ping = ping_tcp("127.0.0.1", p, 3, Duration::from_secs(2)).unwrap();
        assert_eq!(ping.perdidos, 0);
        // Conexión RTMP completa (sin publicar) contra el servidor de pruebas.
        let (puerto, _rx) = crate::rtmp::cliente::servidor_prueba::iniciar(false, 1);
        let u = UrlRtmp::parse(&format!("rtmp://127.0.0.1:{puerto}/live")).unwrap();
        ClienteRtmp::probar(&u, Duration::from_secs(3)).unwrap();
        assert!(probar_destino("http://x").is_err());
    }
}
