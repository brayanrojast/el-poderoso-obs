//! Un destino RTMP en su propio hilo, con reconexión automática.

use crate::flv;
use crate::media::{ConfigAudio, ConfigVideo, Paquete};
use crate::rtmp::{ClienteRtmp, ErrorRtmp, UrlRtmp};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EstadoDestino {
    Detenido = 0,
    Conectando = 1,
    EnVivo = 2,
    Reconectando = 3,
    Error = 4,
}

impl EstadoDestino {
    fn de_u8(v: u8) -> Self {
        match v {
            1 => Self::Conectando,
            2 => Self::EnVivo,
            3 => Self::Reconectando,
            4 => Self::Error,
            _ => Self::Detenido,
        }
    }

    pub fn texto(self) -> &'static str {
        match self {
            Self::Detenido => "detenido",
            Self::Conectando => "conectando…",
            Self::EnVivo => "en vivo",
            Self::Reconectando => "reconectando…",
            Self::Error => "error",
        }
    }
}

/// Estadísticas compartidas con la interfaz.
#[derive(Default)]
pub struct Estadisticas {
    estado: AtomicU8,
    pub bytes: AtomicU64,
    pub reconexiones: AtomicU32,
    pub frames: AtomicU64,
    pub ultimo_error: Mutex<String>,
    pub detener: AtomicBool,
}

impl Estadisticas {
    pub fn estado(&self) -> EstadoDestino {
        EstadoDestino::de_u8(self.estado.load(Ordering::Relaxed))
    }
    fn poner(&self, e: EstadoDestino) {
        self.estado.store(e as u8, Ordering::Relaxed);
    }
    fn error(&self, e: &str) {
        if let Ok(mut g) = self.ultimo_error.lock() {
            *g = e.to_string();
        }
    }
}

pub struct ParametrosDestino {
    pub nombre: String,
    pub url: String,
    pub clave: String,
}

/// Arranca el hilo del destino. Termina cuando se cierra el canal o se pide detener.
pub fn iniciar(
    p: ParametrosDestino,
    rx: Receiver<Paquete>,
    stats: Arc<Estadisticas>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name(format!("rtmp-{}", p.nombre))
        .spawn(move || ejecutar(p, rx, stats))
        .expect("hilo rtmp")
}

fn ejecutar(p: ParametrosDestino, rx: Receiver<Paquete>, stats: Arc<Estadisticas>) {
    let url = match UrlRtmp::parse(&p.url) {
        Ok(u) => u,
        Err(e) => {
            log::error!("[{}] URL inválida: {e}", p.nombre);
            stats.error(&e);
            stats.poner(EstadoDestino::Error);
            return;
        }
    };
    let mut cfg_v: Option<Arc<ConfigVideo>> = None;
    let mut cfg_a: Option<ConfigAudio> = None;
    let mut espera = Duration::from_secs(2);
    let mut primera = true;
    loop {
        if stats.detener.load(Ordering::Relaxed) {
            break;
        }
        stats.poner(if primera {
            EstadoDestino::Conectando
        } else {
            EstadoDestino::Reconectando
        });
        log::info!(
            "[{}] conectando a {}://{}:{}/{}",
            p.nombre,
            if url.tls { "rtmps" } else { "rtmp" },
            url.host,
            url.puerto,
            url.app
        );
        match ClienteRtmp::publicar(&url, &p.clave, Duration::from_secs(10)) {
            Ok(cli) => {
                log::info!("[{}] publicando", p.nombre);
                stats.poner(EstadoDestino::EnVivo);
                espera = Duration::from_secs(2);
                match transmitir(cli, &p, &rx, &stats, &mut cfg_v, &mut cfg_a) {
                    Fin::Terminado => break,
                    Fin::Error(e) => {
                        log::warn!("[{}] se cortó: {e}", p.nombre);
                        stats.error(&e.to_string());
                    }
                }
            }
            Err(e) => {
                log::warn!("[{}] no conectó: {e}", p.nombre);
                stats.error(&e.to_string());
                if matches!(e, ErrorRtmp::Rechazado(_)) && primera {
                    // Clave o URL mal puestas: no insistir.
                    stats.poner(EstadoDestino::Error);
                    // Seguir vaciando el canal para no acumular memoria hasta que se detenga.
                    while rx.recv().is_ok() {
                        if stats.detener.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                    return;
                }
            }
        }
        primera = false;
        stats.reconexiones.fetch_add(1, Ordering::Relaxed);
        stats.poner(EstadoDestino::Reconectando);
        // Mientras espera, consumir el canal (guardando configs) para no bloquear a nadie.
        let hasta = Instant::now() + espera;
        while Instant::now() < hasta {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Paquete::ConfigVideo(v)) => cfg_v = Some(v),
                Ok(Paquete::ConfigAudio(a)) => cfg_a = Some(a),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    stats.poner(EstadoDestino::Detenido);
                    return;
                }
            }
            if stats.detener.load(Ordering::Relaxed) {
                break;
            }
        }
        espera = (espera * 2).min(Duration::from_secs(30));
    }
    stats.poner(EstadoDestino::Detenido);
    log::info!(
        "[{}] detenido: {:.1} MB enviados, {} reconexiones",
        p.nombre,
        stats.bytes.load(Ordering::Relaxed) as f64 / 1e6,
        stats.reconexiones.load(Ordering::Relaxed)
    );
}

enum Fin {
    Terminado,
    Error(ErrorRtmp),
}

fn ms(us: i64) -> u32 {
    (us.max(0) / 1000) as u32
}

fn transmitir(
    mut cli: ClienteRtmp,
    p: &ParametrosDestino,
    rx: &Receiver<Paquete>,
    stats: &Estadisticas,
    cfg_v: &mut Option<Arc<ConfigVideo>>,
    cfg_a: &mut Option<ConfigAudio>,
) -> Fin {
    let mut cabeceras_enviadas = false;
    let mut con_video = false;
    // Cada conexión empieza en t=0 (algunos servidores rechazan timestamps iniciales grandes).
    let mut base_us: Option<i64> = None;
    let mut ultimo_atender = Instant::now();
    let mut base_bytes = cli.enviados;

    macro_rules! intentar {
        ($e:expr) => {
            if let Err(e) = $e {
                return Fin::Error(e);
            }
        };
    }

    loop {
        if stats.detener.load(Ordering::Relaxed) {
            cli.cerrar(&p.clave);
            return Fin::Terminado;
        }
        let paquete = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(x) => Some(x),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                cli.cerrar(&p.clave);
                return Fin::Terminado;
            }
        };
        if let Some(paq) = paquete {
            match paq {
                Paquete::ConfigVideo(v) => {
                    let cambio = cfg_v.as_deref() != Some(&*v);
                    *cfg_v = Some(v);
                    if cambio {
                        cabeceras_enviadas = false;
                        con_video = false;
                    }
                }
                Paquete::ConfigAudio(a) => {
                    if *cfg_a != Some(a) {
                        *cfg_a = Some(a);
                        cabeceras_enviadas = false;
                        con_video = false;
                    }
                }
                Paquete::Video(v) => {
                    if !cabeceras_enviadas {
                        if !v.clave || cfg_v.is_none() {
                            continue;
                        }
                        intentar!(enviar_cabeceras(&mut cli, cfg_v.as_deref(), cfg_a.as_ref()));
                        cabeceras_enviadas = true;
                    }
                    if !con_video && !v.clave {
                        continue;
                    }
                    con_video = true;
                    let base = *base_us.get_or_insert(v.dts_us);
                    let cts = ((v.pts_us - v.dts_us) / 1000) as i32;
                    intentar!(cli.enviar_video(
                        ms(v.dts_us - base),
                        &flv::video_frame(v.clave, cts, &v.datos)
                    ));
                    stats.frames.fetch_add(1, Ordering::Relaxed);
                }
                Paquete::Audio(a) => {
                    // El audio empieza junto con el primer keyframe.
                    if let (true, Some(base)) = (con_video, base_us) {
                        if a.pts_us >= base {
                            intentar!(
                                cli.enviar_audio(ms(a.pts_us - base), &flv::audio_frame(&a.datos))
                            );
                        }
                    }
                }
            }
        }
        stats
            .bytes
            .fetch_add(cli.enviados - base_bytes, Ordering::Relaxed);
        base_bytes = cli.enviados;
        if ultimo_atender.elapsed() > Duration::from_millis(250) {
            ultimo_atender = Instant::now();
            intentar!(cli.atender());
        }
    }
}

fn enviar_cabeceras(
    cli: &mut ClienteRtmp,
    v: Option<&ConfigVideo>,
    a: Option<&ConfigAudio>,
) -> Result<(), ErrorRtmp> {
    cli.enviar_metadatos(&flv::metadatos(v, a))?;
    if let Some(v) = v {
        cli.enviar_video(0, &flv::video_secuencia(v))?;
    }
    if let Some(a) = a {
        cli.enviar_audio(0, &flv::audio_secuencia(a))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{PaqueteAudio, PaqueteVideo};
    use crate::rtmp::chunk;
    use crate::rtmp::cliente::servidor_prueba;
    use std::sync::mpsc::sync_channel;

    #[test]
    fn transmite_cabeceras_y_frames() {
        // metadatos + seq video + seq audio + 2 video + 1 audio = 6
        let (puerto, srv) = servidor_prueba::iniciar(false, 6);
        let (tx, rx) = sync_channel(100);
        let stats = Arc::new(Estadisticas::default());
        let h = iniciar(
            ParametrosDestino {
                nombre: "prueba".into(),
                url: format!("rtmp://127.0.0.1:{puerto}/app"),
                clave: "k".into(),
            },
            rx,
            stats.clone(),
        );
        tx.send(Paquete::ConfigVideo(Arc::new(ConfigVideo {
            ancho: 1920,
            alto: 1080,
            fps: 30,
            bitrate_kbps: 6000,
            sps: vec![0x67, 100, 0, 40],
            pps: vec![0x68, 1],
        })))
        .unwrap();
        tx.send(Paquete::ConfigAudio(ConfigAudio {
            sample_rate: 48000,
            canales: 2,
            bitrate_kbps: 160,
        }))
        .unwrap();
        let v = |clave, t: i64| {
            Paquete::Video(PaqueteVideo {
                pts_us: t,
                dts_us: t,
                clave,
                datos: Arc::from(&[0, 0, 0, 1, 0x65][..]),
            })
        };
        tx.send(v(false, 0)).unwrap(); // se descarta: no es clave
        tx.send(Paquete::Audio(PaqueteAudio {
            pts_us: 0,
            datos: Arc::from(&[1u8][..]),
        }))
        .unwrap(); // descartado
        tx.send(v(true, 33_333)).unwrap();
        tx.send(Paquete::Audio(PaqueteAudio {
            pts_us: 40_000,
            datos: Arc::from(&[2u8][..]),
        }))
        .unwrap();
        tx.send(v(false, 66_666)).unwrap();
        let r = srv.recv_timeout(Duration::from_secs(10)).unwrap();
        let tipos: Vec<u8> = r.medios.iter().map(|m| m.tipo).collect();
        assert_eq!(
            tipos,
            vec![
                chunk::TIPO_DATOS_AMF0,
                chunk::TIPO_VIDEO,
                chunk::TIPO_AUDIO,
                chunk::TIPO_VIDEO,
                chunk::TIPO_AUDIO,
                chunk::TIPO_VIDEO
            ]
        );
        assert_eq!(r.medios[3].datos[0], 0x17);
        // Rebasado: el primer keyframe es t=0.
        assert_eq!(r.medios[3].timestamp, 0);
        assert_eq!(r.medios[4].timestamp, 6);
        stats.detener.store(true, Ordering::Relaxed);
        drop(tx);
        h.join().unwrap();
    }
}
