//! Cómo se dibuja el estudio. Toda la lógica está en ui.rs.

use crate::tema::{self, Tema};
use crate::ui::{self, Estudio};
use crate::updater::Estado as EstadoUpd;
use gpui::{
    canvas, div, prelude::*, px, AnyElement, CursorStyle, Div, FontWeight, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, SharedString, Stateful, Window,
};
use obs_core::proyecto::Lienzo;
use obs_core::publisher::EstadoDestino;
use std::sync::atomic::Ordering;

impl Render for Estudio {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tema::de(self.proyecto.ajustes.tema);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.fondo)
            .text_color(t.texto)
            .text_sm()
            .child(self.barra_superior(&t, cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_row()
                    .gap_3()
                    .p_3()
                    .child(self.columna_izquierda(&t, cx))
                    .child(self.centro(&t, cx))
                    .child(self.columna_derecha(&t, cx)),
            )
            .when_some(self.aviso.as_ref().map(|a| a.0.clone()), |d, texto| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(18.))
                        .left(px(0.))
                        .right(px(0.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .px_4()
                                .py_2()
                                .rounded_lg()
                                .bg(t.panel2)
                                .border_1()
                                .border_color(t.borde)
                                .shadow_lg()
                                .child(texto),
                        ),
                )
            })
    }
}

// ---------- Piezas reutilizables ----------

fn panel(t: &Tema) -> Div {
    div()
        .flex()
        .flex_col()
        .bg(t.panel)
        .border_1()
        .border_color(t.borde)
        .rounded_lg()
        .overflow_hidden()
}

fn titulo(t: &Tema, texto: &'static str) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_3()
        .pt_3()
        .pb_2()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(t.tenue)
                .child(texto),
        )
}

fn boton(t: &Tema, id: impl Into<SharedString>, texto: impl Into<SharedString>) -> Stateful<Div> {
    let id: SharedString = id.into();
    let (hover, borde) = (t.panel2, t.borde);
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(borde)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(texto.into())
}

fn chico(t: &Tema, id: impl Into<SharedString>, texto: impl Into<SharedString>) -> Stateful<Div> {
    let id: SharedString = id.into();
    let hover = t.borde;
    div()
        .id(id)
        .w(px(22.))
        .h(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .text_xs()
        .text_color(t.tenue)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(texto.into())
}

fn punto(color: gpui::Rgba) -> Div {
    div().w(px(8.)).h(px(8.)).rounded_full().bg(color)
}

impl Estudio {
    // ---------- Barra superior ----------

    fn barra_superior(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let vivo = self.inicio_vivo.map(|i| ui::duracion(i.elapsed()));
        let al_aire = self.alguno_en_vivo();
        let rec = self.inicio_grabacion.map(|i| ui::duracion(i.elapsed()));
        let (fps, ms, perdidos) = self
            .motor
            .as_ref()
            .map(|m| {
                (
                    m.estado.fps_real.load(Ordering::Relaxed),
                    m.estado.ms_frame.load(Ordering::Relaxed),
                    m.estado.frames_perdidos.load(Ordering::Relaxed),
                )
            })
            .unwrap_or((0, 0, 0));
        let lista = match &self.estado_upd {
            EstadoUpd::Lista(v) => Some(v.clone()),
            _ => None,
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_4()
            .h(px(52.))
            .border_b_1()
            .border_color(t.borde)
            .bg(t.panel)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(12.)).h(px(12.)).rounded_full().bg(t.acento))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .child("El poderoso OBS"),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(t.tenue)
                    .child(format!("v{}", self.actualizador.version_actual())),
            )
            .child(div().flex_1())
            .when_some(vivo, |d, v| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(if al_aire { t.vivo } else { t.aviso })
                        .text_color(gpui::rgb(0xFFFFFF))
                        .font_weight(FontWeight::BOLD)
                        .text_xs()
                        .child(if al_aire {
                            format!("EN VIVO  {v}")
                        } else {
                            "CONECTANDO…".to_string()
                        }),
                )
            })
            .when_some(rec, |d, v| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .child(punto(t.vivo))
                        .child(format!("REC  {v}")),
                )
            })
            .child(
                div()
                    .text_xs()
                    .text_color(if perdidos > 0 && fps + 2 < self.proyecto.ajustes.fps {
                        t.aviso
                    } else {
                        t.tenue
                    })
                    .child(format!("{fps} fps · {ms} ms")),
            )
            .when_some(lista, |d, v| {
                d.child(
                    boton(t, "reiniciar", format!("Versión {v} lista — Reiniciar"))
                        .bg(t.acento)
                        .text_color(t.sobre_acento)
                        .border_color(t.acento)
                        .on_click(
                            cx.listener(|this, _, _, _| this.actualizador.reiniciar_y_aplicar()),
                        ),
                )
            })
            .child(
                boton(
                    t,
                    "tema",
                    match self.proyecto.ajustes.tema {
                        obs_core::proyecto::Tema::Oscuro => "☾ Oscuro",
                        obs_core::proyecto::Tema::Crema => "☀ Crema",
                    },
                )
                .text_xs()
                .on_click(cx.listener(|this, _, _, cx| this.alternar_tema(cx))),
            )
            .child(
                boton(t, "diag", "Copiar diagnóstico")
                    .text_xs()
                    .on_click(cx.listener(|this, _, _, cx| this.copiar_diagnostico(cx))),
            )
    }

    // ---------- Escenas y fuentes ----------

    fn columna_izquierda(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let activa = self.proyecto.escena_activa;
        let escenas: Vec<AnyElement> =
            self.proyecto
                .escenas
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let sel = i == activa;
                    let hover = t.panel2;
                    div()
                        .id(("escena", i))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .mx_2()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .when(sel, |d| d.bg(t.acento).text_color(t.sobre_acento))
                        .when(!sel, |d| d.hover(move |s| s.bg(hover)))
                        .child(div().flex_1().truncate().child(e.nombre.clone()))
                        .when(sel, |d| {
                            d.child(
                                chico(t, format!("ren-esc-{i}"), "✎")
                                    .text_color(t.sobre_acento)
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        this.pedir_renombrar_escena(i)
                                    })),
                            )
                            .child(
                                chico(t, format!("del-esc-{i}"), "✕")
                                    .text_color(t.sobre_acento)
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        this.pedir_borrar_escena(i)
                                    })),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.proyecto.escena_activa != i {
                                this.proyecto.escena_activa = i;
                                this.seleccion = None;
                                this.cambio(cx);
                            }
                        }))
                        .into_any_element()
                })
                .collect();

        let capas: Vec<AnyElement> = self
            .proyecto
            .escena()
            .capas
            .iter()
            .rev()
            .map(|c| {
                let id = c.id;
                let sel = self.seleccion == Some(id);
                let error = self
                    .motor
                    .as_ref()
                    .and_then(|m| m.info_fuente(&c.fuente).error);
                let es_texto = matches!(c.fuente, obs_core::proyecto::Fuente::Texto { .. });
                let hover = t.panel2;
                div()
                    .id(("capa", id as usize))
                    .flex()
                    .flex_col()
                    .mx_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if sel { t.acento } else { t.panel })
                    .when(sel, |d| d.bg(t.panel2))
                    .when(!sel, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.seleccion = Some(id);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(18.)).text_center().child(c.fuente.icono()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .when(!c.visible, |d| d.text_color(t.tenue))
                                    .child(c.nombre.clone()),
                            )
                            .child(
                                chico(t, format!("vis-{id}"), if c.visible { "◉" } else { "○" })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(c) = this.proyecto.capa_mut(id) {
                                            c.visible = !c.visible;
                                        }
                                        this.cambio(cx);
                                    })),
                            ),
                    )
                    .when(sel, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_row()
                                .gap_1()
                                .pt_1()
                                .child(chico(t, format!("up-{id}"), "↑").on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.proyecto.mover_capa(id, 1);
                                        this.cambio(cx);
                                    },
                                )))
                                .child(chico(t, format!("down-{id}"), "↓").on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.proyecto.mover_capa(id, -1);
                                        this.cambio(cx);
                                    },
                                )))
                                .child(chico(t, format!("ren-{id}"), "✎").on_click(
                                    cx.listener(move |this, _, _, _| this.pedir_renombrar_capa(id)),
                                ))
                                .when(es_texto, |d| {
                                    d.child(chico(t, format!("edit-{id}"), "Aa").on_click(
                                        cx.listener(move |this, _, _, _| {
                                            this.pedir_texto(Some(id))
                                        }),
                                    ))
                                })
                                .child(div().flex_1())
                                .child(
                                    chico(t, format!("del-{id}"), "✕")
                                        .text_color(t.vivo)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.proyecto.quitar_capa(id);
                                            this.seleccion = None;
                                            this.cambio(cx);
                                        })),
                                ),
                        )
                    })
                    .when_some(error, |d, e| {
                        d.child(div().text_xs().text_color(t.vivo).child(format!("⚠ {e}")))
                    })
                    .into_any_element()
            })
            .collect();

        let agregar =
            |id: &'static str, texto: &'static str| boton(t, id, texto).text_xs().flex_1();

        div()
            .w(px(250.))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                panel(t)
                    .max_h(px(220.))
                    .child(
                        titulo(t, "ESCENAS").child(chico(t, "add-esc", "+").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.proyecto.agregar_escena();
                                this.seleccion = None;
                                this.cambio(cx);
                            },
                        ))),
                    )
                    .child(
                        div()
                            .id("lista-escenas")
                            .flex()
                            .flex_col()
                            .gap_1()
                            .pb_2()
                            .overflow_y_scroll()
                            .children(escenas),
                    ),
            )
            .child(
                panel(t)
                    .flex_1()
                    .min_h(px(0.))
                    .child(titulo(t, "FUENTES"))
                    .child(
                        div()
                            .id("lista-capas")
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .overflow_y_scroll()
                            .when(capas.is_empty(), |d| {
                                d.child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .text_xs()
                                        .text_color(t.tenue)
                                        .child("Agrega una pantalla, cámara, imagen o texto."),
                                )
                            })
                            .children(capas),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .border_t_1()
                            .border_color(t.borde)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap_1()
                                    .child(agregar("a-pant", "🖥 Pantalla").on_click(
                                        cx.listener(|this, _, _, _| this.pedir_pantalla()),
                                    ))
                                    .child(agregar("a-vent", "🪟 Ventana").on_click(
                                        cx.listener(|this, _, _, _| this.pedir_ventana()),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap_1()
                                    .child(
                                        agregar("a-cam", "📷 Cámara").on_click(
                                            cx.listener(|this, _, _, _| this.pedir_camara()),
                                        ),
                                    )
                                    .child(agregar("a-img", "🖼 Imagen").on_click(
                                        cx.listener(|this, _, _, cx| this.pedir_imagen(cx)),
                                    ))
                                    .child(agregar("a-txt", "T Texto").on_click(
                                        cx.listener(|this, _, _, _| this.pedir_texto(None)),
                                    )),
                            ),
                    ),
            )
    }

    // ---------- Previews ----------

    fn centro(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let vertical = self.proyecto.ajustes.vertical_activo;
        let sin_permiso = self.permiso_pantalla != platform_macos::permisos::Permiso::Concedido;
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_3()
            .when(sin_permiso, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(t.aviso)
                        .child(div().flex_1().child("Falta el permiso de grabación de pantalla (también hace falta para el audio del sistema)."))
                        .child(
                            boton(t, "permiso", "Dar permiso")
                                .bg(t.acento)
                                .text_color(t.sobre_acento)
                                .on_click(cx.listener(|this, _, _, _| this.pedir_permiso_pantalla())),
                        ),
                )
            })
            .when_some(self.error_motor.clone(), |d, e| {
                d.child(div().px_3().py_2().rounded_lg().border_1().border_color(t.vivo).child(format!("El motor de video no arrancó: {e}")))
            })
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(self.preview(Lienzo::Horizontal, t, cx).flex_1())
                    .when(vertical, |d| d.child(self.preview(Lienzo::Vertical, t, cx).w(px(250.)))),
            )
            .child(self.barra_colocar(t, cx))
    }

    fn preview(&self, lienzo: Lienzo, t: &Tema, cx: &mut Context<Self>) -> Div {
        let clave: &'static str = match lienzo {
            Lienzo::Horizontal => "preview_h",
            Lienzo::Vertical => "preview_v",
        };
        let ranura = self.motor.as_ref().map(|m| match lienzo {
            Lienzo::Horizontal => m.preview_h.clone(),
            Lienzo::Vertical => m.preview_v.clone(),
        });
        let frame = ranura.and_then(|r| r.tomar());
        let medidas = self.medidas.clone();

        // Marco de la capa seleccionada (en coordenadas del contenedor, medidas del frame anterior).
        let marco = (|| {
            let sel = self.seleccion?;
            let b = *self.medidas.borrow().get(clave)?;
            let area = self.area_video(lienzo)?;
            let r = self.rect_visible(sel, lienzo)?;
            let (aw, ah) = (f32::from(area.size.width), f32::from(area.size.height));
            let x = f32::from(area.origin.x) - f32::from(b.origin.x) + r.x * aw;
            let y = f32::from(area.origin.y) - f32::from(b.origin.y) + r.y * ah;
            Some((x, y, r.w * aw, r.h * ah))
        })();

        let arrastrando = self.arrastre.is_some();
        div()
            .relative()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .text_xs()
                    .text_color(t.tenue)
                    .child(match lienzo {
                        Lienzo::Horizontal => "HORIZONTAL 16:9",
                        Lienzo::Vertical => "VERTICAL 9:16",
                    })
                    .child({
                        let a = &self.proyecto.ajustes;
                        match lienzo {
                            Lienzo::Horizontal => format!("{}×{}", a.ancho, a.alto),
                            Lienzo::Vertical => {
                                let (w, h) = platform_macos::motor::vertical(a);
                                format!("{w}×{h}")
                            }
                        }
                    }),
            )
            .child(
                div()
                    .id(clave)
                    .relative()
                    .flex_1()
                    .min_h(px(0.))
                    .rounded_lg()
                    .overflow_hidden()
                    .bg(t.lienzo)
                    .border_1()
                    .border_color(t.borde)
                    .when(arrastrando, |d| d.cursor(CursorStyle::ClosedHand))
                    .child(
                        canvas(
                            move |b, _, _| {
                                medidas.borrow_mut().insert(clave, b);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .map(|d| match frame {
                        Some(pb) => d.child(gpui::surface(cv(&pb)).absolute().size_full()),
                        None => d.child(
                            div()
                                .absolute()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(t.tenue)
                                .child("Sin señal"),
                        ),
                    })
                    .when_some(marco, |d, (x, y, w, h)| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(x))
                                .top(px(y))
                                .w(px(w))
                                .h(px(h))
                                .border_2()
                                .border_color(t.acento)
                                .child(
                                    div()
                                        .absolute()
                                        .right(px(-6.))
                                        .bottom(px(-6.))
                                        .w(px(12.))
                                        .h(px(12.))
                                        .rounded_sm()
                                        .bg(t.acento)
                                        .cursor(CursorStyle::ResizeUpLeftDownRight),
                                ),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            this.presionar(lienzo, ev.position, cx)
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        if ev.pressed_button == Some(MouseButton::Left) {
                            this.mover(ev.position, cx);
                        } else if this.arrastre.is_some() {
                            this.soltar(cx);
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| this.soltar(cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| this.soltar(cx)),
                    ),
            )
    }

    fn barra_colocar(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let hay = self.seleccion.is_some();
        let vertical = self.proyecto.ajustes.vertical_activo;
        let fila = |lienzo: Lienzo, nombre: &'static str, cx: &mut Context<Self>| {
            let ops: &[&'static str] = match lienzo {
                Lienzo::Horizontal => &["llenar", "centro", "↖", "↗", "↙", "↘"],
                Lienzo::Vertical => &["llenar", "arriba", "abajo", "centro", "↖", "↘"],
            };
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(div().text_xs().text_color(t.tenue).w(px(70.)).child(nombre))
                .children(ops.iter().map(|op| {
                    let op: &'static str = op;
                    boton(t, format!("pos-{nombre}-{op}"), op)
                        .text_xs()
                        .on_click(cx.listener(move |this, _, _, cx| this.colocar(lienzo, op, cx)))
                }))
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_4()
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(t.panel)
            .border_1()
            .border_color(t.borde)
            .when(!hay, |d| {
                d.text_xs()
                    .text_color(t.tenue)
                    .child("Toca una fuente en la vista previa para moverla; arrastra la esquina para cambiar su tamaño.")
            })
            .when(hay, |d| {
                d.child(fila(Lienzo::Horizontal, "16:9", cx)).when(vertical, |d| d.child(fila(Lienzo::Vertical, "9:16", cx)))
            })
    }

    // ---------- Audio, destinos y salida ----------

    fn columna_derecha(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(300.))
            .flex()
            .flex_col()
            .gap_3()
            .child(self.panel_audio(t, cx))
            .child(self.panel_destinos(t, cx))
            .child(self.panel_salida(t, cx))
    }

    #[allow(clippy::too_many_arguments)]
    fn medidor(
        &self,
        t: &Tema,
        cual: &'static str,
        nombre: String,
        pico: f32,
        vol: f32,
        mudo: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let medidas = self.medidas.clone();
        let db = obs_core::audio::a_db(pico);
        // -60 dB → 0, 0 dB → 1
        let nivel = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
        let color = if db > -3.0 {
            t.vivo
        } else if db > -12.0 {
            t.aviso
        } else {
            t.ok
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_2()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.)).truncate().child(nombre))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.tenue)
                            .child(format!("{:.0}%", vol * 100.0)),
                    )
                    .child(
                        chico(t, format!("mute-{cual}"), if mudo { "🔇" } else { "🔊" }).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if cual == "vol_mic" {
                                    this.alternar_mic(cx)
                                } else {
                                    this.alternar_sistema(cx)
                                }
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .h(px(6.))
                    .rounded_full()
                    .bg(t.panel2)
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(if mudo { 0.0 } else { nivel }))
                            .bg(color),
                    ),
            )
            .child(
                div()
                    .id(cual)
                    .relative()
                    .h(px(14.))
                    .cursor_pointer()
                    .child(
                        canvas(
                            move |b, _, _| {
                                medidas.borrow_mut().insert(cual, b);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(6.))
                            .left_0()
                            .right_0()
                            .h(px(2.))
                            .rounded_full()
                            .bg(t.borde),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(1.))
                            .left(gpui::relative((vol / 1.5).clamp(0.0, 1.0)))
                            .ml(px(-6.))
                            .w(px(12.))
                            .h(px(12.))
                            .rounded_full()
                            .bg(if mudo { t.tenue } else { t.acento }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            this.volumen_desde(cual, ev.position, cx)
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                        if ev.pressed_button == Some(MouseButton::Left) && this.arrastre.is_none() {
                            this.volumen_desde(cual, ev.position, cx)
                        }
                    })),
            )
    }

    fn panel_audio(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let a = &self.proyecto.ajustes;
        let (pm, ps, nombre_mic, err_mic, err_sis) = match &self.motor {
            Some(m) => (
                m.audio.control.pico_mic.leer(),
                m.audio.control.pico_sistema.leer(),
                m.nombre_microfono().unwrap_or_else(|| "Micrófono".into()),
                m.error_mic.lock().ok().and_then(|e| e.clone()),
                m.error_sistema.lock().ok().and_then(|e| e.clone()),
            ),
            None => (0.0, 0.0, "Micrófono".into(), None, None),
        };
        panel(t)
            .child(
                titulo(t, "AUDIO").child(
                    boton(t, "elegir-mic", "Cambiar mic")
                        .text_xs()
                        .on_click(cx.listener(|this, _, _, _| this.pedir_microfono())),
                ),
            )
            .child(self.medidor(
                t,
                "vol_mic",
                format!("🎙 {nombre_mic}"),
                pm,
                a.vol_mic,
                a.mic_silenciado,
                cx,
            ))
            .when_some(err_mic, |d, e| {
                d.child(div().px_3().text_xs().text_color(t.vivo).child(e))
            })
            .child(self.medidor(
                t,
                "vol_sistema",
                "💻 Audio del sistema".into(),
                ps,
                a.vol_sistema,
                a.sistema_silenciado,
                cx,
            ))
            .when_some(err_sis, |d, e| {
                d.child(div().px_3().pb_2().text_xs().text_color(t.vivo).child(e))
            })
    }

    fn panel_destinos(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let filas: Vec<AnyElement> =
            self.proyecto
                .destinos
                .iter()
                .map(|d| {
                    let id = d.id;
                    let estado = self.estado_destino(id);
                    let (color, texto) = match &estado {
                        Some((EstadoDestino::EnVivo, b, _)) => {
                            (t.ok, format!("En vivo · {:.1} MB", *b as f64 / 1e6))
                        }
                        Some((EstadoDestino::Conectando, _, _)) => (t.aviso, "Conectando…".into()),
                        Some((EstadoDestino::Reconectando, _, e)) => {
                            (t.aviso, format!("Reconectando… {e}"))
                        }
                        Some((EstadoDestino::Error, _, e)) => (t.vivo, format!("Error: {e}")),
                        Some((EstadoDestino::Detenido, _, _)) | None => (
                            t.tenue,
                            if d.activo {
                                d.lienzo.texto().to_string()
                            } else {
                                "Desactivado".into()
                            },
                        ),
                    };
                    let activo = d.activo;
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .mx_2()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .child(
                            div()
                                .id(("act-dest", id as usize))
                                .w(px(16.))
                                .h(px(16.))
                                .rounded_sm()
                                .border_1()
                                .border_color(t.borde)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .cursor_pointer()
                                .when(activo, |d| {
                                    d.bg(t.acento).text_color(t.sobre_acento).child("✓")
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(d) =
                                        this.proyecto.destinos.iter_mut().find(|d| d.id == id)
                                    {
                                        d.activo = !d.activo;
                                    }
                                    this.cambio(cx);
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .child(div().truncate().child(d.nombre.clone()))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(t.tenue)
                                        .child(punto(color))
                                        .child(div().truncate().child(texto)),
                                ),
                        )
                        .child(chico(t, format!("ed-dest-{id}"), "✎").on_click(
                            cx.listener(move |this, _, _, _| this.pedir_editar_destino(id)),
                        ))
                        .child(chico(t, format!("bo-dest-{id}"), "✕").on_click(
                            cx.listener(move |this, _, _, _| this.pedir_borrar_destino(id)),
                        ))
                        .into_any_element()
                })
                .collect();
        panel(t)
            .flex_1()
            .min_h(px(0.))
            .child(
                titulo(t, "DESTINOS").child(
                    chico(t, "add-dest", "+")
                        .on_click(cx.listener(|this, _, _, _| this.pedir_destino_nuevo())),
                ),
            )
            .child(
                div()
                    .id("lista-destinos")
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pb_2()
                    .overflow_y_scroll()
                    .when(filas.is_empty(), |d| {
                        d.child(div().px_3().text_xs().text_color(t.tenue).child(
                            "Agrega Twitch, YouTube, Kick… Puedes transmitir a varios a la vez.",
                        ))
                    })
                    .children(filas),
            )
    }

    fn panel_salida(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let transmitiendo = self.inicio_vivo.is_some();
        let grabando = self.inicio_grabacion.is_some();
        let a = &self.proyecto.ajustes;
        let ocupado = transmitiendo || grabando;
        panel(t)
            .child(titulo(t, "SALIDA"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_3()
                    .pb_3()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .child(
                                boton(t, "calidad", format!("{}p{} · {} kbps", a.alto, a.fps, a.bitrate_kbps))
                                    .text_xs()
                                    .flex_1()
                                    .when(ocupado, |d| d.opacity(0.5))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if ocupado {
                                            this.avisar("Detén la transmisión y la grabación para cambiar la calidad");
                                            cx.notify();
                                            return;
                                        }
                                        let a = &mut this.proyecto.ajustes;
                                        // Ciclo de calidades pensadas para el i7 + Radeon 5300M.
                                        let (w, h, fps, kbps) = match (a.alto, a.fps) {
                                            (1080, 30) => (1920, 1080, 60, 9000),
                                            (1080, 60) => (1280, 720, 30, 4500),
                                            (720, 30) => (1280, 720, 60, 6000),
                                            _ => (1920, 1080, 30, 6000),
                                        };
                                        a.ancho = w;
                                        a.alto = h;
                                        a.fps = fps;
                                        a.bitrate_kbps = kbps;
                                        a.bitrate_vertical_kbps = kbps * 3 / 4;
                                        this.cambio(cx);
                                    })),
                            )
                            .child(
                                boton(t, "vertical", if a.vertical_activo { "9:16 ✓" } else { "9:16" })
                                    .text_xs()
                                    .when(a.vertical_activo, |d| d.border_color(t.acento))
                                    .when(ocupado, |d| d.opacity(0.5))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if ocupado {
                                            this.avisar("Detén la transmisión y la grabación para cambiar el lienzo vertical");
                                            cx.notify();
                                            return;
                                        }
                                        this.proyecto.ajustes.vertical_activo = !this.proyecto.ajustes.vertical_activo;
                                        this.cambio(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("transmitir")
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(44.))
                            .rounded_lg()
                            .font_weight(FontWeight::BOLD)
                            .cursor_pointer()
                            .map(|d| {
                                if transmitiendo {
                                    d.bg(t.vivo).text_color(gpui::rgb(0xFFFFFF)).child("Detener transmisión")
                                } else {
                                    d.bg(t.acento).text_color(t.sobre_acento).child("Transmitir")
                                }
                            })
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(|this, _, _, cx| this.alternar_transmision(cx))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .child(
                                div()
                                    .id("grabar")
                                    .flex_1()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .gap_2()
                                    .h(px(36.))
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(if grabando { t.vivo } else { t.borde })
                                    .cursor_pointer()
                                    .hover({
                                        let h = t.panel2;
                                        move |s| s.bg(h)
                                    })
                                    .child(punto(t.vivo))
                                    .child(if grabando { "Detener grabación" } else { "Grabar" })
                                    .on_click(cx.listener(|this, _, _, cx| this.alternar_grabacion(cx))),
                            )
                            .child(
                                boton(t, "carpeta", "📁").w(px(36.)).h(px(36.)).on_click(cx.listener(|this, _, _, cx| {
                                    let c = crate::almacen::carpeta_grabaciones(&this.proyecto);
                                    let _ = std::fs::create_dir_all(&c);
                                    match &this.ultima_grabacion {
                                        Some(r) => cx.reveal_path(r),
                                        None => cx.open_url(&format!("file://{}", c.display())),
                                    }
                                })),
                            ),
                    ),
            )
    }
}

/// El lienzo en el tipo de CoreVideo que entiende gpui (misma memoria, sin copiar).
fn cv(pb: &platform_macos::PixelBuffer) -> core_video::pixel_buffer::CVPixelBuffer {
    use core_foundation::base::TCFType;
    // SAFETY: el puntero es un CVPixelBuffer válido; wrap_under_get_rule suma su propia referencia.
    unsafe { core_video::pixel_buffer::CVPixelBuffer::wrap_under_get_rule(pb.como_ptr() as _) }
}
