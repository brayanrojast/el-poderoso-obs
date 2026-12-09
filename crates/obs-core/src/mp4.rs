//! MP4 fragmentado (fMP4): un segmento inicial (ftyp+moov) y luego moof+mdat por cada GOP.
//! Si se corta la luz, el archivo sigue siendo reproducible hasta el último fragmento escrito.

use crate::aac;
use crate::clock::us_a_escala;
use crate::h264;
use crate::media::{ConfigAudio, ConfigVideo};

pub const ESCALA_VIDEO: u32 = 90_000;

/// Escribe una caja: tamaño (4) + tipo (4) + contenido.
fn caja(out: &mut Vec<u8>, tipo: &[u8; 4], f: impl FnOnce(&mut Vec<u8>)) {
    let ini = out.len();
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(tipo);
    f(out);
    let tam = (out.len() - ini) as u32;
    out[ini..ini + 4].copy_from_slice(&tam.to_be_bytes());
}

fn caja_full(
    out: &mut Vec<u8>,
    tipo: &[u8; 4],
    version: u8,
    flags: u32,
    f: impl FnOnce(&mut Vec<u8>),
) {
    caja(out, tipo, |o| {
        o.push(version);
        o.extend_from_slice(&flags.to_be_bytes()[1..]);
        f(o);
    });
}

fn u16b(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_be_bytes());
}
fn u32b(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_be_bytes());
}
fn u64b(o: &mut Vec<u8>, v: u64) {
    o.extend_from_slice(&v.to_be_bytes());
}

const MATRIZ: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

pub const PISTA_VIDEO: u32 = 1;
pub const PISTA_AUDIO: u32 = 2;

/// Segmento inicial.
pub fn inicial(v: &ConfigVideo, a: Option<&ConfigAudio>) -> Vec<u8> {
    let mut o = Vec::with_capacity(1024);
    caja(&mut o, b"ftyp", |o| {
        o.extend_from_slice(b"isom");
        u32b(o, 0x200);
        for m in [b"isom", b"iso6", b"avc1", b"mp41"] {
            o.extend_from_slice(m);
        }
    });
    caja(&mut o, b"moov", |o| {
        caja_full(o, b"mvhd", 0, 0, |o| {
            u32b(o, 0);
            u32b(o, 0);
            u32b(o, 1000);
            u32b(o, 0);
            u32b(o, 0x0001_0000);
            u16b(o, 0x0100);
            o.extend_from_slice(&[0; 10]);
            for m in MATRIZ {
                u32b(o, m);
            }
            o.extend_from_slice(&[0; 24]);
            u32b(o, 3);
        });
        trak_video(o, v);
        if let Some(a) = a {
            trak_audio(o, a);
        }
        caja(o, b"mvex", |o| {
            for id in [PISTA_VIDEO, PISTA_AUDIO]
                .into_iter()
                .take(if a.is_some() { 2 } else { 1 })
            {
                caja_full(o, b"trex", 0, 0, |o| {
                    u32b(o, id);
                    u32b(o, 1);
                    u32b(o, 0);
                    u32b(o, 0);
                    u32b(o, 0);
                });
            }
        });
    });
    o
}

fn tkhd(o: &mut Vec<u8>, id: u32, audio: bool, ancho: u32, alto: u32) {
    caja_full(o, b"tkhd", 0, 3, |o| {
        u32b(o, 0);
        u32b(o, 0);
        u32b(o, id);
        u32b(o, 0);
        u32b(o, 0);
        o.extend_from_slice(&[0; 8]);
        u16b(o, 0);
        u16b(o, if audio { 1 } else { 0 });
        u16b(o, if audio { 0x0100 } else { 0 });
        u16b(o, 0);
        for m in MATRIZ {
            u32b(o, m);
        }
        u32b(o, ancho << 16);
        u32b(o, alto << 16);
    });
}

fn mdhd_hdlr(o: &mut Vec<u8>, escala: u32, tipo: &[u8; 4], nombre: &str) {
    caja_full(o, b"mdhd", 0, 0, |o| {
        u32b(o, 0);
        u32b(o, 0);
        u32b(o, escala);
        u32b(o, 0);
        u16b(o, 0x55C4); // "und"
        u16b(o, 0);
    });
    caja_full(o, b"hdlr", 0, 0, |o| {
        u32b(o, 0);
        o.extend_from_slice(tipo);
        o.extend_from_slice(&[0; 12]);
        o.extend_from_slice(nombre.as_bytes());
        o.push(0);
    });
}

fn dinf_tablas_vacias(o: &mut Vec<u8>, stsd: impl FnOnce(&mut Vec<u8>)) {
    caja(o, b"dinf", |o| {
        caja_full(o, b"dref", 0, 0, |o| {
            u32b(o, 1);
            caja_full(o, b"url ", 0, 1, |_| {});
        });
    });
    caja(o, b"stbl", |o| {
        caja_full(o, b"stsd", 0, 0, |o| {
            u32b(o, 1);
            stsd(o);
        });
        for t in [b"stts", b"stsc", b"stco"] {
            caja_full(o, t, 0, 0, |o| u32b(o, 0));
        }
        caja_full(o, b"stsz", 0, 0, |o| {
            u32b(o, 0);
            u32b(o, 0);
        });
    });
}

fn trak_video(o: &mut Vec<u8>, v: &ConfigVideo) {
    caja(o, b"trak", |o| {
        tkhd(o, PISTA_VIDEO, false, v.ancho, v.alto);
        caja(o, b"mdia", |o| {
            mdhd_hdlr(o, ESCALA_VIDEO, b"vide", "Video");
            caja(o, b"minf", |o| {
                caja_full(o, b"vmhd", 0, 1, |o| o.extend_from_slice(&[0; 8]));
                dinf_tablas_vacias(o, |o| {
                    caja(o, b"avc1", |o| {
                        o.extend_from_slice(&[0; 6]);
                        u16b(o, 1);
                        o.extend_from_slice(&[0; 16]);
                        u16b(o, v.ancho as u16);
                        u16b(o, v.alto as u16);
                        u32b(o, 0x0048_0000);
                        u32b(o, 0x0048_0000);
                        u32b(o, 0);
                        u16b(o, 1);
                        o.extend_from_slice(&[0; 32]);
                        u16b(o, 0x18);
                        u16b(o, 0xFFFF);
                        caja(o, b"avcC", |o| {
                            o.extend_from_slice(&h264::avc_decoder_config(&v.sps, &v.pps))
                        });
                    });
                });
            });
        });
    });
}

fn esds(o: &mut Vec<u8>, a: &ConfigAudio) {
    let asc = aac::audio_specific_config(a.sample_rate, a.canales);
    caja_full(o, b"esds", 0, 0, |o| {
        // ES_Descriptor
        o.extend_from_slice(&[0x03, 0x19]);
        u16b(o, PISTA_AUDIO as u16);
        o.push(0);
        // DecoderConfigDescriptor
        o.extend_from_slice(&[0x04, 0x11, 0x40, 0x15]);
        o.extend_from_slice(&[0, 0, 0]); // bufferSizeDB
        u32b(o, a.bitrate_kbps * 1000);
        u32b(o, a.bitrate_kbps * 1000);
        // DecoderSpecificInfo
        o.extend_from_slice(&[0x05, 0x02, asc[0], asc[1]]);
        // SLConfigDescriptor
        o.extend_from_slice(&[0x06, 0x01, 0x02]);
    });
}

fn trak_audio(o: &mut Vec<u8>, a: &ConfigAudio) {
    caja(o, b"trak", |o| {
        tkhd(o, PISTA_AUDIO, true, 0, 0);
        caja(o, b"mdia", |o| {
            mdhd_hdlr(o, a.sample_rate, b"soun", "Audio");
            caja(o, b"minf", |o| {
                caja_full(o, b"smhd", 0, 0, |o| u32b(o, 0));
                dinf_tablas_vacias(o, |o| {
                    caja(o, b"mp4a", |o| {
                        o.extend_from_slice(&[0; 6]);
                        u16b(o, 1);
                        o.extend_from_slice(&[0; 8]);
                        u16b(o, a.canales as u16);
                        u16b(o, 16);
                        u32b(o, 0);
                        u32b(o, a.sample_rate << 16);
                        esds(o, a);
                    });
                });
            });
        });
    });
}

/// Muestra lista para un fragmento.
#[derive(Debug, Clone)]
pub struct Muestra {
    /// dts en la escala de la pista.
    pub dts: i64,
    pub duracion: u32,
    pub cts: i32,
    pub clave: bool,
    pub datos: crate::media::Datos,
}

fn trun(o: &mut Vec<u8>, muestras: &[Muestra], offset_datos: u32, con_cts: bool) -> usize {
    let mut flags = 0x000001 | 0x000100 | 0x000200 | 0x000400;
    if con_cts {
        flags |= 0x000800;
    }
    let mut pos_offset = 0;
    caja_full(o, b"trun", 1, flags, |o| {
        u32b(o, muestras.len() as u32);
        pos_offset = o.len();
        u32b(o, offset_datos);
        for m in muestras {
            u32b(o, m.duracion);
            u32b(o, m.datos.len() as u32);
            u32b(o, if m.clave { 0x0200_0000 } else { 0x0101_0000 });
            if con_cts {
                o.extend_from_slice(&m.cts.to_be_bytes());
            }
        }
    });
    pos_offset
}

/// moof + mdat con muestras de video y audio.
pub fn fragmento(secuencia: u32, video: &[Muestra], audio: &[Muestra]) -> Vec<u8> {
    let tam_datos: usize = video.iter().chain(audio).map(|m| m.datos.len()).sum();
    let mut o = Vec::with_capacity(tam_datos + 512 + 16 * (video.len() + audio.len()));
    let mut parches: Vec<(usize, usize)> = Vec::new(); // (posición del offset, bytes previos en mdat)
    caja(&mut o, b"moof", |o| {
        caja_full(o, b"mfhd", 0, 0, |o| u32b(o, secuencia));
        let mut previo = 0usize;
        for (pista, muestras, con_cts) in [(PISTA_VIDEO, video, true), (PISTA_AUDIO, audio, false)]
        {
            if muestras.is_empty() {
                continue;
            }
            caja(o, b"traf", |o| {
                caja_full(o, b"tfhd", 0, 0x020000, |o| u32b(o, pista));
                caja_full(o, b"tfdt", 1, 0, |o| u64b(o, muestras[0].dts.max(0) as u64));
                let p = trun(o, muestras, 0, con_cts);
                parches.push((p, previo));
            });
            previo += muestras.iter().map(|m| m.datos.len()).sum::<usize>();
        }
    });
    let tam_moof = o.len();
    for (pos, previo) in parches {
        let off = (tam_moof + 8 + previo) as u32;
        o[pos..pos + 4].copy_from_slice(&off.to_be_bytes());
    }
    let tam_mdat = 8 + tam_datos;
    u32b(&mut o, tam_mdat as u32);
    o.extend_from_slice(b"mdat");
    for m in video.iter().chain(audio) {
        o.extend_from_slice(&m.datos);
    }
    o
}

/// Arma fragmentos a partir de paquetes con tiempos en us. Corta en cada keyframe (≥ 1 s).
pub struct Fragmentador {
    pub escala_audio: u32,
    video: Vec<(i64, i64, bool, crate::media::Datos)>, // dts_us, pts_us, clave, datos
    audio: Vec<(i64, crate::media::Datos)>,
    secuencia: u32,
    origen_us: Option<i64>,
    muestras_audio: i64,
    audio_iniciado: bool,
    ultima_duracion_video: u32,
}

impl Fragmentador {
    pub fn nuevo(escala_audio: u32) -> Self {
        Fragmentador {
            escala_audio,
            video: Vec::new(),
            audio: Vec::new(),
            secuencia: 1,
            origen_us: None,
            muestras_audio: 0,
            audio_iniciado: false,
            ultima_duracion_video: ESCALA_VIDEO / 30,
        }
    }

    /// Agrega video. Si toca cortar, devuelve el fragmento anterior.
    pub fn video(
        &mut self,
        dts_us: i64,
        pts_us: i64,
        clave: bool,
        datos: crate::media::Datos,
    ) -> Option<Vec<u8>> {
        if self.origen_us.is_none() {
            if !clave {
                return None;
            }
            self.origen_us = Some(dts_us);
        }
        let mut salida = None;
        if clave && !self.video.is_empty() {
            let dur = dts_us - self.video[0].0;
            if dur >= 900_000 {
                salida = Some(self.cerrar(Some(dts_us)));
            }
        }
        self.video.push((dts_us, pts_us, clave, datos));
        salida
    }

    pub fn audio(&mut self, pts_us: i64, datos: crate::media::Datos) {
        if let Some(o) = self.origen_us {
            if pts_us >= o {
                if !self.audio_iniciado {
                    // Alinear el primer frame de audio con el video.
                    self.muestras_audio = us_a_escala(pts_us - o, self.escala_audio);
                    self.audio_iniciado = true;
                }
                self.audio.push((pts_us, datos));
            }
        }
    }

    /// Cierra el fragmento en curso (al detener, `siguiente_dts_us` = None).
    pub fn cerrar(&mut self, siguiente_dts_us: Option<i64>) -> Vec<u8> {
        let origen = self.origen_us.unwrap_or(0);
        let v = std::mem::take(&mut self.video);
        let mut mv = Vec::with_capacity(v.len());
        for (i, (dts, pts, clave, datos)) in v.iter().enumerate() {
            let d0 = us_a_escala(dts - origen, ESCALA_VIDEO);
            let siguiente = v.get(i + 1).map(|x| x.0).or(siguiente_dts_us);
            let dur = match siguiente {
                Some(s) => (us_a_escala(s - origen, ESCALA_VIDEO) - d0).max(1) as u32,
                None => self.ultima_duracion_video,
            };
            self.ultima_duracion_video = dur;
            mv.push(Muestra {
                dts: d0,
                duracion: dur,
                cts: (us_a_escala(pts - origen, ESCALA_VIDEO) - d0) as i32,
                clave: *clave,
                datos: datos.clone(),
            });
        }
        let a = std::mem::take(&mut self.audio);
        let mut ma = Vec::with_capacity(a.len());
        for (_, datos) in a {
            // El audio AAC tiene duración fija: el tiempo se cuenta en muestras (sin deriva).
            ma.push(Muestra {
                dts: self.muestras_audio,
                duracion: aac::MUESTRAS_POR_FRAME,
                cts: 0,
                clave: true,
                datos,
            });
            self.muestras_audio += aac::MUESTRAS_POR_FRAME as i64;
        }
        let f = fragmento(self.secuencia, &mv, &ma);
        self.secuencia += 1;
        f
    }

    pub fn vacio(&self) -> bool {
        self.video.is_empty() && self.audio.is_empty()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Arc;

    /// Recorre cajas de primer nivel: (tipo, inicio, tamaño).
    pub fn cajas(d: &[u8]) -> Vec<([u8; 4], usize, usize)> {
        let mut v = vec![];
        let mut i = 0;
        while i + 8 <= d.len() {
            let t = u32::from_be_bytes(d[i..i + 4].try_into().unwrap()) as usize;
            assert!(t >= 8 && i + t <= d.len(), "caja mal formada en {i}");
            v.push((d[i + 4..i + 8].try_into().unwrap(), i, t));
            i += t;
        }
        assert_eq!(i, d.len());
        v
    }

    fn buscar(d: &[u8], tipo: &[u8; 4]) -> Option<usize> {
        d.windows(4).position(|w| w == tipo).map(|p| p - 4)
    }

    fn cfg() -> (ConfigVideo, ConfigAudio) {
        (
            ConfigVideo {
                ancho: 1920,
                alto: 1080,
                fps: 30,
                bitrate_kbps: 6000,
                sps: vec![0x67, 100, 0, 40],
                pps: vec![0x68, 1],
            },
            ConfigAudio {
                sample_rate: 48000,
                canales: 2,
                bitrate_kbps: 160,
            },
        )
    }

    #[test]
    fn inicial_bien_formado() {
        let (v, a) = cfg();
        let d = inicial(&v, Some(&a));
        let c = cajas(&d);
        assert_eq!(&c[0].0, b"ftyp");
        assert_eq!(&c[1].0, b"moov");
        assert!(buscar(&d, b"avcC").is_some());
        assert!(buscar(&d, b"esds").is_some());
        assert_eq!(d.windows(4).filter(|w| w == b"trex").count(), 2);
    }

    #[test]
    fn offsets_apuntan_a_los_datos() {
        let datos_v: crate::media::Datos = Arc::from(&[0xAAu8; 10][..]);
        let datos_a: crate::media::Datos = Arc::from(&[0xBBu8; 3][..]);
        let mv = vec![Muestra {
            dts: 0,
            duracion: 3000,
            cts: 0,
            clave: true,
            datos: datos_v,
        }];
        let ma = vec![Muestra {
            dts: 0,
            duracion: 1024,
            cts: 0,
            clave: true,
            datos: datos_a,
        }];
        let f = fragmento(1, &mv, &ma);
        let c = cajas(&f);
        assert_eq!(&c[0].0, b"moof");
        assert_eq!(&c[1].0, b"mdat");
        // Cada trun: version/flags(4) + count(4) + offset(4)
        let mut offs = vec![];
        let mut i = 0;
        while let Some(p) = buscar(&f[i..], b"trun") {
            let base = i + p + 8 + 4 + 4;
            offs.push(u32::from_be_bytes(f[base..base + 4].try_into().unwrap()) as usize);
            i += p + 8;
        }
        assert_eq!(offs.len(), 2);
        assert_eq!(f[offs[0]], 0xAA);
        assert_eq!(f[offs[1]], 0xBB);
        assert_eq!(offs[1] - offs[0], 10);
    }

    #[test]
    fn fragmentador_corta_en_keyframes() {
        let mut fr = Fragmentador::nuevo(48000);
        let d: crate::media::Datos = Arc::from(&[1u8][..]);
        assert!(fr.video(0, 0, false, d.clone()).is_none()); // ignorado: no es clave
        let mut fragmentos = vec![];
        for i in 0..90i64 {
            let t = 1_000_000 + i * 33_333;
            if let Some(f) = fr.video(t, t, i % 30 == 0, d.clone()) {
                fragmentos.push(f);
            }
            fr.audio(t, d.clone());
        }
        // Clave en 0, 30, 60 → corta al llegar a 30 y a 60.
        assert_eq!(fragmentos.len(), 2);
        let ultimo = fr.cerrar(None);
        for f in fragmentos.iter().chain(std::iter::once(&ultimo)) {
            let c = cajas(f);
            assert_eq!(c.len(), 2);
        }
        assert!(fr.vacio());
    }
}
