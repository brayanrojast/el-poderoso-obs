//! Implementación de macOS (ScreenCaptureKit, Metal, VideoToolbox…).

use obs_platform::SystemInfo;
use std::process::Command;

/// Lee datos del Mac con herramientas del sistema (no hace falta permiso).
pub struct MacSystemInfo;

fn salida(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "?".into())
}

impl SystemInfo for MacSystemInfo {
    fn datos(&self) -> Vec<(String, String)> {
        if !cfg!(target_os = "macos") {
            return vec![("Sistema".into(), std::env::consts::OS.into())];
        }
        let gpu = salida("system_profiler", &["SPDisplaysDataType"])
            .lines()
            .filter_map(|l| l.trim().strip_prefix("Chipset Model:"))
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(", ");
        vec![
            (
                "macOS".into(),
                format!(
                    "{} ({})",
                    salida("sw_vers", &["-productVersion"]),
                    salida("sw_vers", &["-buildVersion"])
                ),
            ),
            ("Modelo".into(), salida("sysctl", &["-n", "hw.model"])),
            (
                "CPU".into(),
                salida("sysctl", &["-n", "machdep.cpu.brand_string"]),
            ),
            (
                "RAM".into(),
                salida("sysctl", &["-n", "hw.memsize"])
                    .parse::<u64>()
                    .map(|b| format!("{} GB", b / (1 << 30)))
                    .unwrap_or_else(|_| "?".into()),
            ),
            ("GPU".into(), if gpu.is_empty() { "?".into() } else { gpu }),
            ("Arquitectura".into(), std::env::consts::ARCH.into()),
        ]
    }
}
