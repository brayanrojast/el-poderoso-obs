//! Convierte CMSampleBuffers de audio (mic o sistema) a f32 intercalado estéreo y los empuja a un ring buffer.

use objc2_core_audio_types::{
    kAudioFormatFlagIsFloat, kAudioFormatFlagIsNonInterleaved, AudioBuffer,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{
    CMAudioFormatDescriptionGetStreamBasicDescription, CMBlockBuffer, CMSampleBuffer,
};
use obs_core::audio;
use std::ptr::{self, NonNull};

/// AudioBufferList con espacio para 2 buffers (planar estéreo).
#[repr(C)]
struct ListaBuffers {
    n: u32,
    buffers: [AudioBuffer; 2],
}

/// Estado por fuente: el productor del ring y un buffer de trabajo reutilizable.
pub struct EntradaAudio {
    pub productor: rtrb::Producer<f32>,
    trabajo: Vec<f32>,
    pub avisado: bool,
}

impl EntradaAudio {
    pub fn nueva(productor: rtrb::Producer<f32>) -> Self {
        EntradaAudio {
            productor,
            trabajo: vec![0.0; 48_000 * 2],
            avisado: false,
        }
    }

    /// Procesa un sample buffer. Si el ring está lleno, descarta lo que no cabe.
    pub fn empujar(&mut self, sb: &CMSampleBuffer) {
        unsafe {
            let Some(fd) = sb.format_description() else {
                return;
            };
            let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(&fd);
            if asbd.is_null() {
                return;
            }
            let asbd = *asbd;
            if asbd.mSampleRate as u32 != audio::SAMPLE_RATE && !self.avisado {
                log::warn!(
                    "Audio a {} Hz (se esperaba 48000): puede sonar con otro tono",
                    asbd.mSampleRate
                );
                self.avisado = true;
            }
            let es_float = asbd.mFormatFlags & kAudioFormatFlagIsFloat != 0;
            let planar = asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0;
            let bits = asbd.mBitsPerChannel;
            let canales = asbd.mChannelsPerFrame.max(1) as usize;

            let mut lista = ListaBuffers {
                n: 0,
                buffers: [AudioBuffer {
                    mNumberChannels: 0,
                    mDataByteSize: 0,
                    mData: ptr::null_mut(),
                }; 2],
            };
            let mut bloque: *mut CMBlockBuffer = ptr::null_mut();
            let st = sb.audio_buffer_list_with_retained_block_buffer(
                ptr::null_mut(),
                (&mut lista as *mut ListaBuffers).cast(),
                std::mem::size_of::<ListaBuffers>(),
                None,
                None,
                1, // kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment
                &mut bloque,
            );
            // Liberar el block buffer al salir.
            let _guardia = NonNull::new(bloque).map(|b| CFRetained::from_raw(b));
            if st != 0 || lista.n == 0 {
                return;
            }

            let frames = sb.num_samples().max(0) as usize;
            let frames = frames.min(self.trabajo.len() / 2);
            let leer = |b: &AudioBuffer, i: usize| -> f32 {
                if b.mData.is_null() {
                    return 0.0;
                }
                if es_float && bits == 32 {
                    let n = b.mDataByteSize as usize / 4;
                    if i < n {
                        *(b.mData as *const f32).add(i)
                    } else {
                        0.0
                    }
                } else if !es_float && bits == 16 {
                    let n = b.mDataByteSize as usize / 2;
                    if i < n {
                        *(b.mData as *const i16).add(i) as f32 / 32768.0
                    } else {
                        0.0
                    }
                } else if !es_float && bits == 32 {
                    let n = b.mDataByteSize as usize / 4;
                    if i < n {
                        *(b.mData as *const i32).add(i) as f32 / 2147483648.0
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            };
            let b0 = &lista.buffers[0];
            let b1 = if lista.n > 1 { &lista.buffers[1] } else { b0 };
            for f in 0..frames {
                let (l, r) = if planar {
                    (leer(b0, f), leer(b1, f))
                } else if canales >= 2 {
                    (leer(b0, f * canales), leer(b0, f * canales + 1))
                } else {
                    let m = leer(b0, f);
                    (m, m)
                };
                self.trabajo[2 * f] = l;
                self.trabajo[2 * f + 1] = r;
            }
            // Siempre en pares (L, R) para no cruzar los canales.
            let n = (frames * 2).min(self.productor.slots()) & !1;
            if let Ok(mut chunk) = self.productor.write_chunk_uninit(n) {
                let (a, b) = chunk.as_mut_slices();
                let la = a.len();
                for (i, x) in a.iter_mut().enumerate() {
                    x.write(self.trabajo[i]);
                }
                for (i, x) in b.iter_mut().enumerate() {
                    x.write(self.trabajo[la + i]);
                }
                chunk.commit_all();
            }
        }
    }
}
