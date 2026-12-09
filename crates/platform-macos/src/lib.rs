//! Implementación de macOS: ScreenCaptureKit, AVFoundation, Metal, VideoToolbox, AudioToolbox.

mod sistema;
pub use sistema::MacSystemInfo;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;
