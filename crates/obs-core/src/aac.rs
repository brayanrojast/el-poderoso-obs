//! AAC-LC: AudioSpecificConfig (para FLV y MP4).

const FRECUENCIAS: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];

/// Muestras por frame AAC-LC.
pub const MUESTRAS_POR_FRAME: u32 = 1024;

pub fn indice_frecuencia(sample_rate: u32) -> Option<u8> {
    FRECUENCIAS
        .iter()
        .position(|&f| f == sample_rate)
        .map(|i| i as u8)
}

/// AudioSpecificConfig de 2 bytes para AAC-LC (object type 2).
pub fn audio_specific_config(sample_rate: u32, canales: u8) -> [u8; 2] {
    let fi = indice_frecuencia(sample_rate).unwrap_or(3) as u16;
    let v: u16 = (2 << 11) | (fi << 7) | ((canales as u16 & 0xF) << 3);
    v.to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asc_48k_estereo() {
        assert_eq!(audio_specific_config(48000, 2), [0x11, 0x90]);
    }

    #[test]
    fn asc_44k_estereo() {
        assert_eq!(audio_specific_config(44100, 2), [0x12, 0x10]);
    }
}
