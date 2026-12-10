//! Encuesta del chat: «escribe 1 o 2». Cuenta un voto por persona (el último que mandó).

use std::collections::HashMap;

/// Votos de una encuesta en curso.
#[derive(Debug, Clone, Default)]
pub struct Conteo {
    votos: HashMap<String, usize>,
    pub abierta: bool,
}

/// Qué opción eligió un mensaje: «1», «#2», «3!», «opción 2» o el nombre exacto de la opción.
pub fn voto(texto: &str, opciones: &[String]) -> Option<usize> {
    let t = texto.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    let t = t
        .strip_prefix("opción")
        .or(t.strip_prefix("opcion"))
        .unwrap_or(&t);
    let t = t.trim().trim_start_matches('#');
    let digitos: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    let resto = t[digitos.len()..].trim();
    if !digitos.is_empty() && resto.chars().all(|c| !c.is_alphanumeric()) {
        let n: usize = digitos.parse().ok()?;
        return (1..=opciones.len()).contains(&n).then(|| n - 1);
    }
    opciones
        .iter()
        .position(|o| !o.trim().is_empty() && o.trim().to_lowercase() == t)
}

impl Conteo {
    pub fn nueva() -> Conteo {
        Conteo {
            votos: HashMap::new(),
            abierta: true,
        }
    }

    /// Registra el mensaje si es un voto. Devuelve true si cambió el conteo.
    pub fn registrar(&mut self, autor: &str, texto: &str, opciones: &[String]) -> bool {
        if !self.abierta {
            return false;
        }
        let Some(o) = voto(texto, opciones) else {
            return false;
        };
        self.votos.insert(autor.to_string(), o) != Some(o)
    }

    /// Votos por opción.
    pub fn totales(&self, n: usize) -> Vec<u32> {
        let mut v = vec![0u32; n];
        for o in self.votos.values() {
            if let Some(x) = v.get_mut(*o) {
                *x += 1;
            }
        }
        v
    }

    pub fn reiniciar(&mut self) {
        self.votos.clear();
    }
}

/// Opciones escritas por el usuario: separadas por `|` o por líneas. Máximo 6.
pub fn opciones(texto: &str) -> Vec<String> {
    texto
        .split(['|', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(6)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op() -> Vec<String> {
        vec!["Sí".into(), "No".into(), "No sé".into()]
    }

    #[test]
    fn reconoce_votos() {
        assert_eq!(voto("1", &op()), Some(0));
        assert_eq!(voto(" #2 ", &op()), Some(1));
        assert_eq!(voto("3!!", &op()), Some(2));
        assert_eq!(voto("opción 2", &op()), Some(1));
        assert_eq!(voto("NO", &op()), Some(1));
        assert_eq!(voto("no sé", &op()), Some(2));
        assert_eq!(voto("4", &op()), None);
        assert_eq!(voto("0", &op()), None);
        assert_eq!(voto("1 es lo mejor", &op()), None);
        assert_eq!(voto("2024", &op()), None);
        assert_eq!(voto("hola", &op()), None);
    }

    #[test]
    fn un_voto_por_persona() {
        let mut c = Conteo::nueva();
        assert!(c.registrar("ana", "1", &op()));
        assert!(!c.registrar("ana", "1", &op()));
        assert!(c.registrar("ana", "2", &op()));
        assert!(c.registrar("luis", "2", &op()));
        assert!(!c.registrar("eva", "hola", &op()));
        assert_eq!(c.totales(3), vec![0, 2, 0]);
        c.abierta = false;
        assert!(!c.registrar("eva", "1", &op()));
        c.reiniciar();
        assert_eq!(c.totales(3), vec![0, 0, 0]);
    }

    #[test]
    fn lee_opciones() {
        assert_eq!(
            opciones(" Sí | No |  | Tal vez "),
            vec!["Sí", "No", "Tal vez"]
        );
        assert_eq!(opciones("a|b|c|d|e|f|g").len(), 6);
    }
}
