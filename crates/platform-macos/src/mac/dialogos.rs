//! Diálogos nativos (NSAlert). Se abren en la cola principal fuera de los callbacks de la interfaz,
//! y el resultado llega por un canal.

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSLayoutAttribute, NSPopUpButton, NSSecureTextField,
    NSStackView, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};
use std::sync::mpsc;

#[derive(Debug, Clone)]
pub struct Campo {
    pub etiqueta: String,
    pub valor: String,
    pub secreto: bool,
    pub ejemplo: String,
}

impl Campo {
    pub fn texto(etiqueta: &str, valor: &str, ejemplo: &str) -> Campo {
        Campo {
            etiqueta: etiqueta.into(),
            valor: valor.into(),
            secreto: false,
            ejemplo: ejemplo.into(),
        }
    }
    pub fn secreto(etiqueta: &str, valor: &str) -> Campo {
        Campo {
            etiqueta: etiqueta.into(),
            valor: valor.into(),
            secreto: true,
            ejemplo: String::new(),
        }
    }
}

fn rect(w: f64, h: f64) -> NSRect {
    NSRect {
        origin: NSPoint { x: 0.0, y: 0.0 },
        size: NSSize {
            width: w,
            height: h,
        },
    }
}

fn pila(vistas: &[Retained<NSView>], mtm: MainThreadMarker) -> Retained<NSStackView> {
    let arr = NSArray::from_retained_slice(vistas);
    let p = NSStackView::stackViewWithViews(&arr, mtm);
    p.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    p.setAlignment(NSLayoutAttribute::Leading);
    p.setSpacing(6.0);
    let alto: f64 = vistas.iter().map(|v| v.frame().size.height + 6.0).sum();
    p.setFrame(rect(340.0, alto.max(24.0)));
    p
}

fn alerta(titulo: &str, info: &str, boton: &str, mtm: MainThreadMarker) -> Retained<NSAlert> {
    let a = NSAlert::new(mtm);
    a.setMessageText(&NSString::from_str(titulo));
    a.setInformativeText(&NSString::from_str(info));
    a.addButtonWithTitle(&NSString::from_str(boton));
    a.addButtonWithTitle(&NSString::from_str("Cancelar"));
    a
}

/// Formulario con campos de texto. Devuelve los valores o None si se cancela.
pub fn pedir(
    titulo: &str,
    info: &str,
    campos: Vec<Campo>,
    boton: &str,
) -> mpsc::Receiver<Option<Vec<String>>> {
    let (tx, rx) = mpsc::channel();
    let (titulo, info, boton) = (titulo.to_string(), info.to_string(), boton.to_string());
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let a = alerta(&titulo, &info, &boton, mtm);
        let mut vistas: Vec<Retained<NSView>> = Vec::new();
        let mut entradas: Vec<Retained<NSTextField>> = Vec::new();
        for c in &campos {
            let et = NSTextField::labelWithString(&NSString::from_str(&c.etiqueta), mtm);
            vistas.push(Retained::into_super(Retained::into_super(et)));
            let f: Retained<NSTextField> = if c.secreto {
                Retained::into_super(NSSecureTextField::initWithFrame(
                    mtm.alloc(),
                    rect(340.0, 24.0),
                ))
            } else {
                NSTextField::initWithFrame(mtm.alloc(), rect(340.0, 24.0))
            };
            f.setStringValue(&NSString::from_str(&c.valor));
            if !c.ejemplo.is_empty() {
                f.setPlaceholderString(Some(&NSString::from_str(&c.ejemplo)));
            }
            vistas.push(Retained::into_super(Retained::into_super(f.clone())));
            entradas.push(f);
        }
        let p = pila(&vistas, mtm);
        a.setAccessoryView(Some(&p));
        a.layout();
        if let Some(primero) = entradas.first() {
            a.window().setInitialFirstResponder(Some(primero));
        }
        let r = a.runModal();
        let valores = (r == NSAlertFirstButtonReturn).then(|| {
            entradas
                .iter()
                .map(|e| e.stringValue().to_string())
                .collect()
        });
        let _ = tx.send(valores);
    });
    rx
}

/// Lista desplegable para elegir una opción.
pub fn elegir(
    titulo: &str,
    info: &str,
    opciones: Vec<String>,
    boton: &str,
) -> mpsc::Receiver<Option<usize>> {
    let (tx, rx) = mpsc::channel();
    let (titulo, info, boton) = (titulo.to_string(), info.to_string(), boton.to_string());
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let a = alerta(&titulo, &info, &boton, mtm);
        let menu = NSPopUpButton::initWithFrame_pullsDown(mtm.alloc(), rect(340.0, 28.0), false);
        for o in &opciones {
            menu.addItemWithTitle(&NSString::from_str(o));
        }
        a.setAccessoryView(Some(&menu));
        a.layout();
        let r = a.runModal();
        let idx = menu.indexOfSelectedItem();
        let _ = tx.send((r == NSAlertFirstButtonReturn && idx >= 0).then_some(idx as usize));
    });
    rx
}

/// Pregunta sí/no.
pub fn confirmar(titulo: &str, info: &str, boton: &str) -> mpsc::Receiver<bool> {
    let (tx, rx) = mpsc::channel();
    let (titulo, info, boton) = (titulo.to_string(), info.to_string(), boton.to_string());
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let a = alerta(&titulo, &info, &boton, mtm);
        let _ = tx.send(a.runModal() == NSAlertFirstButtonReturn);
    });
    rx
}
