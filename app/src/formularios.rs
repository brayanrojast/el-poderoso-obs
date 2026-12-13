//! Formularios dentro de la app (iguales en macOS y Windows). Se piden como antes los diálogos
//! del sistema: `pedir`, `elegir` y `confirmar` devuelven un canal con la respuesta; el estudio
//! los muestra de a uno, encima de todo.
//!
//! Los valores vuelven como texto, igual que antes: un color es "#RRGGBB", una lista se une con
//! " | ", un interruptor es "1" o "0" y unas opciones devuelven el texto elegido.

use crate::entrada::Entrada;
use gpui::{actions, App, AppContext, Context, Entity, FocusHandle, KeyBinding, Subscription};
use std::collections::VecDeque;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

actions!(formulario, [Aceptar, Cancelar, Siguiente, Anterior]);

/// Enter acepta, Esc cancela, Tab pasa al campo siguiente.
pub fn atajos(cx: &mut App) {
    let c = Some("Formulario");
    cx.bind_keys([
        KeyBinding::new("enter", Aceptar, c),
        KeyBinding::new("escape", Cancelar, c),
        KeyBinding::new("tab", Siguiente, c),
        KeyBinding::new("shift-tab", Anterior, c),
    ]);
}

/// Colores que se ofrecen para elegir con un toque.
pub const MUESTRAS: &[u32] = &[
    0xC8102E, 0xE8A23A, 0xFFD23F, 0x2E9E5B, 0x0A3D91, 0x1E88E5, 0x7066F5, 0x111418, 0xFFFFFF,
];

#[derive(Clone, Debug)]
pub enum Tipo {
    Texto,
    /// Clave: se tapa (con botón para verla).
    Secreto,
    /// "#RRGGBB" con muestras.
    Color,
    /// Botones de opción; vuelve el texto elegido.
    Opciones(Vec<String>),
    /// Número con − y +.
    Numero {
        min: i64,
        max: i64,
        paso: i64,
    },
    /// "1" o "0".
    Interruptor,
    /// Varias filas de texto (de `min` a `max`), unidas con " | ".
    Lista {
        min: usize,
        max: usize,
    },
    /// Botón que prueba la conexión del servidor del campo `url` (índice).
    ProbarRtmp {
        url: usize,
    },
}

#[derive(Clone, Debug)]
pub struct Campo {
    pub etiqueta: String,
    pub valor: String,
    pub ejemplo: String,
    pub tipo: Tipo,
    /// Texto de ayuda debajo del campo.
    pub ayuda: String,
    /// Al elegir la opción i: pone `valores[i]` en el campo `campo` (para Opciones).
    pub rellena: Vec<(usize, Vec<String>)>,
}

impl Campo {
    fn nuevo(etiqueta: &str, valor: &str, ejemplo: &str, tipo: Tipo) -> Campo {
        Campo {
            etiqueta: etiqueta.into(),
            valor: valor.into(),
            ejemplo: ejemplo.into(),
            tipo,
            ayuda: String::new(),
            rellena: vec![],
        }
    }
    pub fn texto(etiqueta: &str, valor: &str, ejemplo: &str) -> Campo {
        Campo::nuevo(etiqueta, valor, ejemplo, Tipo::Texto)
    }
    pub fn secreto(etiqueta: &str, valor: &str) -> Campo {
        Campo::nuevo(etiqueta, valor, "", Tipo::Secreto)
    }
    pub fn color(etiqueta: &str, valor: &str) -> Campo {
        Campo::nuevo(etiqueta, valor, "#RRGGBB", Tipo::Color)
    }
    pub fn opciones(etiqueta: &str, opciones: &[&str], valor: &str) -> Campo {
        Campo::nuevo(
            etiqueta,
            valor,
            "",
            Tipo::Opciones(opciones.iter().map(|s| s.to_string()).collect()),
        )
    }
    pub fn numero(etiqueta: &str, valor: i64, min: i64, max: i64, paso: i64) -> Campo {
        Campo::nuevo(
            etiqueta,
            &valor.to_string(),
            "",
            Tipo::Numero { min, max, paso },
        )
    }
    pub fn interruptor(etiqueta: &str, valor: bool) -> Campo {
        Campo::nuevo(
            etiqueta,
            if valor { "1" } else { "0" },
            "",
            Tipo::Interruptor,
        )
    }
    /// `valor`: filas separadas por "|".
    pub fn lista(etiqueta: &str, valor: &str, ejemplo: &str, min: usize, max: usize) -> Campo {
        Campo::nuevo(etiqueta, valor, ejemplo, Tipo::Lista { min, max })
    }
    pub fn probar_rtmp(url: usize) -> Campo {
        Campo::nuevo("", "", "", Tipo::ProbarRtmp { url })
    }
    pub fn ayuda(mut self, texto: &str) -> Campo {
        self.ayuda = texto.into();
        self
    }
    pub fn rellena(mut self, campo: usize, valores: Vec<String>) -> Campo {
        self.rellena.push((campo, valores));
        self
    }
}

pub enum Clase {
    Formulario(Vec<Campo>),
    Elegir(Vec<String>),
    Confirmar,
}

enum Respuesta {
    Valores(Sender<Option<Vec<String>>>),
    Indice(Sender<Option<usize>>),
    Si(Sender<bool>),
}

pub struct Pedido {
    pub titulo: String,
    pub info: String,
    pub boton: String,
    pub clase: Clase,
    respuesta: Respuesta,
}

static COLA: Mutex<VecDeque<Pedido>> = Mutex::new(VecDeque::new());

fn encolar(p: Pedido) {
    if let Ok(mut c) = COLA.lock() {
        c.push_back(p);
    }
}

/// Formulario con campos. Devuelve los valores o None si se cancela.
pub fn pedir(
    titulo: &str,
    info: &str,
    campos: Vec<Campo>,
    boton: &str,
) -> mpsc::Receiver<Option<Vec<String>>> {
    let (tx, rx) = mpsc::channel();
    encolar(Pedido {
        titulo: titulo.into(),
        info: info.into(),
        boton: boton.into(),
        clase: Clase::Formulario(campos),
        respuesta: Respuesta::Valores(tx),
    });
    rx
}

/// Lista para elegir una opción.
pub fn elegir(
    titulo: &str,
    info: &str,
    opciones: Vec<String>,
    boton: &str,
) -> mpsc::Receiver<Option<usize>> {
    let (tx, rx) = mpsc::channel();
    encolar(Pedido {
        titulo: titulo.into(),
        info: info.into(),
        boton: boton.into(),
        clase: Clase::Elegir(opciones),
        respuesta: Respuesta::Indice(tx),
    });
    rx
}

/// Pregunta sí/no.
pub fn confirmar(titulo: &str, info: &str, boton: &str) -> mpsc::Receiver<bool> {
    let (tx, rx) = mpsc::channel();
    encolar(Pedido {
        titulo: titulo.into(),
        info: info.into(),
        boton: boton.into(),
        clase: Clase::Confirmar,
        respuesta: Respuesta::Si(tx),
    });
    rx
}

/// Estado de cada campo en pantalla.
pub enum Control {
    Texto(Entity<Entrada>),
    Opciones(usize),
    Interruptor(bool),
    Lista(Vec<Entity<Entrada>>),
    /// Resultado de la prueba (None = sin probar; "…" = probando).
    Prueba(Arc<Mutex<Option<String>>>),
}

/// El formulario que se está mostrando.
pub struct Activo {
    pub pedido: Pedido,
    pub controles: Vec<Control>,
    /// Opción elegida (para Elegir).
    pub elegida: usize,
    pub foco: FocusHandle,
    /// Falta darle el foco al primer campo (se hace al dibujar).
    pub enfocar: bool,
    pub error: Option<String>,
    _subs: Vec<Subscription>,
}

/// Abre el siguiente pedido, si hay. `T` es la vista que redibuja al escribir (el estudio).
pub fn siguiente<T: 'static>(cx: &mut Context<T>) -> Option<Activo> {
    let pedido = COLA.lock().ok()?.pop_front()?;
    let mut subs = Vec::new();
    let mut nueva = |cx: &mut Context<T>, valor: &str, ejemplo: &str, secreto: bool| {
        let e = cx.new(|cx| Entrada::nueva(cx, valor, ejemplo, secreto));
        subs.push(cx.observe(&e, |_, _, cx| cx.notify()));
        e
    };
    let mut controles = Vec::new();
    if let Clase::Formulario(campos) = &pedido.clase {
        for c in campos {
            controles.push(match &c.tipo {
                Tipo::Texto | Tipo::Color | Tipo::Numero { .. } => {
                    Control::Texto(nueva(cx, &c.valor, &c.ejemplo, false))
                }
                Tipo::Secreto => Control::Texto(nueva(cx, &c.valor, &c.ejemplo, true)),
                Tipo::Opciones(ops) => {
                    Control::Opciones(ops.iter().position(|o| *o == c.valor).unwrap_or(0))
                }
                Tipo::Interruptor => Control::Interruptor(c.valor == "1"),
                Tipo::Lista { min, max } => {
                    let mut filas: Vec<String> = c
                        .valor
                        .split('|')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .take(*max)
                        .collect();
                    while filas.len() < (*min).max(1) {
                        filas.push(String::new());
                    }
                    Control::Lista(
                        filas
                            .iter()
                            .map(|f| nueva(cx, f, &c.ejemplo, false))
                            .collect(),
                    )
                }
                Tipo::ProbarRtmp { .. } => Control::Prueba(Arc::new(Mutex::new(None))),
            });
        }
    }
    Some(Activo {
        pedido,
        controles,
        elegida: 0,
        foco: cx.focus_handle(),
        enfocar: true,
        error: None,
        _subs: subs,
    })
}

impl Activo {
    /// Campos de texto en orden (para Tab y para el foco inicial).
    pub fn entradas(&self) -> Vec<Entity<Entrada>> {
        let mut v = Vec::new();
        for c in &self.controles {
            match c {
                Control::Texto(e) => v.push(e.clone()),
                Control::Lista(filas) => v.extend(filas.iter().cloned()),
                _ => {}
            }
        }
        v
    }

    pub fn campos(&self) -> &[Campo] {
        match &self.pedido.clase {
            Clase::Formulario(c) => c,
            _ => &[],
        }
    }

    /// Valor actual de un campo como texto.
    pub fn valor<T>(&self, i: usize, cx: &Context<T>) -> String {
        let campo = &self.campos()[i];
        match (&self.controles[i], &campo.tipo) {
            (Control::Texto(e), _) => e.read(cx).contenido().to_string(),
            (Control::Opciones(k), Tipo::Opciones(ops)) => ops.get(*k).cloned().unwrap_or_default(),
            (Control::Interruptor(b), _) => (if *b { "1" } else { "0" }).to_string(),
            (Control::Lista(filas), _) => filas
                .iter()
                .map(|e| e.read(cx).contenido().trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" | "),
            _ => String::new(),
        }
    }

    /// Revisa los valores; devuelve un error para mostrar si algo no sirve.
    fn revisar<T>(&self, cx: &Context<T>) -> Result<Vec<String>, String> {
        let mut v = Vec::new();
        for (i, c) in self.campos().iter().enumerate() {
            let x = self.valor(i, cx);
            match &c.tipo {
                Tipo::Color if !x.trim().is_empty() && leer_color(&x).is_none() => {
                    return Err(format!("{}: usa el formato #RRGGBB", c.etiqueta));
                }
                Tipo::Numero { min, max, .. } => match x.trim().parse::<i64>() {
                    Ok(n) if n >= *min && n <= *max => {}
                    _ => {
                        return Err(format!(
                            "{}: escribe un número entre {min} y {max}",
                            c.etiqueta
                        ))
                    }
                },
                Tipo::Lista { min, .. } => {
                    let n = x.split(" | ").filter(|s| !s.is_empty()).count();
                    if n < *min {
                        return Err(format!("{}: hacen falta al menos {min}", c.etiqueta));
                    }
                }
                _ => {}
            }
            v.push(x);
        }
        Ok(v)
    }

    /// Responde y cierra. Devuelve false si hay un error (queda abierto mostrándolo).
    pub fn aceptar<T>(&mut self, cx: &Context<T>) -> bool {
        match &self.pedido.respuesta {
            Respuesta::Valores(tx) => match self.revisar(cx) {
                Ok(v) => {
                    let _ = tx.send(Some(v));
                    true
                }
                Err(e) => {
                    self.error = Some(e);
                    false
                }
            },
            Respuesta::Indice(tx) => {
                let _ = tx.send(Some(self.elegida));
                true
            }
            Respuesta::Si(tx) => {
                let _ = tx.send(true);
                true
            }
        }
    }

    pub fn cancelar(&self) {
        match &self.pedido.respuesta {
            Respuesta::Valores(tx) => {
                let _ = tx.send(None);
            }
            Respuesta::Indice(tx) => {
                let _ = tx.send(None);
            }
            Respuesta::Si(tx) => {
                let _ = tx.send(false);
            }
        }
    }

    /// Elige la opción `k` del campo `i` y rellena los campos que dependen de ella.
    pub fn elegir_opcion<T>(&mut self, i: usize, k: usize, cx: &mut Context<T>) {
        if let Some(Control::Opciones(sel)) = self.controles.get_mut(i) {
            *sel = k;
        }
        let rellena = self.campos()[i].rellena.clone();
        for (campo, valores) in rellena {
            let Some(v) = valores.get(k) else { continue };
            // Para otras opciones: la posición del valor entre las suyas.
            let posicion = match self.campos().get(campo).map(|c| &c.tipo) {
                Some(Tipo::Opciones(ops)) => ops.iter().position(|o| o == v),
                _ => None,
            };
            match self.controles.get_mut(campo) {
                Some(Control::Texto(e)) => {
                    let v = v.clone();
                    e.update(cx, |e, cx| e.poner(&v, cx));
                }
                Some(Control::Opciones(sel)) => {
                    if let Some(p) = posicion {
                        *sel = p;
                    }
                }
                Some(Control::Interruptor(b)) => *b = v == "1",
                _ => {}
            }
        }
    }

    /// Suma `delta` pasos a un campo numérico.
    pub fn sumar<T>(&mut self, i: usize, delta: i64, cx: &mut Context<T>) {
        let Some(Tipo::Numero { min, max, paso }) = self.campos().get(i).map(|c| c.tipo.clone())
        else {
            return;
        };
        if let Some(Control::Texto(e)) = self.controles.get(i) {
            let actual = e.read(cx).contenido().trim().parse::<i64>().unwrap_or(min);
            let n = (actual + delta * paso).clamp(min, max).to_string();
            e.update(cx, |e, cx| e.poner(&n, cx));
        }
    }

    /// Agrega o quita una fila de una lista.
    pub fn fila_lista<T: 'static>(&mut self, i: usize, agregar: bool, cx: &mut Context<T>) {
        let Some(Tipo::Lista { min, max }) = self.campos().get(i).map(|c| c.tipo.clone()) else {
            return;
        };
        let ejemplo = self.campos()[i].ejemplo.clone();
        if let Some(Control::Lista(filas)) = self.controles.get_mut(i) {
            if agregar && filas.len() < max {
                let e = cx.new(|cx| Entrada::nueva(cx, "", &ejemplo, false));
                self._subs.push(cx.observe(&e, |_, _, cx| cx.notify()));
                filas.push(e);
            } else if !agregar && filas.len() > min.max(1) {
                filas.pop();
            }
        }
    }

    /// Prueba la conexión al servidor RTMP escrito en el campo `url` (en segundo plano).
    pub fn probar<T>(&self, i: usize, cx: &Context<T>) {
        let Some(Tipo::ProbarRtmp { url }) = self.campos().get(i).map(|c| c.tipo.clone()) else {
            return;
        };
        let Some(Control::Prueba(r)) = self.controles.get(i) else {
            return;
        };
        let u = self.valor(url, cx);
        let r = r.clone();
        if let Ok(mut g) = r.lock() {
            *g = Some("Probando…".into());
        }
        std::thread::spawn(move || {
            let texto = match obs_core::prueba::probar_destino(&u) {
                Ok(p) => {
                    let v = obs_core::prueba::evaluar_ping(&p.ping);
                    format!(
                        "✓ El servidor responde ({:.0} ms para conectar). Ping {}",
                        p.conexion_ms, v.mensaje
                    )
                }
                Err(e) => format!("✗ No se pudo conectar: {e}"),
            };
            if let Ok(mut g) = r.lock() {
                *g = Some(texto);
            }
        });
    }
}

/// "#RRGGBB" (o sin #) a número.
pub fn leer_color(s: &str) -> Option<u32> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}
