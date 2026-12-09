//! Utilidades H.264: AVCC, avcC, Annex B.

/// Recorre NALUs en formato AVCC (prefijo de longitud de 4 bytes).
pub fn nalus_avcc(datos: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut i = 0usize;
    std::iter::from_fn(move || {
        if i + 4 > datos.len() {
            return None;
        }
        let n = u32::from_be_bytes([datos[i], datos[i + 1], datos[i + 2], datos[i + 3]]) as usize;
        let ini = i + 4;
        let fin = ini.checked_add(n)?;
        if fin > datos.len() {
            return None;
        }
        i = fin;
        Some(&datos[ini..fin])
    })
}

/// Tipo de NALU (5 bits bajos del primer byte).
pub fn tipo_nalu(nalu: &[u8]) -> u8 {
    nalu.first().map(|b| b & 0x1F).unwrap_or(0)
}

/// ¿Contiene un frame IDR?
pub fn es_idr(datos_avcc: &[u8]) -> bool {
    nalus_avcc(datos_avcc).any(|n| tipo_nalu(n) == 5)
}

/// AVCDecoderConfigurationRecord (caja avcC / secuencia FLV).
pub fn avc_decoder_config(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let perfil = sps.get(1).copied().unwrap_or(100);
    let compat = sps.get(2).copied().unwrap_or(0);
    let nivel = sps.get(3).copied().unwrap_or(40);
    let mut v = Vec::with_capacity(16 + sps.len() + pps.len());
    v.push(1);
    v.push(perfil);
    v.push(compat);
    v.push(nivel);
    v.push(0xFF); // 6 bits reservados + lengthSizeMinusOne = 3
    v.push(0xE1); // 3 bits reservados + 1 SPS
    v.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    v.extend_from_slice(sps);
    v.push(1);
    v.extend_from_slice(&(pps.len() as u16).to_be_bytes());
    v.extend_from_slice(pps);
    if matches!(perfil, 100 | 110 | 122 | 144) {
        // 4:2:0, 8 bits (lo que entrega VideoToolbox), sin SPS ext.
        v.extend_from_slice(&[0xFD, 0xF8, 0xF8, 0x00]);
    }
    v
}

/// Convierte AVCC → Annex B (para depurar o guardar .h264).
pub fn avcc_a_annexb(datos: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(datos.len());
    for n in nalus_avcc(datos) {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(n);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avcc(nalus: &[&[u8]]) -> Vec<u8> {
        let mut v = vec![];
        for n in nalus {
            v.extend_from_slice(&(n.len() as u32).to_be_bytes());
            v.extend_from_slice(n);
        }
        v
    }

    #[test]
    fn recorre_nalus() {
        let d = avcc(&[&[0x65, 1, 2], &[0x41, 9]]);
        let v: Vec<_> = nalus_avcc(&d).collect();
        assert_eq!(v.len(), 2);
        assert_eq!(tipo_nalu(v[0]), 5);
        assert!(es_idr(&d));
        assert!(!es_idr(&avcc(&[&[0x41, 1]])));
    }

    #[test]
    fn nalu_truncada_no_explota() {
        let d = [0, 0, 0, 9, 1, 2];
        assert_eq!(nalus_avcc(&d).count(), 0);
        assert_eq!(nalus_avcc(&[0, 0]).count(), 0);
    }

    #[test]
    fn avcc_record_high() {
        let sps = [0x67, 100, 0, 40, 0xAA];
        let pps = [0x68, 0xBB];
        let r = avc_decoder_config(&sps, &pps);
        assert_eq!(&r[..6], &[1, 100, 0, 40, 0xFF, 0xE1]);
        assert_eq!(&r[6..8], &[0, 5]);
        assert_eq!(&r[8..13], &sps);
        assert_eq!(r[13], 1);
        assert_eq!(&r[16..18], &pps);
        assert_eq!(&r[18..], &[0xFD, 0xF8, 0xF8, 0]);
    }

    #[test]
    fn annexb() {
        let d = avcc(&[&[0x65, 1]]);
        assert_eq!(avcc_a_annexb(&d), vec![0, 0, 0, 1, 0x65, 1]);
    }
}
