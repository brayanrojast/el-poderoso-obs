//! Cuerpos de tags FLV (lo que viaja en los mensajes RTMP de audio/video/datos).

use crate::aac;
use crate::amf0::{self, Amf0};
use crate::h264;
use crate::media::{ConfigAudio, ConfigVideo};

pub const TIPO_AUDIO: u8 = 8;
pub const TIPO_VIDEO: u8 = 9;
pub const TIPO_DATOS: u8 = 18;

/// Secuencia AVC (avcC).
pub fn video_secuencia(cfg: &ConfigVideo) -> Vec<u8> {
    let mut v = vec![0x17, 0x00, 0, 0, 0];
    v.extend_from_slice(&h264::avc_decoder_config(&cfg.sps, &cfg.pps));
    v
}

/// Frame H.264. `cts_ms` = pts - dts.
pub fn video_frame(clave: bool, cts_ms: i32, datos_avcc: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(5 + datos_avcc.len());
    v.push(if clave { 0x17 } else { 0x27 });
    v.push(0x01);
    let c = cts_ms.to_be_bytes();
    v.extend_from_slice(&c[1..4]);
    v.extend_from_slice(datos_avcc);
    v
}

/// Byte de cabecera de audio AAC: formato 10, 44 kHz (siempre 3 para AAC), 16 bits, estéreo.
const AAC_CABECERA: u8 = 0xAF;

pub fn audio_secuencia(cfg: &ConfigAudio) -> Vec<u8> {
    let asc = aac::audio_specific_config(cfg.sample_rate, cfg.canales);
    vec![AAC_CABECERA, 0x00, asc[0], asc[1]]
}

pub fn audio_frame(datos: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(2 + datos.len());
    v.push(AAC_CABECERA);
    v.push(0x01);
    v.extend_from_slice(datos);
    v
}

/// `@setDataFrame onMetaData` para RTMP.
pub fn metadatos(video: Option<&ConfigVideo>, audio: Option<&ConfigAudio>) -> Vec<u8> {
    let mut p: Vec<(String, Amf0)> = Vec::new();
    if let Some(v) = video {
        p.push(("width".into(), Amf0::Numero(v.ancho as f64)));
        p.push(("height".into(), Amf0::Numero(v.alto as f64)));
        p.push(("framerate".into(), Amf0::Numero(v.fps as f64)));
        p.push(("videocodecid".into(), Amf0::Numero(7.0)));
        p.push(("videodatarate".into(), Amf0::Numero(v.bitrate_kbps as f64)));
    }
    if let Some(a) = audio {
        p.push(("audiocodecid".into(), Amf0::Numero(10.0)));
        p.push(("audiodatarate".into(), Amf0::Numero(a.bitrate_kbps as f64)));
        p.push(("audiosamplerate".into(), Amf0::Numero(a.sample_rate as f64)));
        p.push(("audiosamplesize".into(), Amf0::Numero(16.0)));
        p.push(("audiochannels".into(), Amf0::Numero(a.canales as f64)));
        p.push(("stereo".into(), Amf0::Bool(a.canales == 2)));
    }
    p.push((
        "encoder".into(),
        Amf0::Texto(format!(
            "{} {}",
            crate::NOMBRE_APP,
            env!("CARGO_PKG_VERSION")
        )),
    ));
    amf0::codificar(&[
        Amf0::texto("@setDataFrame"),
        Amf0::texto("onMetaData"),
        Amf0::ArregloEcma(p),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_video() {
        let f = video_frame(true, 33, &[9, 9]);
        assert_eq!(f, vec![0x17, 1, 0, 0, 33, 9, 9]);
        let f = video_frame(false, -1, &[]);
        assert_eq!(f, vec![0x27, 1, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn audio() {
        let cfg = ConfigAudio {
            sample_rate: 48000,
            canales: 2,
            bitrate_kbps: 160,
        };
        assert_eq!(audio_secuencia(&cfg), vec![0xAF, 0, 0x11, 0x90]);
        assert_eq!(audio_frame(&[1]), vec![0xAF, 1, 1]);
    }

    #[test]
    fn metadatos_decodificables() {
        let m = metadatos(None, None);
        let v = amf0::decodificar(&m).unwrap();
        assert_eq!(v[0].como_texto(), Some("@setDataFrame"));
        assert!(v[2].propiedad("encoder").is_some());
    }
}
