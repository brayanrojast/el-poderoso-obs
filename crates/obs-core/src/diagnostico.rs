//! Texto que se copia con el botón "Copiar diagnóstico".

/// Datos del diagnóstico. La plataforma llena `sistema`.
#[derive(Debug, Clone, Default)]
pub struct Diagnostico {
    pub version: String,
    pub sistema: Vec<(String, String)>,
    pub actualizador: String,
    pub log: String,
}

/// Cuántas líneas del log se incluyen.
pub const LINEAS_LOG: usize = 200;

impl Diagnostico {
    pub fn a_texto(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("=== {} — diagnóstico ===\n", crate::NOMBRE_APP));
        s.push_str(&format!("Versión: {}\n", self.version));
        for (k, v) in &self.sistema {
            s.push_str(&format!("{k}: {v}\n"));
        }
        s.push_str(&format!("Actualizador: {}\n", self.actualizador));
        s.push_str(&format!("\n--- últimas {LINEAS_LOG} líneas del log ---\n"));
        s.push_str(&ultimas_lineas(&self.log, LINEAS_LOG));
        s
    }
}

/// Devuelve las últimas `n` líneas de `texto`.
pub fn ultimas_lineas(texto: &str, n: usize) -> String {
    let lineas: Vec<&str> = texto.lines().collect();
    let inicio = lineas.len().saturating_sub(n);
    let mut out = lineas[inicio..].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorta_log() {
        let log: String = (1..=300).map(|i| format!("l{i}\n")).collect();
        let r = ultimas_lineas(&log, 200);
        assert_eq!(r.lines().count(), 200);
        assert!(r.starts_with("l101\n"));
        assert!(r.ends_with("l300\n"));
    }

    #[test]
    fn log_corto_completo() {
        assert_eq!(ultimas_lineas("a\nb", 200), "a\nb\n");
        assert_eq!(ultimas_lineas("", 200), "");
    }

    #[test]
    fn texto_incluye_todo() {
        let d = Diagnostico {
            version: "0.0.5".into(),
            sistema: vec![("macOS".into(), "13.6".into())],
            actualizador: "al día".into(),
            log: "hola".into(),
        };
        let t = d.a_texto();
        assert!(t.contains("Versión: 0.0.5"));
        assert!(t.contains("macOS: 13.6"));
        assert!(t.contains("Actualizador: al día"));
        assert!(t.contains("hola"));
    }
}
