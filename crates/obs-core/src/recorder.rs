//! Grabación a MP4 fragmentado en un hilo propio.

use crate::media::{ConfigAudio, ConfigVideo, Paquete};
use crate::mp4::{self, Fragmentador};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct EstadoGrabacion {
    pub bytes: AtomicU64,
    pub grabando: AtomicBool,
    pub detener: AtomicBool,
    pub error: Mutex<Option<String>>,
}

pub fn iniciar(
    ruta: PathBuf,
    rx: Receiver<Paquete>,
    estado: Arc<EstadoGrabacion>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("grabacion".into())
        .spawn(move || {
            if let Err(e) = ejecutar(&ruta, rx, &estado) {
                log::error!("Grabación {}: {e}", ruta.display());
                if let Ok(mut g) = estado.error.lock() {
                    *g = Some(e.to_string());
                }
            }
            estado.grabando.store(false, Ordering::Relaxed);
        })
        .expect("hilo grabación")
}

fn ejecutar(
    ruta: &PathBuf,
    rx: Receiver<Paquete>,
    estado: &EstadoGrabacion,
) -> std::io::Result<()> {
    if let Some(dir) = ruta.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut cfg_v: Option<Arc<ConfigVideo>> = None;
    let mut cfg_a: Option<ConfigAudio> = None;
    let mut archivo: Option<BufWriter<File>> = None;
    let mut frag = Fragmentador::nuevo(48_000);
    estado.grabando.store(true, Ordering::Relaxed);
    log::info!("Grabando en {}", ruta.display());

    let escribir = |archivo: &mut BufWriter<File>, d: &[u8]| -> std::io::Result<()> {
        archivo.write_all(d)?;
        archivo.flush()?;
        // Al disco de verdad en cada fragmento (~2 s): sobrevive a un corte de luz.
        archivo.get_ref().sync_data()?;
        estado.bytes.fetch_add(d.len() as u64, Ordering::Relaxed);
        Ok(())
    };

    loop {
        if estado.detener.load(Ordering::Relaxed) {
            break;
        }
        let p = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(p) => p,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match p {
            Paquete::ConfigVideo(v) => cfg_v = Some(v),
            Paquete::ConfigAudio(a) => {
                frag.escala_audio = a.sample_rate;
                cfg_a = Some(a)
            }
            Paquete::Video(v) => {
                if archivo.is_none() {
                    let Some(cv) = cfg_v.as_deref() else { continue };
                    if !v.clave {
                        continue;
                    }
                    let mut f = BufWriter::with_capacity(1 << 20, File::create(ruta)?);
                    escribir(&mut f, &mp4::inicial(cv, cfg_a.as_ref()))?;
                    archivo = Some(f);
                }
                if let Some(f) = frag.video(v.dts_us, v.pts_us, v.clave, v.datos) {
                    escribir(archivo.as_mut().unwrap(), &f)?;
                }
            }
            Paquete::Audio(a) => {
                if cfg_a.is_some() {
                    frag.audio(a.pts_us, a.datos)
                }
            }
        }
    }
    if let Some(f) = archivo.as_mut() {
        if !frag.vacio() {
            let ultimo = frag.cerrar(None);
            escribir(f, &ultimo)?;
        }
    }
    log::info!("Grabación terminada: {}", ruta.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{PaqueteAudio, PaqueteVideo};
    use std::sync::mpsc::sync_channel;

    #[test]
    fn graba_archivo_valido() {
        let dir = std::env::temp_dir().join(format!("epo-test-{}", std::process::id()));
        let ruta = dir.join("prueba.mp4");
        let (tx, rx) = sync_channel(1000);
        let estado = Arc::new(EstadoGrabacion::default());
        let h = iniciar(ruta.clone(), rx, estado.clone());
        tx.send(Paquete::ConfigVideo(Arc::new(ConfigVideo {
            ancho: 1280,
            alto: 720,
            fps: 30,
            bitrate_kbps: 3000,
            sps: vec![0x67, 100, 0, 31],
            pps: vec![0x68, 1],
        })))
        .unwrap();
        tx.send(Paquete::ConfigAudio(ConfigAudio {
            sample_rate: 48000,
            canales: 2,
            bitrate_kbps: 128,
        }))
        .unwrap();
        for i in 0..100i64 {
            let t = i * 33_333;
            tx.send(Paquete::Video(PaqueteVideo {
                pts_us: t,
                dts_us: t,
                clave: i % 60 == 0,
                datos: Arc::from(&[0, 0, 0, 1, 0x41][..]),
            }))
            .unwrap();
            tx.send(Paquete::Audio(PaqueteAudio {
                pts_us: t,
                datos: Arc::from(&[9u8; 4][..]),
            }))
            .unwrap();
        }
        drop(tx);
        h.join().unwrap();
        let d = std::fs::read(&ruta).unwrap();
        let c = crate::mp4::tests::cajas(&d);
        let tipos: Vec<&[u8; 4]> = c.iter().map(|x| &x.0).collect();
        assert_eq!(tipos[0], b"ftyp");
        assert_eq!(tipos[1], b"moov");
        assert_eq!(tipos.iter().filter(|t| **t == b"moof").count(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
