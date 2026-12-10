//! Tablero de resultados (noche de elecciones): candidatos con su barra y porcentaje.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fila {
    pub nombre: String,
    pub valor: f64,
    /// 0xRRGGBB
    pub color: u32,
}

/// Número escrito a mano: «1.234.567», «45,3 %», «45.3», «12 345».
pub fn leer_numero(s: &str) -> Option<f64> {
    let t: String = s
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    if t.is_empty() {
        return None;
    }
    let puntos = t.matches('.').count();
    let comas = t.matches(',').count();
    let normal = match (puntos, comas) {
        (0, 0) => t,
        // «45,3» o «1,234,567»
        (0, 1) if t.split(',').nth(1).map(|d| d.len() != 3).unwrap_or(true) => t.replace(',', "."),
        (0, _) => t.replace(',', ""),
        // «45.3» o «1.234.567»
        (1, 0) if t.split('.').nth(1).map(|d| d.len() != 3).unwrap_or(true) => t,
        (_, 0) => t.replace('.', ""),
        // Las dos: la última es el decimal.
        _ => {
            let ult_p = t.rfind('.').unwrap_or(0);
            let ult_c = t.rfind(',').unwrap_or(0);
            if ult_c > ult_p {
                t.replace('.', "").replace(',', ".")
            } else {
                t.replace(',', "")
            }
        }
    };
    normal.parse().ok()
}

/// Lee «Nombre | valor | #color». El color es opcional (se usa `defecto`).
pub fn leer_fila(s: &str, defecto: u32) -> Option<(Fila, bool)> {
    let partes: Vec<&str> = s.split('|').map(|p| p.trim()).collect();
    let nombre = partes.first()?.to_string();
    if nombre.is_empty() {
        return None;
    }
    let crudo = partes.get(1).copied().unwrap_or("");
    let valor = leer_numero(crudo).unwrap_or(0.0);
    let color = partes
        .get(2)
        .and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
        .filter(|_| {
            partes
                .get(2)
                .map(|c| c.trim_start_matches('#').len() == 6)
                .unwrap_or(false)
        })
        .unwrap_or(defecto);
    Some((
        Fila {
            nombre,
            valor,
            color,
        },
        crudo.contains('%'),
    ))
}

/// Porcentaje de cada fila: si ya vienen en %, tal cual; si son votos, su parte del total.
pub fn porcentajes(filas: &[Fila], en_porcentaje: bool) -> Vec<f64> {
    if en_porcentaje {
        return filas.iter().map(|f| f.valor).collect();
    }
    let total: f64 = filas.iter().map(|f| f.valor).sum();
    filas
        .iter()
        .map(|f| {
            if total > 0.0 {
                f.valor * 100.0 / total
            } else {
                0.0
            }
        })
        .collect()
}

/// «1234567» → «1.234.567».
pub fn miles(v: f64) -> String {
    let n = v.round().max(0.0) as u64;
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            o.push('.');
        }
        o.push(c);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeros() {
        assert_eq!(leer_numero("1.234.567"), Some(1234567.0));
        assert_eq!(leer_numero("1,234,567"), Some(1234567.0));
        assert_eq!(leer_numero("45,3 %"), Some(45.3));
        assert_eq!(leer_numero("45.3%"), Some(45.3));
        assert_eq!(leer_numero("12.345,6"), Some(12345.6));
        assert_eq!(leer_numero("250"), Some(250.0));
        assert_eq!(leer_numero("abc"), None);
    }

    #[test]
    fn filas() {
        let (f, pct) = leer_fila("Ana Pérez | 45,3 % | #C8102E", 0).unwrap();
        assert_eq!(f.nombre, "Ana Pérez");
        assert_eq!(f.valor, 45.3);
        assert_eq!(f.color, 0xC8102E);
        assert!(pct);
        let (g, pct) = leer_fila("Luis | 1.000", 0x123456).unwrap();
        assert_eq!((g.valor, g.color, pct), (1000.0, 0x123456, false));
        assert!(leer_fila("  | 3", 0).is_none());
    }

    #[test]
    fn porcentajes_de_votos() {
        let f = |v| Fila {
            nombre: "x".into(),
            valor: v,
            color: 0,
        };
        assert_eq!(porcentajes(&[f(300.0), f(100.0)], false), vec![75.0, 25.0]);
        assert_eq!(porcentajes(&[f(40.0)], true), vec![40.0]);
        assert_eq!(miles(1234567.0), "1.234.567");
        assert_eq!(miles(999.0), "999");
    }
}
