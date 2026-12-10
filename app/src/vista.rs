//! Cómo se dibuja el estudio. Toda la lógica está en ui.rs.
//!
//! Distribución: barra de título, lienzos arriba (horizontal y vertical lado a lado),
//! panel inferior con escenas, fuentes, mezclador, destinos y controles, y barra de estado.

use crate::tema::{self, Tema};
use crate::ui::{self, Estudio};
use crate::updater::Estado as EstadoUpd;
use gpui::{
    canvas, div, prelude::*, px, relative, rgb, AnyElement, CursorStyle, Div, FontWeight,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Rgba, SharedString, Stateful,
    Window,
};
use obs_core::proyecto::{Fuente, Lienzo, Tema as TemaProyecto};
use obs_core::publisher::EstadoDestino;
use std::sync::atomic::Ordering;

const ALTO_DOCK: f32 = 300.;

impl Render for Estudio {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tema::de(self.proyecto.ajustes.tema);
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(t.fondo)
            .text_color(t.texto)
            .text_sm()
            .child(self.barra_titulo(&t, cx))
            .child(self.zona_lienzos(&t, cx))
            .child(self.dock(&t, cx))
            .child(self.barra_estado(&t, cx))
            .when_some(self.aviso.as_ref().map(|a| a.0.clone()), |d, texto| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(ALTO_DOCK + 48.))
                        .left_0()
                        .right_0()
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

fn icono_boton(
    t: &Tema,
    id: impl Into<SharedString>,
    texto: impl Into<SharedString>,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let hover = t.panel2;
    div()
        .id(id)
        .min_w(px(22.))
        .h(px(22.))
        .px_1()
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

fn boton(t: &Tema, id: impl Into<SharedString>, texto: impl Into<SharedString>) -> Stateful<Div> {
    let id: SharedString = id.into();
    let hover = t.panel2;
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .px_3()
        .h(px(34.))
        .rounded_lg()
        .border_1()
        .border_color(t.borde)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(texto.into())
}

fn interruptor(t: &Tema, id: impl Into<SharedString>, encendido: bool) -> Stateful<Div> {
    let id: SharedString = id.into();
    div()
        .id(id)
        .w(px(34.))
        .h(px(20.))
        .flex_shrink_0()
        .rounded_full()
        .p(px(2.))
        .flex()
        .cursor_pointer()
        .bg(if encendido { t.acento } else { t.borde })
        .when(encendido, |d| d.justify_end())
        .child(div().w(px(16.)).h(px(16.)).rounded_full().bg(rgb(0xFFFFFF)))
}

fn punto(color: Rgba) -> Div {
    div()
        .w(px(7.))
        .h(px(7.))
        .flex_shrink_0()
        .rounded_full()
        .bg(color)
}

/// Columna del panel inferior con su encabezado en mayúsculas y acciones a la derecha.
fn columna(t: &Tema, titulo: &'static str, acciones: Vec<AnyElement>) -> Div {
    div().h_full().flex().flex_col().min_w(px(0.)).child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(40.))
            .px_4()
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.tenue)
                    .child(titulo),
            )
            .child(div().flex().flex_row().gap_1().children(acciones)),
    )
}

fn separador(t: &Tema) -> Div {
    div().w(px(1.)).h_full().flex_shrink_0().bg(t.borde)
}

/// Insignia de plataforma: inicial en el color de cada servicio (sin logos de terceros).
fn insignia(nombre: &str, url: &str) -> Div {
    let n = format!("{} {}", nombre.to_lowercase(), url.to_lowercase());
    let (color, letra) = if n.contains("youtube") {
        (0xFF0033, "▶")
    } else if n.contains("twitch") {
        (0x9146FF, "T")
    } else if n.contains("kick") || n.contains("live-video.net") {
        (0x53FC18, "K")
    } else if n.contains("tiktok") {
        (0x25F4EE, "♪")
    } else if n.contains("facebook") {
        (0x1877F2, "f")
    } else if n.contains("instagram") {
        (0xE1306C, "◎")
    } else {
        (0x6B7280, "●")
    };
    div()
        .w(px(26.))
        .h(px(26.))
        .flex_shrink_0()
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(0x1A1A1F))
        .text_color(rgb(color))
        .font_weight(FontWeight::BOLD)
        .child(letra)
}

fn icono_fuente(f: &Fuente) -> &'static str {
    match f {
        Fuente::Pantalla { .. } => "🖥",
        Fuente::Ventana { .. } => "▢",
        Fuente::Camara { .. } => "◉",
        Fuente::Imagen { .. } => "▣",
        Fuente::Texto { .. } => "T",
    }
}

fn db(v: f32) -> String {
    if v <= 0.001 {
        "-∞ dB".into()
    } else {
        format!("{:+.1} dB", 20.0 * v.log10())
    }
}

impl Estudio {
    // ---------- Barra de título ----------

    fn barra_titulo(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let escena = self.proyecto.escena().nombre.clone();
        let vertical = self.proyecto.ajustes.vertical_activo;
        let lista = match &self.estado_upd {
            EstadoUpd::Lista(v) => Some(v.clone()),
            _ => None,
        };
        let pestana = |id: &'static str, texto: &'static str, activo: bool| {
            let hover = t.panel2;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_1()
                .px_3()
                .h(px(26.))
                .rounded_md()
                .text_xs()
                .cursor_pointer()
                .when(activo, |d| d.bg(t.panel2).text_color(t.texto))
                .when(!activo, |d| {
                    d.text_color(t.tenue).hover(move |s| s.bg(hover))
                })
                .child(texto)
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(46.))
            .flex_shrink_0()
            .pl(px(86.))
            .pr_3()
            .gap_2()
            .border_b_1()
            .border_color(t.borde)
            .child(div().font_weight(FontWeight::BOLD).child("El poderoso OBS"))
            .child(div().text_color(t.tenue).child("/"))
            .child(div().text_color(t.tenue).truncate().child(escena))
            .child(div().flex_1())
            .when_some(lista, |d, v| {
                d.child(
                    div()
                        .id("reiniciar")
                        .px_3()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .rounded_md()
                        .text_xs()
                        .bg(t.acento)
                        .text_color(t.sobre_acento)
                        .cursor_pointer()
                        .child(format!("Versión {v} lista — Reiniciar"))
                        .on_click(cx.listener(|this, _, _, _| this.actualizador.reiniciar_y_aplicar())),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .p(px(2.))
                    .gap(px(2.))
                    .rounded_lg()
                    .border_1()
                    .border_color(t.borde)
                    .child(pestana("t-h", "▭  Horizontal", true))
                    .child(pestana("t-v", "▯  Vertical", vertical).on_click(cx.listener(|this, _, _, cx| {
                        if this.inicio_vivo.is_some() || this.inicio_grabacion.is_some() {
                            this.avisar("Detén la transmisión y la grabación para cambiar el lienzo vertical");
                            cx.notify();
                            return;
                        }
                        this.proyecto.ajustes.vertical_activo = !this.proyecto.ajustes.vertical_activo;
                        this.cambio(cx);
                    }))),
            )
            .child(
                icono_boton(
                    t,
                    "tema",
                    match self.proyecto.ajustes.tema {
                        TemaProyecto::Oscuro => "☾",
                        TemaProyecto::Crema => "☀",
                    },
                )
                .text_sm()
                .on_click(cx.listener(|this, _, _, cx| this.alternar_tema(cx))),
            )
    }

    // ---------- Lienzos ----------

    fn zona_lienzos(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let vertical = self.proyecto.ajustes.vertical_activo;
        let sin_permiso = self.permiso_pantalla != platform_macos::permisos::Permiso::Concedido;
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .px_6()
            .pt_4()
            .pb_3()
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
                        .child(
                            div()
                                .flex_1()
                                .child("Falta el permiso de grabación de pantalla (también hace falta para el audio del sistema)."),
                        )
                        .child(
                            boton(t, "permiso", "Dar permiso")
                                .bg(t.acento)
                                .text_color(t.sobre_acento)
                                .on_click(cx.listener(|this, _, _, _| this.pedir_permiso_pantalla())),
                        ),
                )
            })
            .when_some(self.error_motor.clone(), |d, e| {
                d.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(t.vivo)
                        .child(format!("El motor de video no arrancó: {e}")),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_row()
                    .justify_center()
                    .gap_4()
                    .child(self.lienzo(Lienzo::Horizontal, t, cx).flex_grow())
                    .when(vertical, |d| d.child(self.lienzo(Lienzo::Vertical, t, cx).w(relative(0.24)))),
            )
            .when(self.seleccion.is_some(), |d| d.child(self.barra_colocar(t, cx)))
    }

    fn lienzo(&self, lienzo: Lienzo, t: &Tema, cx: &mut Context<Self>) -> Div {
        let clave: &'static str = match lienzo {
            Lienzo::Horizontal => "preview_h",
            Lienzo::Vertical => "preview_v",
        };
        let frame = self
            .motor
            .as_ref()
            .map(|m| match lienzo {
                Lienzo::Horizontal => m.preview_h.clone(),
                Lienzo::Vertical => m.preview_v.clone(),
            })
            .and_then(|r| r.tomar());
        let medidas = self.medidas.clone();

        // Área real del video (encajado) y marco de la capa seleccionada, relativos al contenedor.
        let geometria = (|| {
            let b = *self.medidas.borrow().get(clave)?;
            let area = self.area_video(lienzo)?;
            let ox = f32::from(area.origin.x) - f32::from(b.origin.x);
            let oy = f32::from(area.origin.y) - f32::from(b.origin.y);
            let (aw, ah) = (f32::from(area.size.width), f32::from(area.size.height));
            let marco = self
                .seleccion
                .and_then(|s| self.rect_visible(s, lienzo))
                .map(|r| (ox + r.x * aw, oy + r.y * ah, r.w * aw, r.h * ah));
            Some(((ox, oy, aw, ah), marco))
        })();
        let area = geometria.map(|g| g.0);
        let marco = geometria.and_then(|g| g.1);
        let en_vivo = self.alguno_en_vivo();
        let arrastrando = self.arrastre.is_some();
        let (titulo, medida) = {
            let a = &self.proyecto.ajustes;
            match lienzo {
                Lienzo::Horizontal => ("Horizontal", format!("{}×{}", a.ancho, a.alto)),
                Lienzo::Vertical => {
                    let (w, h) = platform_macos::motor::vertical(a);
                    ("Vertical", format!("{w}×{h}"))
                }
            }
        };

        div()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(punto(if en_vivo { t.vivo } else { t.acento }))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(titulo))
                    .child(div().text_xs().text_color(t.tenue).child(medida)),
            )
            .child(
                div()
                    .id(clave)
                    .relative()
                    .flex_1()
                    .min_h(px(0.))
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
                    // Fondo solo detrás del video (no en las franjas sobrantes).
                    .when_some(area, |d, (x, y, w, h)| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(x))
                                .top(px(y))
                                .w(px(w))
                                .h(px(h))
                                .bg(t.lienzo)
                                .border_1()
                                .border_color(t.borde),
                        )
                    })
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
                                        .rounded_full()
                                        .bg(t.acento)
                                        .border_2()
                                        .border_color(rgb(0xFFFFFF))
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
        let vertical = self.proyecto.ajustes.vertical_activo;
        let fila = |lienzo: Lienzo, nombre: &'static str, cx: &mut Context<Self>| {
            let ops: &[(&'static str, &'static str)] = match lienzo {
                Lienzo::Horizontal => &[
                    ("llenar", "Llenar"),
                    ("centro", "Centro"),
                    ("↖", "↖"),
                    ("↗", "↗"),
                    ("↙", "↙"),
                    ("↘", "↘"),
                ],
                Lienzo::Vertical => &[
                    ("llenar", "Llenar"),
                    ("arriba", "Arriba"),
                    ("abajo", "Abajo"),
                    ("centro", "Centro"),
                    ("↖", "↖"),
                    ("↘", "↘"),
                ],
            };
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(div().text_xs().text_color(t.tenue).pr_1().child(nombre))
                .children(ops.iter().map(|(op, texto)| {
                    let op: &'static str = op;
                    icono_boton(t, format!("pos-{nombre}-{op}"), *texto)
                        .border_1()
                        .border_color(t.borde)
                        .px_2()
                        .on_click(cx.listener(move |this, _, _, cx| this.colocar(lienzo, op, cx)))
                }))
        };
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap_6()
            .child(fila(Lienzo::Horizontal, "Horizontal", cx))
            .when(vertical, |d| {
                d.child(fila(Lienzo::Vertical, "Vertical", cx))
            })
            .child(
                div()
                    .text_xs()
                    .text_color(t.tenue)
                    .child("Arrastra para mover · esquina para cambiar el tamaño"),
            )
    }

    // ---------- Panel inferior ----------

    fn dock(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(ALTO_DOCK))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .border_t_1()
            .border_color(t.borde)
            .bg(t.panel)
            .child(self.col_escenas(t, cx).w(px(220.)).flex_shrink_0())
            .child(separador(t))
            .child(self.col_fuentes(t, cx).flex_1())
            .child(separador(t))
            .child(self.col_mezclador(t, cx).flex_1())
            .child(separador(t))
            .child(self.col_destinos(t, cx).flex_1())
            .child(separador(t))
            .child(self.col_controles(t, cx).w(px(290.)).flex_shrink_0())
    }

    fn col_escenas(&self, t: &Tema, cx: &mut Context<Self>) -> Div {
        let activa = self.proyecto.escena_activa;
        let acciones = vec![
            icono_boton(t, "add-esc", "+")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.proyecto.agregar_escena();
                    this.seleccion = None;
                    this.cambio(cx);
                }))
                .into_any_element(),
            icono_boton(t, "ren-esc", "✎")
                .on_click(cx.listener(move |this, _, _, _| this.pedir_renombrar_escena(activa)))
                .into_any_element(),
            icono_boton(t, "del-esc", "⌫")
                .on_click(cx.listener(move |this, _, _, _| this.pedir_borrar_escena(activa)))
                .into_any_element(),
        ];
        let filas: Vec<AnyElement> = self
            .proyecto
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
                    .px_3()
                    .h(px(34.))
                    .rounded_lg()
                    .cursor_pointer()
                    .when(sel, |d| d.bg(t.panel2))
                    .when(!sel, |d| d.text_color(t.tenue).hover(move |s| s.bg(hover)))
                    .child(punto(if sel { t.acento } else { t.borde }))
                    .child(div().flex_1().truncate().child(e.nombre.clone()))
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
        columna(t, "ESCENAS", acciones).child(
            div()
                .id("lista-escenas")
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .pb_2()
                .overflow_y_scroll()
                .children(filas),
        )
    }

    fn col_fuentes(&self, t: &Tema, cx: &mut Context<Self>) -> Div {
        let sel = self.seleccion;
        let es_texto = sel
            .and_then(|id| self.proyecto.escena().capas.iter().find(|c| c.id == id))
            .map(|c| matches!(c.fuente, Fuente::Texto { .. }))
            .unwrap_or(false);
        let mut acciones = vec![
            icono_boton(t, "a-pant", "🖥 +")
                .on_click(cx.listener(|this, _, _, _| this.pedir_pantalla()))
                .into_any_element(),
            icono_boton(t, "a-vent", "▢ +")
                .on_click(cx.listener(|this, _, _, _| this.pedir_ventana()))
                .into_any_element(),
            icono_boton(t, "a-cam", "◉ +")
                .on_click(cx.listener(|this, _, _, _| this.pedir_camara()))
                .into_any_element(),
            icono_boton(t, "a-img", "▣ +")
                .on_click(cx.listener(|this, _, _, cx| this.pedir_imagen(cx)))
                .into_any_element(),
            icono_boton(t, "a-txt", "T +")
                .on_click(cx.listener(|this, _, _, _| this.pedir_texto(None)))
                .into_any_element(),
        ];
        if let Some(id) = sel {
            acciones.push(separador(t).h(px(14.)).mx_1().into_any_element());
            acciones.push(
                icono_boton(t, "up", "↑")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.proyecto.mover_capa(id, 1);
                        this.cambio(cx);
                    }))
                    .into_any_element(),
            );
            acciones.push(
                icono_boton(t, "down", "↓")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.proyecto.mover_capa(id, -1);
                        this.cambio(cx);
                    }))
                    .into_any_element(),
            );
            acciones.push(
                icono_boton(t, "ren", "✎")
                    .on_click(cx.listener(move |this, _, _, _| {
                        if es_texto {
                            this.pedir_texto(Some(id))
                        } else {
                            this.pedir_renombrar_capa(id)
                        }
                    }))
                    .into_any_element(),
            );
            acciones.push(
                icono_boton(t, "del", "⌫")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.proyecto.quitar_capa(id);
                        this.seleccion = None;
                        this.cambio(cx);
                    }))
                    .into_any_element(),
            );
        }
        let filas: Vec<AnyElement> = self
            .proyecto
            .escena()
            .capas
            .iter()
            .rev()
            .map(|c| {
                let id = c.id;
                let es_sel = sel == Some(id);
                let error = self
                    .motor
                    .as_ref()
                    .and_then(|m| m.info_fuente(&c.fuente).error);
                let hover = t.panel2;
                div()
                    .id(("capa", id as usize))
                    .flex()
                    .flex_col()
                    .mx_2()
                    .px_3()
                    .py(px(7.))
                    .rounded_lg()
                    .cursor_pointer()
                    .when(es_sel, |d| d.bg(t.panel2))
                    .when(!es_sel, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.seleccion = Some(id);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(16.))
                                    .text_center()
                                    .text_color(t.tenue)
                                    .child(icono_fuente(&c.fuente)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .when(!c.visible, |d| d.text_color(t.tenue))
                                    .child(c.nombre.clone()),
                            )
                            .child(
                                icono_boton(
                                    t,
                                    format!("vis-{id}"),
                                    if c.visible { "👁" } else { "–" },
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if let Some(c) = this.proyecto.capa_mut(id) {
                                            c.visible = !c.visible;
                                        }
                                        this.cambio(cx);
                                    },
                                )),
                            ),
                    )
                    .when_some(error, |d, e| {
                        d.child(
                            div()
                                .pl(px(28.))
                                .text_xs()
                                .text_color(t.vivo)
                                .child(format!("⚠ {e}")),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        let vacio = filas.is_empty();
        columna(t, "FUENTES", acciones).child(
            div()
                .id("lista-capas")
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .pb_2()
                .overflow_y_scroll()
                .when(vacio, |d| {
                    d.child(
                        div()
                            .px_4()
                            .text_xs()
                            .text_color(t.tenue)
                            .child("Agrega una pantalla 🖥, ventana ▢, cámara ◉, imagen ▣ o texto T con los botones de arriba."),
                    )
                })
                .children(filas),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn canal(
        &self,
        t: &Tema,
        cual: &'static str,
        nombre: String,
        detalle: Option<String>,
        pico: f32,
        vol: f32,
        mudo: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let medidas = self.medidas.clone();
        let nivel_db = obs_core::audio::a_db(pico);
        let nivel = ((nivel_db + 60.0) / 60.0).clamp(0.0, 1.0);
        let color = if nivel_db > -3.0 {
            t.vivo
        } else if nivel_db > -12.0 {
            t.aviso
        } else {
            t.ok
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px_4()
            .pb_3()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(nombre),
                    )
                    .child(div().text_xs().text_color(t.tenue).child(if mudo {
                        "silenciado".into()
                    } else {
                        db(vol)
                    })),
            )
            .when_some(detalle, |d, x| {
                d.child(div().text_xs().text_color(t.tenue).truncate().child(x))
            })
            .child(
                div()
                    .h(px(4.))
                    .rounded_full()
                    .bg(t.panel2)
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(if mudo { 0.0 } else { nivel }))
                            .bg(color),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        icono_boton(t, format!("mute-{cual}"), if mudo { "🔇" } else { "🔊" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if cual == "vol_mic" {
                                    this.alternar_mic(cx)
                                } else {
                                    this.alternar_sistema(cx)
                                }
                            })),
                    )
                    .child(
                        div()
                            .id(cual)
                            .relative()
                            .flex_1()
                            .h(px(16.))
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
                                    .h(px(4.))
                                    .rounded_full()
                                    .bg(t.borde),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px(6.))
                                    .left_0()
                                    .h(px(4.))
                                    .rounded_full()
                                    .w(relative((vol / 1.5).clamp(0.0, 1.0)))
                                    .bg(if mudo { t.tenue } else { t.acento }),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px(1.))
                                    .left(relative((vol / 1.5).clamp(0.0, 1.0)))
                                    .ml(px(-7.))
                                    .w(px(14.))
                                    .h(px(14.))
                                    .rounded_full()
                                    .bg(rgb(0xFFFFFF))
                                    .border_2()
                                    .border_color(if mudo { t.tenue } else { t.acento }),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    this.volumen_desde(cual, ev.position, cx)
                                }),
                            )
                            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                                if ev.pressed_button == Some(MouseButton::Left)
                                    && this.arrastre.is_none()
                                {
                                    this.volumen_desde(cual, ev.position, cx)
                                }
                            })),
                    ),
            )
    }

    fn col_mezclador(&self, t: &Tema, cx: &mut Context<Self>) -> Div {
        let a = &self.proyecto.ajustes;
        let (pm, ps, pt, nombre_mic, err_mic, err_sis) = match &self.motor {
            Some(m) => (
                m.audio.control.pico_mic.leer(),
                m.audio.control.pico_sistema.leer(),
                m.audio.control.pico_master.leer(),
                m.nombre_microfono(),
                m.error_mic.lock().ok().and_then(|e| e.clone()),
                m.error_sistema.lock().ok().and_then(|e| e.clone()),
            ),
            None => (0.0, 0.0, 0.0, None, None, None),
        };
        let nivel_master = ((obs_core::audio::a_db(pt) + 60.0) / 60.0).clamp(0.0, 1.0);
        let acciones = vec![icono_boton(t, "elegir-mic", "🎙 ⌄")
            .on_click(cx.listener(|this, _, _, _| this.pedir_microfono()))
            .into_any_element()];
        columna(t, "MEZCLADOR DE AUDIO", acciones).child(
            div()
                .id("mezclador")
                .flex_1()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .child(self.canal(
                    t,
                    "vol_mic",
                    "Micrófono".into(),
                    Some(err_mic.unwrap_or_else(|| {
                        format!("🎙 {}", nombre_mic.unwrap_or_else(|| "Sin micrófono".into()))
                    })),
                    pm,
                    a.vol_mic,
                    a.mic_silenciado,
                    cx,
                ))
                .child(self.canal(
                    t,
                    "vol_sistema",
                    "Audio del sistema".into(),
                    Some(
                        err_sis.unwrap_or_else(|| {
                            "Todo lo que suena en el Mac (menos esta app)".into()
                        }),
                    ),
                    ps,
                    a.vol_sistema,
                    a.sistema_silenciado,
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .px_4()
                        .pb_3()
                        .child(div().text_xs().text_color(t.tenue).child("Salida (master)"))
                        .child(
                            div()
                                .h(px(4.))
                                .rounded_full()
                                .bg(t.panel2)
                                .overflow_hidden()
                                .child(div().h_full().w(relative(nivel_master)).bg(t.ok)),
                        ),
                ),
        )
    }

    fn col_destinos(&self, t: &Tema, cx: &mut Context<Self>) -> Div {
        let acciones = vec![icono_boton(t, "add-dest", "+")
            .on_click(cx.listener(|this, _, _, _| this.pedir_destino_nuevo()))
            .into_any_element()];
        let filas: Vec<AnyElement> =
            self.proyecto
                .destinos
                .iter()
                .map(|d| {
                    let id = d.id;
                    let (color, texto) = match self.estado_destino(id) {
                        Some((EstadoDestino::EnVivo, b, _)) => {
                            (t.ok, format!("En vivo · {:.1} MB", b as f64 / 1e6))
                        }
                        Some((EstadoDestino::Conectando, _, _)) => (t.aviso, "Conectando…".into()),
                        Some((EstadoDestino::Reconectando, _, e)) => {
                            (t.aviso, format!("Reconectando… {e}"))
                        }
                        Some((EstadoDestino::Error, _, e)) => (t.vivo, format!("Error: {e}")),
                        Some((EstadoDestino::Detenido, _, _)) | None => {
                            if d.activo {
                                (t.tenue, "Listo".into())
                            } else {
                                (t.tenue, "Desactivado".into())
                            }
                        }
                    };
                    let activo = d.activo;
                    let hover = t.panel2;
                    div()
                        .id(("dest", id as usize))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .mx_2()
                        .px_2()
                        .py(px(6.))
                        .rounded_lg()
                        .hover(move |s| s.bg(hover))
                        .when(!activo, |d| d.opacity(0.55))
                        .child(insignia(&d.nombre, &d.url))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(d.nombre.clone()),
                                        )
                                        .when(d.lienzo == Lienzo::Vertical, |x| {
                                            x.child(
                                                div()
                                                    .px_1()
                                                    .rounded_sm()
                                                    .text_xs()
                                                    .text_color(t.acento)
                                                    .border_1()
                                                    .border_color(t.acento)
                                                    .child("Vertical"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(color)
                                        .child(div().truncate().child(texto)),
                                ),
                        )
                        .child(icono_boton(t, format!("ed-dest-{id}"), "✎").on_click(
                            cx.listener(move |this, _, _, _| this.pedir_editar_destino(id)),
                        ))
                        .child(icono_boton(t, format!("bo-dest-{id}"), "⌫").on_click(
                            cx.listener(move |this, _, _, _| this.pedir_borrar_destino(id)),
                        ))
                        .child(interruptor(t, format!("act-dest-{id}"), activo).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(d) =
                                    this.proyecto.destinos.iter_mut().find(|d| d.id == id)
                                {
                                    d.activo = !d.activo;
                                }
                                this.cambio(cx);
                            }),
                        ))
                        .into_any_element()
                })
                .collect();
        let vacio = filas.is_empty();
        columna(t, "DESTINOS", acciones).child(
            div()
                .id("lista-destinos")
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .pb_2()
                .overflow_y_scroll()
                .when(vacio, |d| {
                    d.child(
                        div()
                            .px_4()
                            .text_xs()
                            .text_color(t.tenue)
                            .child("Agrega YouTube, Twitch, Kick, TikTok… con +. Se transmite a todos a la vez."),
                    )
                })
                .children(filas),
        )
    }

    fn col_controles(&self, t: &Tema, cx: &mut Context<Self>) -> Div {
        let transmitiendo = self.inicio_vivo.is_some();
        let grabando = self.inicio_grabacion.is_some();
        let a = &self.proyecto.ajustes;
        let ocupado = transmitiendo || grabando;
        let activos = self.proyecto.destinos.iter().filter(|d| d.activo).count();
        let resumen = match (transmitiendo, activos) {
            (true, _) => self
                .inicio_vivo
                .map(|i| format!("En vivo · {}", ui::duracion(i.elapsed())))
                .unwrap_or_default(),
            (false, 0) => "Agrega un destino para transmitir".into(),
            (false, 1) => "Transmitirás a 1 destino".into(),
            (false, n) => format!("Transmitirás a {n} destinos a la vez"),
        };
        columna(t, "CONTROLES", vec![]).child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .px_4()
                .pb_3()
                .child(
                    div()
                        .id("transmitir")
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .h(px(42.))
                        .rounded_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .map(|d| {
                            if transmitiendo {
                                d.bg(t.vivo)
                                    .text_color(rgb(0xFFFFFF))
                                    .child("■  Detener transmisión")
                            } else {
                                d.bg(t.acento)
                                    .text_color(t.sobre_acento)
                                    .child("((•))  Transmitir")
                            }
                        })
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(|this, _, _, cx| this.alternar_transmision(cx))),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.tenue)
                        .text_center()
                        .child(resumen),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(
                            boton(
                                t,
                                "grabar",
                                match self.inicio_grabacion {
                                    Some(i) => {
                                        format!("■  Detener · {}", ui::duracion(i.elapsed()))
                                    }
                                    None => "◉  Grabar".into(),
                                },
                            )
                            .flex_1()
                            .when(grabando, |d| d.border_color(t.vivo).text_color(t.vivo))
                            .on_click(cx.listener(|this, _, _, cx| this.alternar_grabacion(cx))),
                        )
                        .child(boton(t, "carpeta", "📁").w(px(40.)).on_click(cx.listener(
                            |this, _, _, cx| {
                                let c = crate::almacen::carpeta_grabaciones(&this.proyecto);
                                let _ = std::fs::create_dir_all(&c);
                                match &this.ultima_grabacion {
                                    Some(r) => cx.reveal_path(r),
                                    None => cx.open_url(&format!("file://{}", c.display())),
                                }
                            },
                        ))),
                )
                .child(div().flex_1())
                .child(
                    boton(
                        t,
                        "calidad",
                        format!("{}p{} · {} kbps", a.alto, a.fps, a.bitrate_kbps),
                    )
                    .text_xs()
                    .when(ocupado, |d| d.opacity(0.5))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if ocupado {
                            this.avisar(
                                "Detén la transmisión y la grabación para cambiar la calidad",
                            );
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
                    div()
                        .text_xs()
                        .text_color(t.tenue)
                        .text_center()
                        .child(format!(
                            "H.264 · {} kbps · AAC {} kbps",
                            a.bitrate_kbps, a.audio_kbps
                        )),
                ),
        )
    }

    // ---------- Barra de estado ----------

    fn barra_estado(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let (fps, ms, perdidos, gpu) = self
            .motor
            .as_ref()
            .map(|m| {
                (
                    m.estado.fps_real.load(Ordering::Relaxed),
                    m.estado.ms_frame.load(Ordering::Relaxed),
                    m.estado.frames_perdidos.load(Ordering::Relaxed),
                    m.gpu_nombre.clone(),
                )
            })
            .unwrap_or((0, 0, 0, String::new()));
        let (color, estado) = match (self.inicio_vivo, self.alguno_en_vivo()) {
            (Some(i), true) => (t.vivo, format!("En vivo · {}", ui::duracion(i.elapsed()))),
            (Some(_), false) => (t.aviso, "Conectando…".to_string()),
            (None, _) => (t.tenue, "Sin transmitir".to_string()),
        };
        let lento = fps + 2 < self.proyecto.ajustes.fps;
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_4()
            .h(px(30.))
            .flex_shrink_0()
            .px_4()
            .border_t_1()
            .border_color(t.borde)
            .text_xs()
            .text_color(t.tenue)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(punto(color))
                    .child(estado),
            )
            .when(self.inicio_grabacion.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .text_color(t.vivo)
                        .child(punto(t.vivo))
                        .child("REC"),
                )
            })
            .child(div().flex_1())
            .child(
                div()
                    .when(lento, |d| d.text_color(t.aviso))
                    .child(format!("{fps} fps")),
            )
            .child(format!("{ms} ms/frame"))
            .when(perdidos > 0, |d| d.child(format!("{perdidos} perdidos")))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(punto(t.ok))
                    .child(gpu),
            )
            .child(format!("v{}", self.actualizador.version_actual()))
            .child(
                div()
                    .id("diag")
                    .px_2()
                    .py(px(2.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover({
                        let h = t.panel2;
                        move |s| s.bg(h)
                    })
                    .child("Copiar diagnóstico")
                    .on_click(cx.listener(|this, _, _, cx| this.copiar_diagnostico(cx))),
            )
    }
}

/// El lienzo en el tipo de CoreVideo que entiende gpui (misma memoria, sin copiar).
fn cv(pb: &platform_macos::PixelBuffer) -> core_video::pixel_buffer::CVPixelBuffer {
    use core_foundation::base::TCFType;
    // SAFETY: el puntero es un CVPixelBuffer válido; wrap_under_get_rule suma su propia referencia.
    unsafe { core_video::pixel_buffer::CVPixelBuffer::wrap_under_get_rule(pb.como_ptr() as _) }
}
