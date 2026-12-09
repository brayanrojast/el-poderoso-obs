//! Ventana principal (etapa 0): nombre, versión, estado del actualizador y "Copiar diagnóstico".

use crate::updater::{Actualizador, Estado};
use gpui::{div, prelude::*, px, rgb, ClipboardItem, Context, FontWeight, SharedString, Window};
use std::sync::Arc;
use std::time::Duration;

const FONDO: u32 = 0x16161a;
const TEXTO: u32 = 0xf2f2f2;
const TENUE: u32 = 0x8a8a94;
const ACENTO: u32 = 0x7c5cff;

pub struct VentanaPrincipal {
    actualizador: Arc<Actualizador>,
    estado: Estado,
    copiado: bool,
}

impl VentanaPrincipal {
    pub fn new(actualizador: Arc<Actualizador>, cx: &mut Context<Self>) -> Self {
        // Refresca el estado del actualizador cada segundo.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let seguir = this.update(cx, |v, cx| {
                let nuevo = v.actualizador.estado();
                if format!("{nuevo:?}") != format!("{:?}", v.estado) {
                    v.estado = nuevo;
                    cx.notify();
                }
            });
            if seguir.is_err() {
                break;
            }
        })
        .detach();
        let estado = actualizador.estado();
        VentanaPrincipal {
            actualizador,
            estado,
            copiado: false,
        }
    }

    fn boton(
        id: &'static str,
        texto: impl Into<SharedString>,
        color: u32,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .px_4()
            .py_2()
            .rounded_md()
            .bg(rgb(color))
            .text_color(rgb(0xffffff))
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .child(texto.into())
    }
}

impl Render for VentanaPrincipal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let version = self.actualizador.version_actual().to_string();

        let aviso =
            match &self.estado {
                Estado::Lista(v) => Some(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(0x24242c))
                        .child(format!("Versión {v} lista"))
                        .child(Self::boton("reiniciar", "Reiniciar", ACENTO).on_click(
                            cx.listener(|v, _, _, _| v.actualizador.reiniciar_y_aplicar()),
                        )),
                ),
                _ => None,
            };

        let texto_copiar = if self.copiado {
            "¡Copiado!"
        } else {
            "Copiar diagnóstico"
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_4()
            .bg(rgb(FONDO))
            .text_color(rgb(TEXTO))
            .child(
                div()
                    .text_3xl()
                    .font_weight(FontWeight::BOLD)
                    .child(obs_core::NOMBRE_APP),
            )
            .child(
                div()
                    .text_color(rgb(ACENTO))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Etapa 0 lista ✓"),
            )
            .child(
                div()
                    .text_color(rgb(TENUE))
                    .child(format!("Versión {version}")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(TENUE))
                    .child(format!("Actualizaciones: {}", self.estado.describir())),
            )
            .children(aviso)
            .child(
                Self::boton("copiar", texto_copiar, 0x33333d)
                    .mt(px(8.))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let texto = crate::diagnostico::generar(
                            v.actualizador.version_actual(),
                            &v.estado.describir(),
                        );
                        cx.write_to_clipboard(ClipboardItem::new_string(texto));
                        log::info!("Diagnóstico copiado");
                        v.copiado = true;
                        cx.notify();
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_secs(2)).await;
                            let _ = this.update(cx, |v, cx| {
                                v.copiado = false;
                                cx.notify();
                            });
                        })
                        .detach();
                    })),
            )
    }
}
