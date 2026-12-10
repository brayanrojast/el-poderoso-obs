//! Deshacer y rehacer cambios en las escenas y capas.
//!
//! Solo guarda escenas (no destinos ni ajustes). Cambiar de escena activa no cuenta como paso.

use crate::proyecto::{Escena, Fuente, Proyecto};

const MAXIMO: usize = 100;

#[derive(Default)]
pub struct Historial {
    atras: Vec<Vec<Escena>>,
    adelante: Vec<Vec<Escena>>,
    actual: Option<Vec<Escena>>,
}

impl Historial {
    /// Llamar después de cada cambio: si las escenas cambiaron, el estado anterior queda para deshacer.
    pub fn registrar(&mut self, p: &Proyecto) {
        match &self.actual {
            Some(a) if *a == p.escenas => {}
            // Pasar de página en una presentación no es un paso para deshacer.
            Some(a) if sin_paginas(a) == sin_paginas(&p.escenas) => {
                self.actual = Some(p.escenas.clone());
            }
            Some(_) => {
                let anterior = self.actual.replace(p.escenas.clone()).unwrap();
                self.atras.push(anterior);
                if self.atras.len() > MAXIMO {
                    self.atras.remove(0);
                }
                self.adelante.clear();
            }
            None => self.actual = Some(p.escenas.clone()),
        }
    }

    pub fn puede_deshacer(&self) -> bool {
        !self.atras.is_empty()
    }

    pub fn puede_rehacer(&self) -> bool {
        !self.adelante.is_empty()
    }

    pub fn deshacer(&mut self, p: &mut Proyecto) -> bool {
        let Some(e) = self.atras.pop() else {
            return false;
        };
        self.adelante
            .push(std::mem::replace(&mut p.escenas, e.clone()));
        self.actual = Some(e);
        Self::sanear(p);
        true
    }

    pub fn rehacer(&mut self, p: &mut Proyecto) -> bool {
        let Some(e) = self.adelante.pop() else {
            return false;
        };
        self.atras
            .push(std::mem::replace(&mut p.escenas, e.clone()));
        self.actual = Some(e);
        Self::sanear(p);
        true
    }

    fn sanear(p: &mut Proyecto) {
        p.escena_activa = p.escena_activa.min(p.escenas.len().saturating_sub(1));
    }
}

fn sin_paginas(escenas: &[Escena]) -> Vec<Escena> {
    let mut e = escenas.to_vec();
    for c in e.iter_mut().flat_map(|e| e.capas.iter_mut()) {
        if let Fuente::Presentacion { pagina, .. } = &mut c.fuente {
            *pagina = 0;
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proyecto::{Fuente, Rect};

    fn capa(p: &mut Proyecto) -> u64 {
        p.agregar_capa(
            "t".into(),
            Fuente::Imagen { ruta: "a".into() },
            Rect::COMPLETO,
            Rect::COMPLETO,
        )
    }

    #[test]
    fn deshacer_y_rehacer() {
        let mut p = Proyecto::default();
        let mut h = Historial::default();
        h.registrar(&p);
        assert!(!h.puede_deshacer());
        let id = capa(&mut p);
        h.registrar(&p);
        p.quitar_capa(id);
        h.registrar(&p);
        assert!(h.deshacer(&mut p));
        assert_eq!(p.escena().capas.len(), 1);
        assert!(h.deshacer(&mut p));
        assert!(p.escena().capas.is_empty());
        assert!(!h.deshacer(&mut p));
        assert!(h.rehacer(&mut p));
        assert_eq!(p.escena().capas.len(), 1);
        // Un cambio nuevo borra lo que se podía rehacer.
        p.agregar_escena();
        h.registrar(&p);
        assert!(!h.puede_rehacer());
    }

    #[test]
    fn cambiar_de_escena_no_es_un_paso() {
        let mut p = Proyecto::default();
        let mut h = Historial::default();
        p.agregar_escena();
        h.registrar(&p);
        p.escena_activa = 0;
        h.registrar(&p);
        assert!(!h.puede_deshacer());
    }

    #[test]
    fn deshacer_borrar_escena_activa_no_se_sale_del_rango() {
        let mut p = Proyecto::default();
        let mut h = Historial::default();
        h.registrar(&p);
        p.agregar_escena();
        h.registrar(&p);
        assert_eq!(p.escena_activa, 1);
        h.deshacer(&mut p);
        assert_eq!(p.escena_activa, 0);
    }
}
