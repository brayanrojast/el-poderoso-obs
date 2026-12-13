//! Cómo se dibuja el estudio. Toda la lógica está en ui.rs.
//!
//! Distribución: barra de título, lienzos arriba (horizontal y vertical lado a lado),
//! panel inferior con escenas, fuentes, mezclador, destinos y controles, y barra de estado.

use crate::formularios;
use crate::plataforma::{AccionVideo, MotorApi, Permiso};
use crate::tema::{self, Tema};
use crate::ui::{self, Emergente, Estudio};
use crate::updater::Estado as EstadoUpd;
use gpui::{
    anchored, canvas, div, prelude::*, px, relative, rgb, rgba, svg, AnyElement, AnyView, App,
    ClickEvent, CursorStyle, Div, Focusable, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Rgba, SharedString, Stateful, StyleRefinement, Svg, WeakEntity,
    Window,
};
use obs_core::escenario::AccionReloj;
use obs_core::proyecto::{Forma, Fuente, Lienzo, Tema as TemaProyecto};
use obs_core::publisher::EstadoDestino;
use std::sync::atomic::Ordering;

const ALTO_DOCK: f32 = 300.;

/// Crea los listeners de la interfaz sobre el estado del estudio (como `cx.listener`, pero
/// usable desde las vistas hijas que se dibujan por separado).
pub struct Oyente(pub WeakEntity<Estudio>);

impl Oyente {
    pub fn listener<E: ?Sized>(
        &self,
        f: impl Fn(&mut Estudio, &E, &mut Window, &mut Context<Estudio>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        let estudio = self.0.clone();
        move |e: &E, window: &mut Window, cx: &mut App| {
            estudio.update(cx, |v, cx| f(v, e, window, cx)).ok();
        }
    }
}

/// Los lienzos: se redibujan con cada frame nuevo (30 por segundo) sin tocar el resto.
pub struct VistaLienzos(pub WeakEntity<Estudio>);

/// Ventana Proyector: solo la salida horizontal sobre negro, sin controles.
/// Guarda directo la ranura del video: no lee el estudio (que puede estar actualizándose).
pub struct VistaProyector(pub std::sync::Arc<crate::plataforma::Vista>);

impl Render for VistaProyector {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = crate::plataforma::cuadro(&self.0);
        div()
            .size_full()
            .bg(rgb(0x000000))
            .relative()
            .when_some(frame, |d, c| d.child(c))
    }
}

/// Panel inferior y barra de estado: se redibujan al cambiar algo y unas 10 veces por segundo (medidores).
pub struct VistaPanel(pub WeakEntity<Estudio>);

impl Render for VistaLienzos {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let oyente = Oyente(self.0.clone());
        let Some(e) = self.0.upgrade() else {
            return div().into_any_element();
        };
        let e = e.read(cx);
        let t = tema::de(e.proyecto.ajustes.tema);
        e.zona_lienzos(&t, &oyente).size_full().into_any_element()
    }
}

impl Render for VistaPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let oyente = Oyente(self.0.clone());
        let Some(e) = self.0.upgrade() else {
            return div().into_any_element();
        };
        let e = e.read(cx);
        let t = tema::de(e.proyecto.ajustes.tema);
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(t.texto)
            .text_sm()
            .child(e.dock(&t, &oyente))
            .child(e.barra_estado(&t, &oyente))
            .into_any_element()
    }
}

impl Render for Estudio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tema::de(self.proyecto.ajustes.tema);
        let oyente = Oyente(cx.weak_entity());
        let formulario = self.capa_formulario(&t, window, cx);
        let lienzos = self.vista_lienzos.clone();
        let panel = self.vista_panel.clone();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(t.fondo)
            .text_color(t.texto)
            .text_sm()
            .child(self.barra_titulo(&t, &oyente))
            // Vistas en caché: solo se vuelven a dibujar cuando avisan que cambiaron.
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .flex_row()
                    .when_some(lienzos, |d, v| {
                        d.child(
                            AnyView::from(v)
                                .cached(StyleRefinement::default().flex_1().min_w(px(0.)).h_full()),
                        )
                    })
                    .when(self.panel_chat && self.hay_chat(), |d| {
                        d.child(self.panel_del_chat(&t, &oyente))
                    }),
            )
            .when_some(panel, |d, v| {
                d.child(
                    AnyView::from(v)
                        .cached(StyleRefinement::default().h(px(ALTO_DOCK + 31.)).w_full()),
                )
            })
            .when_some(self.emergente, |d, em| {
                d.child(self.capa_emergente(&t, em, cx))
            })
            .when_some(formulario, |d, f| d.child(f))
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

// ---------- Formularios ----------

impl Estudio {
    /// El formulario abierto, encima de todo (oscurece el resto; no se cierra al tocar fuera).
    fn capa_formulario(
        &mut self,
        t: &Tema,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use formularios::Clase;
        // Primer dibujo: colores del tema y foco en el primer campo (o en el formulario).
        if let Some(f) = self.form.as_mut() {
            if f.enfocar {
                f.enfocar = false;
                let (texto, ejemplo, cursor) = (
                    gpui::Hsla::from(t.texto),
                    gpui::Hsla::from(t.tenue),
                    gpui::Hsla::from(t.acento),
                );
                let entradas = f.entradas();
                for e in &entradas {
                    e.update(cx, |e, _| {
                        e.color_texto = texto;
                        e.color_ejemplo = ejemplo;
                        e.color_cursor = cursor;
                    });
                }
                match entradas.first() {
                    Some(e) => window.focus(&e.focus_handle(cx)),
                    None => window.focus(&f.foco),
                }
            }
        }
        let f = self.form.as_ref()?;
        let p = &f.pedido;
        let mut cuerpo = div()
            .id("form-cuerpo")
            .flex()
            .flex_col()
            .gap_3()
            .px_5()
            .py_2()
            .max_h(px(520.))
            .overflow_y_scroll();
        match &p.clase {
            Clase::Formulario(campos) => {
                for (i, campo) in campos.iter().enumerate() {
                    let control = self.control_formulario(t, i, campo, &f.controles[i], cx);
                    let mut bloque = div().flex().flex_col().gap_1();
                    if !campo.etiqueta.is_empty() {
                        bloque = bloque.child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.tenue)
                                .child(campo.etiqueta.clone()),
                        );
                    }
                    bloque = bloque.child(control);
                    if !campo.ayuda.is_empty() {
                        bloque = bloque.child(
                            div()
                                .text_xs()
                                .text_color(t.tenue)
                                .child(campo.ayuda.clone()),
                        );
                    }
                    cuerpo = cuerpo.child(bloque);
                }
            }
            Clase::Elegir(opciones) => {
                for (i, o) in opciones.iter().enumerate() {
                    cuerpo = cuerpo.child(
                        item_menu(
                            t,
                            format!("form-op-{i}"),
                            None,
                            o.clone(),
                            None,
                            f.elegida == i,
                        )
                        .on_click(cx.listener(
                            move |this, e: &ClickEvent, _, cx| {
                                if let Some(f) = this.form.as_mut() {
                                    f.elegida = i;
                                }
                                // Doble clic: elegir y seguir.
                                if e.click_count() >= 2 {
                                    this.aceptar_form(cx);
                                }
                                cx.notify();
                            },
                        )),
                    );
                }
            }
            Clase::Confirmar => {}
        }
        let peligro = matches!(p.clase, Clase::Confirmar)
            && (p.boton.contains("Borrar") || p.boton.contains("Eliminar"));
        let principal = div()
            .id("form-aceptar")
            .px_4()
            .h(px(34.))
            .flex()
            .items_center()
            .rounded_lg()
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .bg(if peligro { t.vivo } else { t.acento })
            .text_color(t.sobre_acento)
            .hover(|s| s.opacity(0.9))
            .child(p.boton.clone())
            .on_click(cx.listener(|this, _, _, cx| this.aceptar_form(cx)));
        let tarjeta = div()
            .id("formulario")
            .key_context("Formulario")
            .track_focus(&f.foco)
            .on_action(cx.listener(|this, _: &formularios::Aceptar, _, cx| this.aceptar_form(cx)))
            .on_action(cx.listener(|this, _: &formularios::Cancelar, _, cx| this.cancelar_form(cx)))
            .on_action(
                cx.listener(|this, _: &formularios::Siguiente, w, cx| {
                    this.mover_foco_form(1, w, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &formularios::Anterior, w, cx| {
                    this.mover_foco_form(-1, w, cx)
                }),
            )
            .w(px(if matches!(p.clase, Clase::Confirmar) {
                420.
            } else {
                540.
            }))
            .flex()
            .flex_col()
            .rounded_xl()
            .bg(t.panel)
            .border_1()
            .border_color(t.borde)
            .shadow_lg()
            .text_sm()
            .on_mouse_down(
                MouseButton::Left,
                |_: &MouseDownEvent, _: &mut Window, cx: &mut App| cx.stop_propagation(),
            )
            .child(
                div()
                    .px_5()
                    .pt_5()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .child(p.titulo.clone()),
                    )
                    .when(!p.info.is_empty(), |d| {
                        d.child(div().text_color(t.tenue).child(p.info.clone()))
                    }),
            )
            .child(cuerpo)
            .when_some(f.error.clone(), |d, e| {
                d.child(div().px_5().pt_1().text_color(t.vivo).child(e))
            })
            .child(
                div()
                    .px_5()
                    .py_4()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap_2()
                    .child(
                        boton(t, "form-cancelar", "Cancelar")
                            .on_click(cx.listener(|this, _, _, cx| this.cancelar_form(cx))),
                    )
                    .child(principal),
            );
        Some(
            div()
                .id("fondo-formulario")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x0000_0099))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx: &mut App| {
                    cx.stop_propagation()
                })
                .child(tarjeta)
                .into_any_element(),
        )
    }

    fn mover_foco_form(&mut self, paso: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = &self.form else { return };
        let entradas = f.entradas();
        if entradas.is_empty() {
            return;
        }
        let n = entradas.len() as i32;
        let actual = entradas
            .iter()
            .position(|e| e.focus_handle(cx).is_focused(window))
            .map(|i| i as i32)
            .unwrap_or(-1);
        let sig = (actual + paso).rem_euclid(n) as usize;
        window.focus(&entradas[sig].focus_handle(cx));
    }

    /// Un campo del formulario según su tipo.
    fn control_formulario(
        &self,
        t: &Tema,
        i: usize,
        campo: &formularios::Campo,
        control: &formularios::Control,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use formularios::{Control, Tipo};
        let caja = |e: &gpui::Entity<crate::entrada::Entrada>| {
            div()
                .flex_1()
                .min_w(px(0.))
                .h(px(32.))
                .px_2()
                .flex()
                .items_center()
                .rounded_md()
                .bg(t.fondo)
                .border_1()
                .border_color(t.borde)
                .child(e.clone())
        };
        match (control, &campo.tipo) {
            (Control::Texto(e), Tipo::Secreto) => {
                let ver = e.read(cx).ver;
                let e2 = e.clone();
                div()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(caja(e))
                    .child(
                        icono_boton(
                            t,
                            format!("form-ver-{i}"),
                            if ver { "eye-off" } else { "eye" },
                        )
                        .border_1()
                        .border_color(t.borde)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            e2.update(cx, |e, cx| {
                                e.ver = !e.ver;
                                cx.notify();
                            });
                        })),
                    )
                    .into_any_element()
            }
            (Control::Texto(e), Tipo::Color) => {
                let actual = formularios::leer_color(e.read(cx).contenido());
                let mut fila = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(28.))
                            .h(px(28.))
                            .flex_shrink_0()
                            .rounded_md()
                            .border_1()
                            .border_color(t.borde)
                            .bg(rgb(actual.unwrap_or(0x000000))),
                    )
                    .child(div().w(px(110.)).flex().child(caja(e)));
                for (k, c) in formularios::MUESTRAS.iter().copied().enumerate() {
                    let e2 = e.clone();
                    let sel = actual == Some(c);
                    fila = fila.child(
                        div()
                            .id(SharedString::from(format!("form-color-{i}-{k}")))
                            .w(px(22.))
                            .h(px(22.))
                            .flex_shrink_0()
                            .rounded_full()
                            .cursor_pointer()
                            .bg(rgb(c))
                            .border_2()
                            .border_color(if sel { t.texto } else { t.borde })
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let h = format!("#{c:06X}");
                                e2.update(cx, |e, cx| e.poner(&h, cx));
                            })),
                    );
                }
                fila.into_any_element()
            }
            (Control::Texto(e), Tipo::Numero { .. }) => div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(
                    icono_boton(t, format!("form-menos-{i}"), "minus")
                        .border_1()
                        .border_color(t.borde)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(mut f) = this.form.take() {
                                f.sumar(i, -1, cx);
                                this.form = Some(f);
                            }
                        })),
                )
                .child(div().w(px(90.)).flex().child(caja(e)))
                .child(
                    icono_boton(t, format!("form-mas-{i}"), "plus")
                        .border_1()
                        .border_color(t.borde)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(mut f) = this.form.take() {
                                f.sumar(i, 1, cx);
                                this.form = Some(f);
                            }
                        })),
                )
                .into_any_element(),
            (Control::Texto(e), _) => div().flex().child(caja(e)).into_any_element(),
            (Control::Opciones(sel), Tipo::Opciones(ops)) => {
                let mut d = div().flex().flex_row().flex_wrap().gap_1();
                for (k, o) in ops.iter().enumerate() {
                    d = d.child(
                        chip_sel(t, format!("form-op-{i}-{k}"), o.clone(), *sel == k).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(mut f) = this.form.take() {
                                    f.elegir_opcion(i, k, cx);
                                    this.form = Some(f);
                                }
                                cx.notify();
                            }),
                        ),
                    );
                }
                d.into_any_element()
            }
            (Control::Interruptor(b), _) => div()
                .flex()
                .child(
                    interruptor(t, format!("form-sw-{i}"), *b).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Some(Control::Interruptor(b)) =
                                this.form.as_mut().and_then(|f| f.controles.get_mut(i))
                            {
                                *b = !*b;
                            }
                            cx.notify();
                        },
                    )),
                )
                .into_any_element(),
            (Control::Lista(filas), Tipo::Lista { min, max }) => {
                let mut d = div().flex().flex_col().gap_1();
                for (k, e) in filas.iter().enumerate() {
                    d = d.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(18.))
                                    .text_xs()
                                    .text_color(t.tenue)
                                    .child(format!("{}.", k + 1)),
                            )
                            .child(caja(e)),
                    );
                }
                let n = filas.len();
                let mut botones = div().flex().flex_row().gap_1().pl(px(26.));
                if n < *max {
                    botones =
                        botones.child(chip(t, format!("form-mas-fila-{i}"), "+ Agregar").on_click(
                            cx.listener(move |this, _, w, cx| {
                                if let Some(mut f) = this.form.take() {
                                    f.fila_lista(i, true, cx);
                                    // Colores y foco a la fila nueva.
                                    if let Some(Control::Lista(filas)) = f.controles.get(i) {
                                        if let Some(e) = filas.last() {
                                            let t = tema::de(this.proyecto.ajustes.tema);
                                            e.update(cx, |e, _| {
                                                e.color_texto = t.texto.into();
                                                e.color_ejemplo = t.tenue.into();
                                                e.color_cursor = t.acento.into();
                                            });
                                            w.focus(&e.focus_handle(cx));
                                        }
                                    }
                                    this.form = Some(f);
                                }
                                cx.notify();
                            }),
                        ));
                }
                if n > (*min).max(1) {
                    botones = botones.child(
                        chip(t, format!("form-menos-fila-{i}"), "− Quitar la última").on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(mut f) = this.form.take() {
                                    f.fila_lista(i, false, cx);
                                    this.form = Some(f);
                                }
                                cx.notify();
                            }),
                        ),
                    );
                }
                d.child(botones).into_any_element()
            }
            (Control::Prueba(r), _) => {
                let texto = r.lock().ok().and_then(|g| g.clone());
                let color = match texto.as_deref() {
                    Some(x) if x.starts_with('✓') => t.ok,
                    Some(x) if x.starts_with('✗') => t.vivo,
                    _ => t.tenue,
                };
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        boton(t, format!("form-probar-{i}"), "Probar conexión")
                            .flex_shrink_0()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(f) = &this.form {
                                    f.probar(i, cx);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(color)
                            .child(texto.unwrap_or_else(|| {
                                "Revisa que el servidor responda, sin salir al aire.".into()
                            })),
                    )
                    .into_any_element()
            }
            _ => div().into_any_element(),
        }
    }

    /// Ventana «Prueba de conexión y equipo».
    fn ventana_prueba(&self, t: &Tema, cx: &mut Context<Self>) -> Div {
        use obs_core::prueba::Nivel;
        let (lineas, corriendo) = self
            .prueba
            .lock()
            .map(|g| (g.lineas.clone(), g.corriendo))
            .unwrap_or_default();
        let e = self.uso.lock().map(|g| *g).unwrap_or_default();
        let hay_twitch = self
            .proyecto
            .destinos
            .iter()
            .any(|d| d.url.contains("twitch.tv"));
        let mut lista = div().flex().flex_col().gap_2();
        if lineas.is_empty() && !corriendo {
            lista = lista.child(div().text_color(t.tenue).child(
                "Revisa tu internet (ping y servidores de cada destino) y si tu computador aguanta la transmisión. No sale nada al aire.",
            ));
        }
        for (nivel, texto) in lineas {
            let color = match nivel {
                Nivel::Bien => t.ok,
                Nivel::Justo => t.aviso,
                Nivel::Insuficiente => t.vivo,
            };
            lista = lista.child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(div().pt(px(6.)).child(punto(color)))
                    .child(div().flex_1().child(texto)),
            );
        }
        if corriendo {
            lista = lista.child(div().text_color(t.tenue).child("Probando…"));
        }
        caja_menu(t, 560.)
            .p_5()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child("Prueba de conexión y equipo"),
            )
            .child(div().text_xs().text_color(t.tenue).child(format!(
                "Ahora: CPU {:.0} % · RAM libre {:.1} de {:.0} GB · la app usa {} MB",
                e.cpu_total,
                e.ram_libre_mb as f32 / 1024.0,
                e.ram_total_mb as f32 / 1024.0,
                e.ram_app_mb
            )))
            .child(lista)
            .child(
                div()
                    .pt_2()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        boton(
                            t,
                            "prueba-iniciar",
                            if corriendo {
                                "Probando…"
                            } else {
                                "Probar ahora"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.iniciar_prueba(cx))),
                    )
                    .when(hay_twitch, |d| {
                        d.child(
                            boton(t, "prueba-twitch", "Medir subida con Twitch (20 s)").on_click(
                                cx.listener(|this, _, _, cx| this.iniciar_prueba_twitch(cx)),
                            ),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        boton(t, "prueba-cerrar", "Cerrar")
                            .on_click(cx.listener(|this, _, _, cx| this.cerrar_emergente(cx))),
                    ),
            )
    }
}

// ---------- Piezas reutilizables ----------

/// Icono SVG (Lucide) del tamaño y color dados.
fn ico(nombre: &'static str, tam: f32, color: Rgba) -> Svg {
    svg()
        .path(format!("iconos/{nombre}.svg"))
        .size(px(tam))
        .flex_shrink_0()
        .text_color(color)
}

/// Botón cuadrado con un icono.
fn icono_boton(t: &Tema, id: impl Into<SharedString>, icono: &'static str) -> Stateful<Div> {
    icono_boton_color(t, id, icono, t.tenue)
}

fn icono_boton_color(
    t: &Tema,
    id: impl Into<SharedString>,
    icono: &'static str,
    color: Rgba,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let hover = t.panel2;
    div()
        .id(id)
        .w(px(24.))
        .h(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(ico(icono, 14., color))
}

/// Botón pequeño con texto (barra de colocar).
fn chip(t: &Tema, id: impl Into<SharedString>, texto: impl Into<SharedString>) -> Stateful<Div> {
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
        Fuente::Pantalla { .. } => "monitor",
        Fuente::Ventana { .. } => "app-window",
        Fuente::Camara { .. } => "video",
        Fuente::Imagen { .. } => "image",
        Fuente::Texto { .. } => "type",
        Fuente::Navegador { .. } => "globe",
        Fuente::Presentacion { .. } => "presentation",
        Fuente::Zocalo { .. } => "id-card",
        Fuente::Cintillo { .. } => "newspaper",
        Fuente::Temporizador { .. } => "timer",
        Fuente::Cuenta { .. } => "hourglass",
        Fuente::Video { .. } => "film",
        Fuente::Comentario { .. } => "message-square",
        Fuente::Encuesta { .. } => "activity",
        Fuente::Subtitulos { .. } => "captions",
        Fuente::Reloj { .. } => "timer",
        Fuente::Resultados { .. } => "chart-column",
    }
}

/// Fila de un menú flotante: icono, texto, detalle opcional y marca de elegido.
fn item_menu(
    t: &Tema,
    id: impl Into<SharedString>,
    icono: Option<&'static str>,
    texto: impl Into<SharedString>,
    detalle: Option<&'static str>,
    marcado: bool,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let hover = t.seleccion;
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py(px(7.))
        .rounded_md()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .when_some(icono, |d, i| d.child(ico(i, 16., t.tenue)))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .child(div().text_color(t.texto).child(texto.into()))
                .when_some(detalle, |d, x| {
                    d.child(div().text_xs().text_color(t.tenue).child(x))
                }),
        )
        .child(
            div()
                .w(px(16.))
                .when(marcado, |d| d.child(ico("check", 14., t.acento))),
        )
}

/// Opción que se puede elegir (marcada con el color de acento).
fn chip_sel(
    t: &Tema,
    id: impl Into<SharedString>,
    texto: impl Into<SharedString>,
    sel: bool,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let hover = t.panel2;
    div()
        .id(id)
        .px_3()
        .h(px(28.))
        .flex()
        .items_center()
        .rounded_md()
        .border_1()
        .text_xs()
        .cursor_pointer()
        .when(sel, |d| {
            d.border_color(t.acento).bg(t.seleccion).text_color(t.texto)
        })
        .when(!sel, |d| {
            d.border_color(t.borde)
                .text_color(t.tenue)
                .hover(move |s| s.bg(hover))
        })
        .child(texto.into())
}

/// − valor +
fn paso(
    t: &Tema,
    id: &'static str,
    valor: String,
    menos: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    mas: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .child(
            icono_boton(t, format!("{id}-menos"), "minus")
                .border_1()
                .border_color(t.borde)
                .on_click(menos),
        )
        .child(div().min_w(px(78.)).text_center().child(valor))
        .child(
            icono_boton(t, format!("{id}-mas"), "plus")
                .border_1()
                .border_color(t.borde)
                .on_click(mas),
        )
}

/// Fila de una ventana de ajustes: etiqueta a la izquierda, control a la derecha.
fn fila(t: &Tema, etiqueta: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_3()
        .min_h(px(34.))
        .child(
            div()
                .w(px(130.))
                .flex_shrink_0()
                .text_color(t.tenue)
                .child(etiqueta),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1()
                .child(control),
        )
}

fn titulo_seccion(t: &Tema, texto: &'static str) -> Div {
    div()
        .pt_3()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.tenue)
        .child(texto)
}

/// Barras con los kbps de cada segundo (la más nueva a la derecha).
fn grafica(t: &Tema, v: &std::collections::VecDeque<f32>, objetivo: f32) -> Div {
    let max = v.iter().copied().fold(objetivo, f32::max).max(1.0);
    let relleno = ui::MUESTRAS_RED.saturating_sub(v.len());
    div()
        .h(px(46.))
        .w_full()
        .p_1()
        .flex()
        .flex_row()
        .items_end()
        .gap(px(1.))
        .rounded_md()
        .bg(t.fondo)
        .children((0..ui::MUESTRAS_RED).map(|i| {
            let k = if i < relleno { 0.0 } else { v[i - relleno] };
            div()
                .flex_1()
                .h(relative((k / max).clamp(0.0, 1.0)))
                .rounded_sm()
                .bg(t.acento)
        }))
}

/// Contenedor de un menú flotante.
fn caja_menu(t: &Tema, ancho: f32) -> Div {
    div()
        .w(px(ancho))
        .p_1()
        .flex()
        .flex_col()
        .rounded_lg()
        .bg(t.panel)
        .border_1()
        .border_color(t.borde)
        .shadow_lg()
        .text_sm()
        // Que el clic dentro del menú no lo cierre.
        .on_mouse_down(
            MouseButton::Left,
            |_: &MouseDownEvent, _: &mut Window, cx: &mut App| cx.stop_propagation(),
        )
}

/// Medidor estéreo: dos barras con degradado verde → amarillo → rojo, tapadas desde el nivel hacia la derecha.
fn medidor(t: &Tema, picos: [f32; 2], mudo: bool) -> Div {
    let barra = |p: f32| {
        let nivel = if mudo {
            0.0
        } else {
            ((obs_core::audio::a_db(p) + 60.0) / 60.0).clamp(0.0, 1.0)
        };
        div()
            .relative()
            .h(px(3.))
            .rounded_full()
            .overflow_hidden()
            .flex()
            .flex_row()
            .child(div().h_full().w(relative(0.7)).bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(rgb(0x22C55E), 0.),
                gpui::linear_color_stop(rgb(0xEAB308), 1.),
            )))
            .child(div().h_full().w(relative(0.3)).bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(rgb(0xEAB308), 0.),
                gpui::linear_color_stop(rgb(0xEF4444), 1.),
            )))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .left(relative(nivel))
                    .bg(t.panel2),
            )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(barra(picos[0]))
        .child(barra(picos[1]))
}

fn db(v: f32) -> String {
    if v <= 0.001 {
        "-∞ dB".into()
    } else {
        format!("{:+.1} dB", 20.0 * v.log10())
    }
}

impl Estudio {
    // ---------- Menús flotantes ----------

    /// Fondo transparente que cierra el menú al tocar fuera, con el menú encima.
    fn capa_emergente(&self, t: &Tema, em: Emergente, cx: &mut Context<Self>) -> AnyElement {
        let fondo = div()
            .id("fondo-emergente")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| this.cerrar_emergente(cx)),
            );
        match em {
            Emergente::Fuentes(p) => {
                // (índice para agregar_tipo, icono, nombre, detalle), en secciones con título.
                type Tipo = (usize, &'static str, &'static str, &'static str);
                let columnas: [&[(&'static str, &[Tipo])]; 2] = [
                    &[
                        (
                            "CAPTURA",
                            &[
                                (0, "monitor", "Pantalla", "Todo lo que se ve en un monitor"),
                                (1, "app-window", "Ventana", "Solo una app"),
                                (2, "video", "Cámara", "Webcam o cámara externa"),
                                (11, "users", "Invitado de Teams", "La ventana de tu reunión"),
                            ],
                        ),
                        (
                            "MATERIAL",
                            &[
                                (
                                    6,
                                    "presentation",
                                    "Presentación",
                                    "PDF, PowerPoint o Keynote",
                                ),
                                (13, "film", "Video", "MP4 o MOV, con su audio"),
                                (3, "image", "Imagen o GIF", "Logos, fondos, GIF animados"),
                                (5, "globe", "Navegador", "Alertas o cualquier página web"),
                            ],
                        ),
                    ],
                    &[
                        (
                            "NOTICIERO",
                            &[
                                (8, "id-card", "Zócalo", "Nombre y cargo del invitado"),
                                (9, "newspaper", "Cintillo", "Titulares que pasan abajo"),
                                (10, "timer", "Temporizador", "Tiempo de cada candidato"),
                                (12, "hourglass", "Pantalla de espera", "«Empezamos en 5:00»"),
                                (16, "chart-column", "Resultados", "Votos o % por candidato"),
                            ],
                        ),
                        (
                            "TEXTO Y CHAT",
                            &[
                                (
                                    7,
                                    "message-square",
                                    "Chat",
                                    "De tu directo de YouTube o Twitch",
                                ),
                                (14, "activity", "Encuesta", "El chat vota con 1, 2, 3…"),
                                (15, "captions", "Subtítulos en vivo", "Tu voz en texto"),
                                (17, "timer", "Reloj", "Hora actual"),
                                (18, "radio", "Tiempo en vivo", "«EN VIVO 1:02:33»"),
                                (4, "type", "Texto", "Títulos y avisos"),
                            ],
                        ),
                    ],
                ];
                let columna = |secciones: &[(&'static str, &[Tipo])], cx: &mut Context<Self>| {
                    let mut d = div().flex_1().flex().flex_col();
                    for (titulo, tipos) in secciones {
                        d = d.child(
                            div()
                                .px_3()
                                .pt_2()
                                .pb_1()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.tenue)
                                .child(*titulo),
                        );
                        for (i, icono, nombre, detalle) in tipos.iter().copied() {
                            d = d.child(
                                item_menu(
                                    t,
                                    format!("tipo-{i}"),
                                    Some(icono),
                                    nombre,
                                    Some(detalle),
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.cerrar_emergente(cx);
                                        this.agregar_tipo(i, cx);
                                    },
                                )),
                            );
                        }
                    }
                    d
                };
                let izquierda = columna(columnas[0], cx);
                let derecha = columna(columnas[1], cx);
                let menu = caja_menu(t, 560.)
                    .child(
                        div()
                            .px_3()
                            .pt_2()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.texto)
                            .child("Agregar a la escena"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .child(izquierda)
                            .child(derecha),
                    );
                fondo
                    .child(
                        anchored()
                            .position(p)
                            .snap_to_window_with_margin(px(8.))
                            .child(menu),
                    )
                    .into_any_element()
            }
            Emergente::Calidad(p) => {
                let actual = self.calidad_actual();
                let menu = caja_menu(t, 330.)
                    .child(
                        div()
                            .px_3()
                            .pt_2()
                            .pb_1()
                            .text_xs()
                            .text_color(t.tenue)
                            .child("Calidad del video"),
                    )
                    .children(ui::CALIDADES.iter().enumerate().map(|(i, c)| {
                        item_menu(
                            t,
                            format!("calidad-{i}"),
                            None,
                            c.0,
                            None,
                            actual == Some(i),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.cerrar_emergente(cx);
                            this.usar_calidad(i, cx);
                        }))
                    }));
                fondo
                    .child(
                        anchored()
                            .position(p)
                            .snap_to_window_with_margin(px(8.))
                            .child(menu),
                    )
                    .into_any_element()
            }
            Emergente::Ajustes => fondo
                .bg(rgba(0x0000_0088))
                .flex()
                .items_center()
                .justify_center()
                .child(self.ventana_ajustes(t, cx))
                .into_any_element(),
            Emergente::Filtros(id) => match self.ventana_filtros(t, id, cx) {
                Some(v) => fondo
                    .bg(rgba(0x0000_0088))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(v)
                    .into_any_element(),
                None => div().into_any_element(),
            },
            Emergente::Prueba => fondo
                .bg(rgba(0x0000_0088))
                .flex()
                .items_center()
                .justify_center()
                .child(self.ventana_prueba(t, cx))
                .into_any_element(),
            Emergente::Estadisticas => fondo
                .child(
                    div()
                        .absolute()
                        .right(px(16.))
                        .bottom(px(38.))
                        .child(self.panel_estadisticas(t)),
                )
                .into_any_element(),
            Emergente::AcercaDe => {
                let hover = t.panel2;
                fondo
                    .bg(rgba(0x0000_0088))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        caja_menu(t, 420.)
                            .p_6()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .w(px(56.))
                                    .h(px(56.))
                                    .rounded_xl()
                                    .bg(t.acento)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(ico("radio", 30., rgb(0xFFFFFF))),
                            )
                            .child(
                                div()
                                    .pt_2()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .child(obs_core::NOMBRE_APP),
                            )
                            .child(
                                div().text_color(t.tenue).child(format!(
                                    "Versión {}",
                                    self.actualizador.version_actual()
                                )),
                            )
                            .child(
                                div().text_xs().text_color(t.tenue).text_center().child(
                                    "Streaming nativo: captura, composición y H.264 en la GPU.",
                                ),
                            )
                            .child(
                                div()
                                    .id("licencia-iconos")
                                    .mt_2()
                                    .w_full()
                                    .max_h(px(120.))
                                    .overflow_y_scroll()
                                    .p_2()
                                    .rounded_md()
                                    .bg(t.fondo)
                                    .text_xs()
                                    .text_color(t.tenue)
                                    .child(crate::iconos::LICENCIA),
                            )
                            .child(
                                div()
                                    .id("cerrar-acerca")
                                    .mt_2()
                                    .px_4()
                                    .py_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(t.borde)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover))
                                    .child("Cerrar")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.cerrar_emergente(cx)),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    fn pie_listo(&self, t: &Tema, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = t.panel2;
        div().pt_4().flex().flex_row().justify_end().child(
            div()
                .id("listo")
                .px_4()
                .py_1()
                .rounded_md()
                .bg(t.acento)
                .text_color(t.sobre_acento)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child("Listo")
                .on_click(cx.listener(|this, _, _, cx| this.cerrar_emergente(cx))),
        )
    }

    fn ventana_ajustes(&self, t: &Tema, cx: &mut Context<Self>) -> Div {
        use obs_core::proyecto::Transicion;
        let a = &self.proyecto.ajustes;
        let actual = self.calidad_actual();
        let calidades = ui::CALIDADES.iter().enumerate().map(|(i, c)| {
            let corto: String = c.0.split(" · ").take(2).collect::<Vec<_>>().join(" · ");
            chip_sel(t, format!("cal-{i}"), corto, actual == Some(i)).on_click(cx.listener(
                move |this, _, _, cx| {
                    let c = ui::CALIDADES[i];
                    this.ajuste_video(cx, |a| {
                        a.ancho = c.1;
                        a.alto = c.2;
                        a.fps = c.3;
                        a.bitrate_kbps = c.4;
                        a.bitrate_vertical_kbps = c.4 * 3 / 4;
                    })
                },
            ))
        });
        let audio = [96u32, 128, 160, 192, 256].map(|k| {
            chip_sel(
                t,
                format!("aac-{k}"),
                format!("{k} kbps"),
                a.audio_kbps == k,
            )
            .on_click(
                cx.listener(move |this, _, _, cx| this.ajuste_video(cx, |a| a.audio_kbps = k)),
            )
        });
        let transiciones = [
            (Transicion::Corte, "Corte"),
            (Transicion::Fundido, "Fundido"),
            (Transicion::Stinger, "Stinger"),
        ]
        .map(|(tr, n)| {
            chip_sel(t, format!("tr-{n}"), n, a.transicion == tr).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.proyecto.ajustes.transicion = tr;
                    this.cambio(cx);
                },
            ))
        });
        let fundido = a.transicion != Transicion::Corte;
        let con_stinger = a.transicion == Transicion::Stinger;
        let nombre_stinger = a
            .stinger_ruta
            .as_deref()
            .and_then(|r| std::path::Path::new(r).file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Ninguno".into());
        let error_stinger = self.motor.as_ref().and_then(|m| m.error_stinger());
        let retrasos = [0u32, 5, 10, 20, 30].map(|s| {
            chip_sel(
                t,
                format!("ret-{s}"),
                if s == 0 {
                    "Sin".to_string()
                } else {
                    format!("{s} s")
                },
                a.retraso_s == s,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.proyecto.ajustes.retraso_s = s;
                this.cambio(cx);
            }))
        });
        let duraciones = [150u32, 300, 500, 1000].map(|ms| {
            chip_sel(
                t,
                format!("ms-{ms}"),
                format!("{ms} ms"),
                a.transicion_ms == ms,
            )
            .when(!fundido, |d| d.opacity(0.4))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.proyecto.ajustes.transicion_ms = ms;
                this.cambio(cx);
            }))
        });
        let temas = [
            (TemaProyecto::Oscuro, "Oscuro"),
            (TemaProyecto::Crema, "Crema"),
        ]
        .map(|(tm, n)| {
            chip_sel(t, format!("tema-{n}"), n, a.tema == tm).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.proyecto.ajustes.tema = tm;
                    this.cambio(cx);
                },
            ))
        });
        let carpeta = crate::almacen::carpeta_grabaciones(&self.proyecto)
            .display()
            .to_string();
        let mic = self
            .motor
            .as_ref()
            .and_then(|m| m.nombre_microfono())
            .unwrap_or_else(|| "Ninguno".into());
        caja_menu(t, 560.)
            .p_5()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child("Ajustes"),
            )
            .child(titulo_seccion(t, "VIDEO"))
            .child(fila(
                t,
                "Calidad",
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_1()
                    .children(calidades),
            ))
            .child(fila(
                t,
                "Bitrate",
                paso(
                    t,
                    "bitrate",
                    format!("{} kbps", a.bitrate_kbps),
                    cx.listener(|this, _, _, cx| {
                        this.ajuste_video(cx, |a| {
                            a.bitrate_kbps = a.bitrate_kbps.saturating_sub(500).max(1000);
                            a.bitrate_vertical_kbps = a.bitrate_kbps * 3 / 4;
                        })
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.ajuste_video(cx, |a| {
                            a.bitrate_kbps = (a.bitrate_kbps + 500).min(20000);
                            a.bitrate_vertical_kbps = a.bitrate_kbps * 3 / 4;
                        })
                    }),
                ),
            ))
            .child(titulo_seccion(t, "AUDIO"))
            .child(fila(
                t,
                "Bitrate AAC",
                div().flex().flex_row().gap_1().children(audio),
            ))
            .child(fila(
                t,
                "Micrófono",
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().truncate().max_w(px(220.)).child(mic))
                    .child(
                        chip_sel(t, "cambiar-mic", "Cambiar…", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.cerrar_emergente(cx);
                                this.pedir_microfono();
                            },
                        )),
                    ),
            ))
            .child(titulo_seccion(t, "ESCENAS"))
            .child(fila(
                t,
                "Transición",
                div().flex().flex_row().gap_1().children(transiciones),
            ))
            .child(fila(
                t,
                "Duración",
                div().flex().flex_row().gap_1().children(duraciones),
            ))
            .when(con_stinger, |d| {
                d.child(fila(
                    t,
                    "Video del stinger",
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(div().truncate().max_w(px(200.)).text_xs().child(nombre_stinger))
                        .child(chip_sel(t, "elegir-stinger", "Elegir…", false).on_click(
                            cx.listener(|this, _, _, cx| this.elegir_stinger(cx)),
                        )),
                ))
                .child(fila(
                    t,
                    "Cambia la escena a los",
                    paso(
                        t,
                        "corte-stinger",
                        format!("{:.1} s", a.stinger_corte_ms as f32 / 1000.0).replace('.', ","),
                        cx.listener(|this, _, _, cx| {
                            let a = &mut this.proyecto.ajustes;
                            a.stinger_corte_ms = a.stinger_corte_ms.saturating_sub(100);
                            this.cambio(cx);
                        }),
                        cx.listener(|this, _, _, cx| {
                            let a = &mut this.proyecto.ajustes;
                            a.stinger_corte_ms = (a.stinger_corte_ms + 100).min(10_000);
                            this.cambio(cx);
                        }),
                    ),
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(t.tenue)
                        .pb_2()
                        .child(match &error_stinger {
                            Some(e) => format!("No se puede usar el stinger: {e}. Mientras tanto se usa el fundido."),
                            None => "MOV con transparencia (ProRes 4444 o HEVC con alfa) pasa por encima de la escena; un MP4 normal tapa toda la pantalla. Elige el momento en que el stinger tapa todo.".into(),
                        }),
                )
            })
            .child(titulo_seccion(t, "TRANSMISIÓN"))
            .child(fila(
                t,
                "Retraso de seguridad",
                div().flex().flex_row().gap_1().children(retrasos),
            ))
            .child(
                div()
                    .text_xs()
                    .text_color(t.tenue)
                    .pb_2()
                    .child("Se aplica al empezar a transmitir (la grabación no se retrasa). Si alguien dice algo que no debe salir, aprieta «Tapar» (⌘⇧T): lo que todavía no salió se borra y la transmisión sigue."),
            )
            .child(titulo_seccion(t, "GRABACIONES"))
            .child(fila(
                t,
                "Carpeta",
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().truncate().max_w(px(230.)).text_xs().child(carpeta))
                    .child(chip_sel(t, "cambiar-carpeta", "Cambiar…", false).on_click(
                        cx.listener(|this, _, _, cx| this.elegir_carpeta_grabaciones(cx)),
                    ))
                    .child(
                        chip_sel(t, "abrir-carpeta", "Abrir", false)
                            .on_click(cx.listener(|this, _, _, cx| this.abrir_grabaciones(cx))),
                    ),
            ))
            .child(titulo_seccion(t, "RENDIMIENTO"))
            .child(fila(
                t,
                "Vista previa",
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        interruptor(t, "vista-previa", a.vista_previa).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.proyecto.ajustes.vista_previa =
                                    !this.proyecto.ajustes.vista_previa;
                                this.cambio(cx);
                                this.refrescar_lienzos(cx);
                            },
                        )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.tenue)
                            .child("Apagarla ahorra CPU durante la transmisión"),
                    ),
            ))
            .child(fila(
                t,
                "GPU",
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .child(
                                chip_sel(
                                    t,
                                    "gpu-int",
                                    "Integrada (menos calor, menos fluida)",
                                    !a.gpu_dedicada,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.elegir_gpu(false, cx))),
                            )
                            .child(
                                chip_sel(
                                    t,
                                    "gpu-ded",
                                    "Dedicada AMD (recomendada)",
                                    a.gpu_dedicada,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.elegir_gpu(true, cx))),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.tenue)
                            .child("Se aplica al volver a abrir la app."),
                    ),
            ))
            .child(titulo_seccion(t, "APARIENCIA"))
            .child(fila(
                t,
                "Tema",
                div().flex().flex_row().gap_1().children(temas),
            ))
            .child(self.pie_listo(t, cx))
    }

    fn ventana_filtros(&self, t: &Tema, id: u64, cx: &mut Context<Self>) -> Option<Div> {
        let c = self.proyecto.escena().capas.iter().find(|c| c.id == id)?;
        let f = c.filtros;
        let lados: [(&'static str, &'static str); 4] = [
            ("Izquierda", "rec-izq"),
            ("Arriba", "rec-arr"),
            ("Derecha", "rec-der"),
            ("Abajo", "rec-aba"),
        ];
        let recortes = lados.iter().enumerate().map(|(k, &(nombre, ident))| {
            fila(
                t,
                nombre,
                paso(
                    t,
                    ident,
                    format!("{:.0} %", f.recorte[k] * 100.0),
                    cx.listener(move |this, _, _, cx| {
                        this.filtros_de(id, cx, |f| f.recorte[k] = (f.recorte[k] - 0.02).max(0.0))
                    }),
                    cx.listener(move |this, _, _, cx| {
                        this.filtros_de(id, cx, |f| f.recorte[k] = (f.recorte[k] + 0.02).min(0.45))
                    }),
                ),
            )
        });
        let formas = [
            (Forma::Rectangulo, "Normal"),
            (Forma::Redondeada, "Redondeada"),
            (Forma::Circulo, "Círculo"),
        ]
        .map(|(fo, n)| {
            chip_sel(t, format!("forma-{n}"), n, f.forma == fo).on_click(
                cx.listener(move |this, _, _, cx| this.filtros_de(id, cx, |f| f.forma = fo)),
            )
        });
        let colores_borde: [(&'static str, u32); 5] = [
            ("Blanco", 0xFFFFFF),
            ("Negro", 0x111418),
            ("Rojo", 0xC8102E),
            ("Azul", 0x0A3D91),
            ("Amarillo", 0xF2C200),
        ];
        let chips_borde = colores_borde.map(|(n, col)| {
            div()
                .id(SharedString::from(format!("borde-{n}")))
                .w(px(22.))
                .h(px(22.))
                .rounded_full()
                .border_2()
                .border_color(if f.borde_color == col {
                    t.acento
                } else {
                    t.borde
                })
                .bg(rgb(col))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.filtros_de(id, cx, |f| {
                        f.borde_color = col;
                        if f.borde <= 0.0 {
                            f.borde = 6.0;
                        }
                    })
                }))
        });
        let colores: [(&'static str, u32); 3] = [
            ("Verde", 0x00B140),
            ("Verde vivo", 0x00FF00),
            ("Azul", 0x0047BB),
        ];
        let chips_color = colores.map(|(n, col)| {
            chip_sel(t, format!("col-{col}"), n, f.croma_color == col)
                .gap_2()
                .child(div().w(px(10.)).h(px(10.)).rounded_full().bg(rgb(col)))
                .flex_row_reverse()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.filtros_de(id, cx, |f| {
                        f.croma = true;
                        f.croma_color = col;
                    })
                }))
        });
        Some(
            caja_menu(t, 480.)
                .p_5()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child("Filtros"),
                )
                .child(div().text_xs().text_color(t.tenue).child(c.nombre.clone()))
                .child(titulo_seccion(t, "IMAGEN"))
                .child(fila(
                    t,
                    "Espejo",
                    interruptor(t, "f-espejo", f.espejo).on_click(cx.listener(
                        move |this, _, _, cx| this.filtros_de(id, cx, |f| f.espejo = !f.espejo),
                    )),
                ))
                .child(titulo_seccion(t, "FORMA Y BORDE"))
                .child(fila(
                    t,
                    "Forma",
                    div().flex().flex_row().gap_1().children(formas),
                ))
                .child(fila(
                    t,
                    "Borde",
                    paso(
                        t,
                        "borde",
                        if f.borde <= 0.0 {
                            "Sin".to_string()
                        } else {
                            format!("{:.0} px", f.borde)
                        },
                        cx.listener(move |this, _, _, cx| {
                            this.filtros_de(id, cx, |f| f.borde = (f.borde - 2.0).max(0.0))
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.filtros_de(id, cx, |f| f.borde = (f.borde + 2.0).min(40.0))
                        }),
                    ),
                ))
                .child(fila(
                    t,
                    "Color del borde",
                    div().flex().flex_row().gap_2().children(chips_borde),
                ))
                .child(titulo_seccion(t, "RECORTE"))
                .children(recortes)
                .child(titulo_seccion(t, "QUITAR FONDO (CROMA)"))
                .child(fila(
                    t,
                    "Activado",
                    interruptor(t, "f-croma", f.croma).on_click(cx.listener(
                        move |this, _, _, cx| this.filtros_de(id, cx, |f| f.croma = !f.croma),
                    )),
                ))
                .child(fila(
                    t,
                    "Color",
                    div().flex().flex_row().gap_1().children(chips_color),
                ))
                .child(fila(
                    t,
                    "Similitud",
                    paso(
                        t,
                        "similitud",
                        format!("{:.0}", f.croma_similitud * 100.0),
                        cx.listener(move |this, _, _, cx| {
                            this.filtros_de(id, cx, |f| {
                                f.croma_similitud = (f.croma_similitud - 0.05).max(0.05)
                            })
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.filtros_de(id, cx, |f| {
                                f.croma_similitud = (f.croma_similitud + 0.05).min(0.95)
                            })
                        }),
                    ),
                ))
                .child(fila(
                    t,
                    "Suavidad",
                    paso(
                        t,
                        "suavidad",
                        format!("{:.0}", f.croma_suavidad * 100.0),
                        cx.listener(move |this, _, _, cx| {
                            this.filtros_de(id, cx, |f| {
                                f.croma_suavidad = (f.croma_suavidad - 0.02).max(0.0)
                            })
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.filtros_de(id, cx, |f| {
                                f.croma_suavidad = (f.croma_suavidad + 0.02).min(0.5)
                            })
                        }),
                    ),
                ))
                .child(
                    div()
                        .pt_4()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .child(
                            chip_sel(t, "f-reset", "Quitar todos los filtros", false).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.filtros_de(id, cx, |f| *f = Default::default())
                                }),
                            ),
                        )
                        .child(self.pie_listo(t, cx)),
                ),
        )
    }

    fn panel_estadisticas(&self, t: &Tema) -> Div {
        let (fps, ms, perdidos) = self
            .motor
            .as_ref()
            .map(|m| {
                (
                    m.estado().fps_real.load(Ordering::Relaxed),
                    m.estado().ms_frame.load(Ordering::Relaxed),
                    m.estado().frames_perdidos.load(Ordering::Relaxed),
                )
            })
            .unwrap_or_default();
        let (cpu, mb) = self
            .uso
            .lock()
            .map(|u| (u.cpu_app, u.ram_app_mb))
            .unwrap_or_default();
        let a = &self.proyecto.ajustes;
        let destinos: Vec<Div> = self
            .proyecto
            .destinos
            .iter()
            .filter_map(|d| {
                let v = self.velocidad.get(&d.id)?;
                let objetivo = match d.lienzo {
                    Lienzo::Horizontal => a.bitrate_kbps,
                    Lienzo::Vertical => a.bitrate_vertical_kbps,
                } as f32
                    + a.audio_kbps as f32;
                let actual = v.back().copied().unwrap_or(0.0);
                let promedio = if v.is_empty() {
                    0.0
                } else {
                    v.iter().sum::<f32>() / v.len() as f32
                };
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .pt_2()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .child(
                                    div()
                                        .flex_1()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(d.nombre.clone()),
                                )
                                .child(div().text_xs().text_color(t.tenue).child(format!(
                                    "{:.1} Mbps · promedio {:.1}",
                                    actual / 1000.0,
                                    promedio / 1000.0
                                ))),
                        )
                        .child(grafica(t, v, objetivo)),
                )
            })
            .collect();
        let vacio = destinos.is_empty();
        caja_menu(t, 380.)
            .p_4()
            .gap_1()
            .child(div().font_weight(FontWeight::BOLD).child("Estadísticas"))
            .child(fila(t, "Video", format!("{fps} fps · {ms} ms/frame")))
            .child(fila(t, "Frames perdidos", format!("{perdidos}")))
            .child(fila(t, "App", format!("CPU {cpu:.1} % · {mb} MB")))
            .when(vacio, |d| {
                d.child(
                    div()
                        .pt_2()
                        .text_xs()
                        .text_color(t.tenue)
                        .child("Transmite para ver la velocidad de envío a cada destino."),
                )
            })
            .children(destinos)
    }

    // ---------- Barra de título ----------

    fn barra_titulo(&self, t: &Tema, cx: &Oyente) -> impl IntoElement {
        let escena = self.proyecto.escena().nombre.clone();
        let vertical = self.proyecto.ajustes.vertical_activo;
        let lista = match &self.estado_upd {
            EstadoUpd::Lista(v) => Some(v.clone()),
            _ => None,
        };
        let pestana = |id: &'static str, icono: &'static str, texto: &'static str, activo: bool| {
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
                .gap_2()
                .child(ico(icono, 13., if activo { t.texto } else { t.tenue }))
                .child(texto)
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(46.))
            .flex_shrink_0()
            // En macOS deja lugar a los semáforos.
            .pl(px(if cfg!(target_os = "macos") { 86. } else { 12. }))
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
                        .on_click(
                            cx.listener(|this, _, _, _| this.actualizador.reiniciar_y_aplicar()),
                        ),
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
                    .child(pestana("t-h", "rectangle-horizontal", "Horizontal", true))
                    .child(
                        pestana("t-v", "rectangle-vertical", "Vertical", vertical)
                            .on_click(cx.listener(|this, _, _, cx| this.alternar_vertical(cx))),
                    ),
            )
            .child(
                icono_boton(t, "deshacer", "undo-2")
                    .when(!self.historial.puede_deshacer(), |d| d.opacity(0.35))
                    .on_click(cx.listener(|this, _, _, cx| this.deshacer(cx))),
            )
            .child(
                icono_boton(t, "rehacer", "redo-2")
                    .when(!self.historial.puede_rehacer(), |d| d.opacity(0.35))
                    .on_click(cx.listener(|this, _, _, cx| this.rehacer(cx))),
            )
            .when(
                self.motor
                    .as_ref()
                    .map(|m| m.retraso_en_curso() > 0)
                    .unwrap_or(false),
                |d| {
                    d.child(
                        div()
                            .id("boton-tapar")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .h(px(26.))
                            .rounded_md()
                            .bg(rgb(0xC8102E))
                            .text_color(rgb(0xFFFFFF))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .cursor_pointer()
                            .child(ico("eye-off", 14., rgb(0xFFFFFF)))
                            .child(format!(
                                "Tapar ({} s)",
                                self.motor
                                    .as_ref()
                                    .map(|m| m.retraso_en_curso())
                                    .unwrap_or(0)
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.tapar(cx))),
                    )
                },
            )
            .when(self.hay_chat(), |d| {
                d.child(
                    div()
                        .id("boton-chat")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .h(px(26.))
                        .rounded_md()
                        .border_1()
                        .border_color(t.borde)
                        .text_xs()
                        .cursor_pointer()
                        .when(self.panel_chat, |d| d.bg(t.seleccion))
                        .child(ico("message-square", 14., t.tenue))
                        .child("Chat")
                        .on_click(cx.listener(|this, _, _, cx| this.alternar_panel_chat(cx))),
                )
            })
            .child(
                div()
                    .id("proyector")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .h(px(26.))
                    .rounded_md()
                    .border_1()
                    .border_color(t.borde)
                    .text_xs()
                    .cursor_pointer()
                    .when(self.proyector.is_some(), |d| d.bg(t.seleccion))
                    .child(ico("cast", 14., t.tenue))
                    .child("Proyector")
                    .on_click(cx.listener(|this, _, _, cx| this.alternar_proyector(cx))),
            )
            .child(icono_boton(t, "ajustes", "settings").on_click(
                cx.listener(|this, _, _, cx| this.abrir_emergente(Emergente::Ajustes, cx)),
            ))
            .child(
                icono_boton(
                    t,
                    "tema",
                    match self.proyecto.ajustes.tema {
                        TemaProyecto::Oscuro => "moon",
                        TemaProyecto::Crema => "sun",
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| this.alternar_tema(cx))),
            )
    }

    // ---------- Lienzos ----------

    fn zona_lienzos(&self, t: &Tema, cx: &Oyente) -> Div {
        let vertical = self.proyecto.ajustes.vertical_activo;
        let sin_permiso = self.permiso_pantalla != Permiso::Concedido;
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
            .children(self.temporizadores().into_iter().map(|(capa, id, seg, etiqueta, corre, ms)| {
                let accion = move |a: fn() -> AccionReloj| {
                    cx.listener(move |this: &mut Estudio, _: &ClickEvent, _, cx| {
                        this.controlar_temporizador(id, seg, a(), cx)
                    })
                };
                let color = if ms <= 0 {
                    t.vivo
                } else if ms <= 10_000 {
                    t.aviso
                } else {
                    t.texto
                };
                div()
                    .flex()
                    .flex_row()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .child(ico("timer", 14., t.tenue))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.tenue)
                            .max_w(px(200.))
                            .truncate()
                            .child(if etiqueta.is_empty() { "Temporizador".to_string() } else { etiqueta }),
                    )
                    .child(
                        div()
                            .min_w(px(64.))
                            .text_center()
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .child(formato_tiempo(ms)),
                    )
                    .child(
                        chip_sel(t, format!("reloj-alt-{capa}"), if corre { "Pausar" } else { "Iniciar" }, corre)
                            .on_click(accion(|| AccionReloj::Alternar)),
                    )
                    .child(chip_sel(t, format!("reloj-menos-{capa}"), "−30 s", false).on_click(accion(|| AccionReloj::Sumar(-30))))
                    .child(chip_sel(t, format!("reloj-mas-{capa}"), "+30 s", false).on_click(accion(|| AccionReloj::Sumar(30))))
                    .child(chip_sel(t, format!("reloj-rei-{capa}"), "Reiniciar", false).on_click(accion(|| AccionReloj::Reiniciar)))
            }))
            .children(self.videos().into_iter().map(|(capa, ruta, nombre, e)| {
                let accion = |a: AccionVideo| {
                    let ruta = ruta.clone();
                    cx.listener(move |this: &mut Estudio, _: &ClickEvent, _, cx| {
                        this.controlar_video(&ruta, a, cx)
                    })
                };
                div()
                    .flex()
                    .flex_row()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .child(ico("film", 14., t.tenue))
                    .child(div().text_xs().text_color(t.tenue).max_w(px(200.)).truncate().child(nombre))
                    .child(
                        icono_boton(t, format!("video-alt-{capa}"), if e.reproduciendo { "pause" } else { "play" })
                            .border_1()
                            .border_color(t.borde)
                            .on_click(accion(AccionVideo::Alternar)),
                    )
                    .child(chip_sel(t, format!("video-menos-{capa}"), "−10 s", false).on_click(accion(AccionVideo::Saltar(-10))))
                    .child(
                        div()
                            .min_w(px(96.))
                            .text_center()
                            .font_weight(FontWeight::BOLD)
                            .child(format!(
                                "{} / {}",
                                formato_tiempo(e.posicion_ms as i64),
                                formato_tiempo(e.duracion_ms as i64)
                            )),
                    )
                    .child(chip_sel(t, format!("video-mas-{capa}"), "+10 s", false).on_click(accion(AccionVideo::Saltar(10))))
                    .child(
                        icono_boton(t, format!("video-rei-{capa}"), "rotate-ccw")
                            .border_1()
                            .border_color(t.borde)
                            .on_click(accion(AccionVideo::Reiniciar)),
                    )
                    .child(chip_sel(t, format!("video-bucle-{capa}"), "Repetir", e.bucle).on_click(accion(AccionVideo::Bucle)))
                    .child(
                        chip_sel(t, format!("video-oir-{capa}"), "Oír en el Mac", e.escuchar)
                            .on_click(accion(AccionVideo::Escuchar)),
                    )
            }))
            .when_some(self.estado_presentacion(), |d, (pag, total, nombre)| {
                d.child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_center()
                        .items_center()
                        .gap_2()
                        .child(ico("presentation", 14., t.tenue))
                        .child(div().text_xs().text_color(t.tenue).max_w(px(240.)).truncate().child(nombre))
                        .child(
                            icono_boton(t, "pag-ant", "chevron-left")
                                .border_1()
                                .border_color(t.borde)
                                .on_click(cx.listener(|this, _, _, cx| this.pagina(-1, cx))),
                        )
                        .child(div().min_w(px(90.)).text_center().child(if total > 0 {
                            format!("Página {pag} / {total}")
                        } else {
                            format!("Página {pag}")
                        }))
                        .child(
                            icono_boton(t, "pag-sig", "chevron-right")
                                .border_1()
                                .border_color(t.borde)
                                .on_click(cx.listener(|this, _, _, cx| this.pagina(1, cx))),
                        ),
                )
            })
    }

    fn lienzo(&self, lienzo: Lienzo, t: &Tema, cx: &Oyente) -> Div {
        let clave: &'static str = match lienzo {
            Lienzo::Horizontal => "preview_h",
            Lienzo::Vertical => "preview_v",
        };
        let frame = self
            .motor
            .as_ref()
            .and_then(|m| crate::plataforma::cuadro(&m.vista(lienzo)));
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
                    let (w, h) = obs_core::escenario::vertical(a);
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
                    .when(lienzo == Lienzo::Horizontal, |d| {
                        d.child(punto(if en_vivo { t.vivo } else { t.acento }))
                    })
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(lienzo == Lienzo::Vertical, |d| {
                                d.text_color(t.tenue).font_weight(FontWeight::NORMAL)
                            })
                            .child(titulo),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.tenue)
                            .opacity(0.6)
                            .child(medida),
                    ),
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
                        _ if !self.proyecto.ajustes.vista_previa => d.child(
                            div()
                                .absolute()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(t.tenue)
                                .child("Vista previa apagada (la transmisión sigue igual)"),
                        ),
                        Some(c) => d.child(c),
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

    fn barra_colocar(&self, t: &Tema, cx: &Oyente) -> impl IntoElement {
        let vertical = self.proyecto.ajustes.vertical_activo;
        let fila = |lienzo: Lienzo, nombre: &'static str, cx: &Oyente| {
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
                    chip(t, format!("pos-{nombre}-{op}"), *texto)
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

    /// Panel del chat: los mensajes (clic = mostrar en pantalla) y la encuesta.
    fn panel_del_chat(&self, t: &Tema, cx: &Oyente) -> Div {
        let mut lista = div()
            .id("lista-chat")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .p_2();
        if self.chat.is_empty() {
            lista = lista.child(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(t.tenue)
                    .child("Aquí aparecen los mensajes del chat de tu directo. Haz clic en uno para mostrarlo en pantalla."),
            );
        }
        // El más nuevo arriba.
        let resalte = t.panel2;
        for (i, m) in self.chat.iter().enumerate().rev().take(60) {
            lista = lista.child(
                div()
                    .id(SharedString::from(format!("msg-{i}-{}", m.id)))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(resalte))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.acento)
                                    .truncate()
                                    .child(m.autor.clone()),
                            )
                            .when_some(m.monto.clone(), |d, monto| {
                                d.child(
                                    div()
                                        .px_1()
                                        .rounded_sm()
                                        .bg(t.aviso)
                                        .text_color(rgb(0x111418))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .child(monto),
                                )
                            }),
                    )
                    .child(div().text_sm().child(m.texto.clone()))
                    .on_click(
                        cx.listener(move |this: &mut Estudio, _: &ClickEvent, _, cx| {
                            this.mostrar_comentario(i, cx)
                        }),
                    ),
            );
        }
        let mut cabeza = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(t.borde)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(ico("message-square", 14., t.tenue))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Chat en vivo"),
                    )
                    .child(
                        chip_sel(t, "nueva-encuesta", "Encuesta…", false)
                            .on_click(cx.listener(|this, _, _, _| this.pedir_encuesta())),
                    ),
            );
        if let Some(autor) = self.comentario_visible() {
            cabeza = cabeza.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .child(ico("eye", 14., t.vivo))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(format!("En pantalla: {autor}")),
                    )
                    .child(
                        chip_sel(t, "quitar-comentario", "Quitar", false)
                            .on_click(cx.listener(|this, _, _, cx| this.quitar_comentario(cx))),
                    ),
            );
        }
        if let Some((pregunta, opciones, abierta, visible)) = self.estado_encuesta() {
            let total: u32 = opciones.iter().map(|o| o.1).sum();
            let mut bloque = div()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_md()
                .bg(t.panel2)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .child(pregunta),
                );
            for (i, (nombre, v)) in opciones.into_iter().enumerate() {
                let pct = (v * 100).checked_div(total).unwrap_or(0);
                bloque = bloque.child(
                    div()
                        .flex()
                        .flex_row()
                        .text_xs()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(format!("{}. {nombre}", i + 1)),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(format!("{pct} % ({v})")),
                        ),
                );
            }
            bloque = bloque.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_1()
                    .pt_1()
                    .child(
                        chip_sel(
                            t,
                            "enc-abrir",
                            if abierta {
                                "Cerrar votación"
                            } else {
                                "Reabrir"
                            },
                            !abierta,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.controlar_encuesta(0, cx))),
                    )
                    .child(
                        chip_sel(t, "enc-cero", "A cero", false)
                            .on_click(cx.listener(|this, _, _, cx| this.controlar_encuesta(1, cx))),
                    )
                    .child(
                        chip_sel(
                            t,
                            "enc-ver",
                            if visible { "Ocultar" } else { "Mostrar" },
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.controlar_encuesta(2, cx))),
                    ),
            );
            cabeza = cabeza.child(bloque);
        }
        div()
            .w(px(320.))
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(t.borde)
            .bg(t.panel)
            .child(cabeza)
            .child(lista)
    }

    fn dock(&self, t: &Tema, cx: &Oyente) -> impl IntoElement {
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

    fn col_escenas(&self, t: &Tema, cx: &Oyente) -> Div {
        let activa = self.proyecto.escena_activa;
        let acciones = vec![
            icono_boton(t, "add-esc", "plus")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.proyecto.agregar_escena();
                    this.seleccion = None;
                    this.cambio(cx);
                }))
                .into_any_element(),
            icono_boton(t, "dup-esc", "copy-plus")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.proyecto.duplicar_escena(activa);
                    this.seleccion = None;
                    this.cambio(cx);
                }))
                .into_any_element(),
            icono_boton(t, "ren-esc", "pencil")
                .on_click(cx.listener(move |this, _, _, _| this.pedir_renombrar_escena(activa)))
                .into_any_element(),
            icono_boton(t, "del-esc", "trash-2")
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
                    .gap_3()
                    .mx_2()
                    .px_3()
                    .h(px(34.))
                    .rounded_lg()
                    .cursor_pointer()
                    .when(sel, |d| d.bg(t.seleccion))
                    .when(!sel, |d| d.hover(move |s| s.bg(hover)))
                    .map(|d| {
                        if e.pausa {
                            d.child(ico("coffee", 13., if sel { t.acento } else { t.tenue }))
                        } else {
                            d.child(
                                punto(if sel { t.acento } else { t.borde })
                                    .w(px(6.))
                                    .h(px(6.)),
                            )
                        }
                    })
                    .child(div().flex_1().truncate().child(e.nombre.clone()))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        if ev.click_count() >= 2 {
                            this.pedir_renombrar_escena(i);
                        } else if this.proyecto.escena_activa != i {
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

    fn col_fuentes(&self, t: &Tema, cx: &Oyente) -> Div {
        let sel = self.seleccion;
        let fuente_sel = sel
            .and_then(|id| self.proyecto.escena().capas.iter().find(|c| c.id == id))
            .map(|c| &c.fuente);
        let es_texto = matches!(fuente_sel, Some(Fuente::Texto { .. }));
        let es_navegador = matches!(fuente_sel, Some(Fuente::Navegador { .. }));
        let grafico = match fuente_sel {
            Some(Fuente::Zocalo { .. }) => Some(ui::Grafico::Zocalo),
            Some(Fuente::Cintillo { .. }) => Some(ui::Grafico::Cintillo),
            Some(Fuente::Temporizador { .. }) => Some(ui::Grafico::Temporizador),
            Some(Fuente::Cuenta { .. }) => Some(ui::Grafico::Cuenta),
            Some(Fuente::Resultados { .. }) => Some(ui::Grafico::Resultados),
            Some(Fuente::Reloj { .. }) => Some(ui::Grafico::Reloj),
            _ => None,
        };
        let atenuar = |b: Stateful<Div>| b.when(sel.is_none(), |d| d.opacity(0.35));
        let acciones = vec![
            icono_boton(t, "add-fuente", "plus")
                .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                    this.abrir_emergente(Emergente::Fuentes(ev.position()), cx)
                }))
                .into_any_element(),
            atenuar(icono_boton(t, "up", "arrow-up"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(id) = this.seleccion {
                        this.proyecto.mover_capa(id, 1);
                        this.cambio(cx);
                    }
                }))
                .into_any_element(),
            atenuar(icono_boton(t, "down", "arrow-down"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(id) = this.seleccion {
                        this.proyecto.mover_capa(id, -1);
                        this.cambio(cx);
                    }
                }))
                .into_any_element(),
            atenuar(icono_boton(t, "filtros", "sliders-horizontal"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(id) = this.seleccion {
                        this.abrir_emergente(Emergente::Filtros(id), cx)
                    }
                }))
                .into_any_element(),
            atenuar(icono_boton(t, "ren", "pencil"))
                .on_click(cx.listener(move |this, _, _, _| {
                    if let Some(id) = this.seleccion {
                        if let Some(g) = grafico {
                            this.pedir_grafico(g, Some(id))
                        } else if es_texto {
                            this.pedir_texto(Some(id))
                        } else if es_navegador {
                            this.pedir_navegador(Some(id))
                        } else {
                            this.pedir_renombrar_capa(id)
                        }
                    }
                }))
                .into_any_element(),
            atenuar(icono_boton(t, "del", "trash-2"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(id) = this.seleccion.take() {
                        this.proyecto.quitar_capa(id);
                        this.cambio(cx);
                    }
                }))
                .into_any_element(),
        ];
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
                    .when(es_sel, |d| d.bg(t.seleccion))
                    .when(!es_sel, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        this.seleccion = Some(id);
                        if ev.click_count() >= 2 {
                            this.pedir_renombrar_capa(id);
                        }
                        this.refrescar(cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(ico(
                                icono_fuente(&c.fuente),
                                15.,
                                if es_sel { t.acento } else { t.tenue },
                            ))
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
                                    format!("lock-{id}"),
                                    if c.bloqueada { "lock" } else { "lock-open" },
                                )
                                .when(!c.bloqueada, |d| d.opacity(0.45))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if let Some(c) = this.proyecto.capa_mut(id) {
                                            c.bloqueada = !c.bloqueada;
                                        }
                                        this.cambio(cx);
                                    },
                                )),
                            )
                            .child(
                                icono_boton(
                                    t,
                                    format!("vis-{id}"),
                                    if c.visible { "eye" } else { "eye-off" },
                                )
                                .when(!c.visible, |d| d.opacity(0.45))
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
                    d.child(div().px_4().text_xs().text_color(t.tenue).child(
                        "Toca + para agregar una pantalla, ventana, cámara, imagen o texto.",
                    ))
                })
                .children(filas),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn canal(
        &self,
        t: &Tema,
        cual: &'static str,
        nombre: &'static str,
        detalle: AnyElement,
        picos: [f32; 2],
        vol: f32,
        mudo: bool,
        cx: &Oyente,
    ) -> impl IntoElement {
        let medidas = self.medidas.clone();
        let icono = match (cual == "vol_mic", mudo) {
            (true, true) => "mic-off",
            (true, false) => "mic",
            (false, true) => "volume-x",
            (false, false) => "volume-2",
        };
        div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .px_4()
            .pb_3()
            .mb_1()
            .border_b_1()
            .border_color(t.borde)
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
            .child(detalle)
            .child(medidor(t, picos, mudo))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        icono_boton_color(
                            t,
                            format!("mute-{cual}"),
                            icono,
                            if mudo { t.vivo } else { t.tenue },
                        )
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
                                    .bg(t.panel2),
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
                                    .bg(t.fondo)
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

    fn col_mezclador(&self, t: &Tema, cx: &Oyente) -> Div {
        let a = &self.proyecto.ajustes;
        let leer = |p: &[crate::plataforma::AtomicF32; 2]| [p[0].leer(), p[1].leer()];
        let (pm, ps, pt, nombre_mic, err_mic, err_sis) = match &self.motor {
            Some(m) => (
                leer(&m.control_audio().pico_mic),
                leer(&m.control_audio().pico_sistema),
                leer(&m.control_audio().pico_master),
                m.nombre_microfono(),
                m.error_microfono(),
                m.error_audio_sistema(),
            ),
            None => ([0.0; 2], [0.0; 2], [0.0; 2], None, None, None),
        };
        let hover = t.panel2;
        let dispositivo = div()
            .id("elegir-mic")
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_1()
            .ml(px(-4.))
            .rounded_md()
            .text_xs()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .map(|d| match err_mic {
                Some(e) => d.text_color(t.vivo).child(format!("⚠ {e}")),
                None => d
                    .child("🎙")
                    .child(
                        div()
                            .truncate()
                            .child(nombre_mic.unwrap_or_else(|| "Elegir micrófono".into())),
                    )
                    .child(div().text_color(t.tenue).child("⌄")),
            })
            .on_click(cx.listener(|this, _, _, _| this.pedir_microfono()))
            .into_any_element();
        let sistema = div()
            .text_xs()
            .map(|d| match err_sis {
                Some(e) => d.text_color(t.vivo).child(format!("⚠ {e}")),
                None => d
                    .text_color(t.tenue)
                    .child("Todo lo que suena en el Mac (menos esta app)"),
            })
            .into_any_element();
        columna(t, "MEZCLADOR DE AUDIO", vec![]).child(
            div()
                .id("mezclador")
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .overflow_y_scroll()
                .child(self.canal(
                    t,
                    "vol_mic",
                    "Micrófono",
                    dispositivo,
                    pm,
                    a.vol_mic,
                    a.mic_silenciado,
                    cx,
                ))
                .child(self.canal(
                    t,
                    "vol_sistema",
                    "Audio del sistema",
                    sistema,
                    ps,
                    a.vol_sistema,
                    a.sistema_silenciado,
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(7.))
                        .px_4()
                        .pb_3()
                        .child(div().text_xs().text_color(t.tenue).child("Salida (master)"))
                        .child(medidor(t, pt, false)),
                ),
        )
    }

    fn col_destinos(&self, t: &Tema, cx: &Oyente) -> Div {
        let acciones = vec![icono_boton(t, "add-dest", "plus")
            .on_click(cx.listener(|this, _, _, _| this.pedir_destino_nuevo()))
            .into_any_element()];
        let filas: Vec<AnyElement> = self
            .proyecto
            .destinos
            .iter()
            .map(|d| {
                let id = d.id;
                let (color, texto) = match self.estado_destino(id) {
                    Some((EstadoDestino::EnVivo, b, _)) => (
                        t.ok,
                        match self.kbps(id) {
                            Some(k) => format!(
                                "En vivo · {:.1} Mbps · {:.0} MB",
                                k / 1000.0,
                                b as f64 / 1e6
                            ),
                            None => format!("En vivo · {:.1} MB", b as f64 / 1e6),
                        },
                    ),
                    Some((EstadoDestino::Conectando, _, _)) => (t.aviso, "Conectando…".into()),
                    Some((EstadoDestino::Reconectando, _, e)) => {
                        (t.aviso, format!("Reconectando… {e}"))
                    }
                    Some((EstadoDestino::Error, _, e)) => (t.vivo, format!("Error: {e}")),
                    Some((EstadoDestino::Detenido, _, _)) | None => (
                        t.tenue,
                        if d.activo {
                            "Listo".into()
                        } else {
                            "Desactivado".into()
                        },
                    ),
                };
                let activo = d.activo;
                let grupo: SharedString = format!("dest-{id}").into();
                div()
                    .id(("dest", id as usize))
                    .group(grupo.clone())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .mx_2()
                    .px_2()
                    .py(px(6.))
                    .rounded_lg()
                    .child(
                        div()
                            .when(!activo, |d| d.opacity(0.45))
                            .child(insignia(&d.nombre, &d.url)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .when(!activo, |d| d.opacity(0.55))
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
                                                .px(px(5.))
                                                .rounded_sm()
                                                .text_xs()
                                                .bg(t.seleccion)
                                                .text_color(t.acento)
                                                .child("Vertical"),
                                        )
                                    }),
                            )
                            .child(div().text_xs().text_color(color).truncate().child(texto)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .opacity(0.)
                            .group_hover(grupo, |s| s.opacity(1.))
                            .child(icono_boton(t, format!("ed-dest-{id}"), "pencil").on_click(
                                cx.listener(move |this, _, _, _| this.pedir_editar_destino(id)),
                            ))
                            .child(icono_boton(t, format!("bo-dest-{id}"), "trash-2").on_click(
                                cx.listener(move |this, _, _, _| this.pedir_borrar_destino(id)),
                            )),
                    )
                    .child(
                        interruptor(t, format!("act-dest-{id}"), activo).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(d) =
                                    this.proyecto.destinos.iter_mut().find(|d| d.id == id)
                                {
                                    d.activo = !d.activo;
                                }
                                this.cambio(cx);
                            },
                        )),
                    )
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
                            .child("Toca + para agregar YouTube, Twitch, Kick, TikTok… Se transmite a todos a la vez."),
                    )
                })
                .children(filas),
        )
    }

    fn col_controles(&self, t: &Tema, cx: &Oyente) -> Div {
        let transmitiendo = self.inicio_vivo.is_some();
        let grabando = self.inicio_grabacion.is_some();
        let a = &self.proyecto.ajustes;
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
        let hover = t.panel2;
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
                        .border_1()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .map(|d| {
                            if transmitiendo {
                                d.bg(t.vivo)
                                    .border_color(t.vivo)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(ico("square", 14., rgb(0xFFFFFF)))
                                    .child("Detener transmisión")
                            } else {
                                d.bg(t.seleccion)
                                    .border_color(t.acento)
                                    .child(ico("radio", 18., t.acento))
                                    .child("Transmitir")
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
                                        format!("Detener · {}", ui::duracion(i.elapsed()))
                                    }
                                    None => "Grabar".into(),
                                },
                            )
                            .child(ico(
                                if grabando { "square" } else { "circle-dot" },
                                14.,
                                t.vivo,
                            ))
                            .flex_row_reverse()
                            .flex_1()
                            .h(px(36.))
                            .when(grabando, |d| d.border_color(t.vivo).text_color(t.vivo))
                            .on_click(cx.listener(|this, _, _, cx| this.alternar_grabacion(cx))),
                        )
                        .child(
                            boton(t, "carpeta", "")
                                .w(px(36.))
                                .h(px(36.))
                                .px_0()
                                .child(ico("folder-open", 15., t.tenue))
                                .on_click(cx.listener(|this, _, _, cx| this.abrir_grabaciones(cx))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(
                            boton(
                                t,
                                "pausa",
                                if self.en_pausa() {
                                    "Volver"
                                } else {
                                    "Ya vuelvo"
                                },
                            )
                            .child(ico(
                                "coffee",
                                14.,
                                if self.en_pausa() { t.acento } else { t.tenue },
                            ))
                            .flex_row_reverse()
                            .flex_1()
                            .h(px(32.))
                            .when(self.en_pausa(), |d| {
                                d.border_color(t.acento).bg(t.seleccion)
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.alternar_pausa(cx))),
                        )
                        .child(
                            boton(t, "marcador", "")
                                .w(px(36.))
                                .h(px(32.))
                                .px_0()
                                .child(ico("bookmark", 14., t.tenue))
                                .when(!grabando && !transmitiendo, |d| d.opacity(0.4))
                                .on_click(cx.listener(|this, _, _, cx| this.marcador(cx))),
                        ),
                )
                .child(
                    div()
                        .id("calidad")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .h(px(32.))
                        .rounded_lg()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(ico("monitor", 14., t.tenue))
                        .child(
                            div()
                                .flex_1()
                                .text_center()
                                .child(format!("{}p{} · {} kbps", a.alto, a.fps, a.bitrate_kbps)),
                        )
                        .child(ico("chevron-down", 14., t.tenue))
                        .on_click(cx.listener(|this, ev: &ClickEvent, _, cx| {
                            this.abrir_emergente(Emergente::Calidad(ev.position()), cx)
                        })),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_xs()
                        .text_color(t.tenue)
                        .text_center()
                        .child(format!(
                            "H.264 · {} kbps · AAC {} kbps",
                            a.bitrate_kbps, a.audio_kbps
                        )),
                )
                .child(
                    div()
                        .id("ajustes-abajo")
                        .flex()
                        .flex_row()
                        .justify_center()
                        .gap_2()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .items_center()
                        .text_color(t.tenue)
                        .child(ico("settings", 13., t.tenue))
                        .child("Ajustes")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.abrir_emergente(Emergente::Ajustes, cx)
                        })),
                ),
        )
    }

    // ---------- Barra de estado ----------

    fn barra_estado(&self, t: &Tema, cx: &Oyente) -> impl IntoElement {
        let (fps, ms, perdidos) = self
            .motor
            .as_ref()
            .map(|m| {
                (
                    m.estado().fps_real.load(Ordering::Relaxed),
                    m.estado().ms_frame.load(Ordering::Relaxed),
                    m.estado().frames_perdidos.load(Ordering::Relaxed),
                )
            })
            .unwrap_or((0, 0, 0));
        let (cpu, mb) = self
            .uso
            .lock()
            .map(|g| (g.cpu_app, g.ram_app_mb))
            .unwrap_or((0.0, 0));
        let (color, estado) = match (self.inicio_vivo, self.alguno_en_vivo()) {
            (Some(i), true) => (t.vivo, format!("En vivo · {}", ui::duracion(i.elapsed()))),
            (Some(_), false) => (t.aviso, "Conectando…".to_string()),
            (None, _) => (t.tenue, "Sin transmitir".to_string()),
        };
        let lento = fps + 2 < self.proyecto.ajustes.fps;
        let hover = t.panel2;
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_5()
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
                    .child(ico("radio", 14., color))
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
            .when(perdidos > 0, |d| d.child(format!("{perdidos} perdidos")))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(punto(if ms < 20 { t.ok } else { t.aviso }))
                    .child(format!("GPU {ms} ms")),
            )
            .child(format!("CPU {cpu:.1} %"))
            .child(format!("{mb} MB"))
            .child(
                div()
                    .id("estadisticas")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py(px(2.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(ico("activity", 12., t.tenue))
                    .child("Estadísticas")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.abrir_emergente(Emergente::Estadisticas, cx)
                    })),
            )
            .child(
                div()
                    .id("prueba-conexion")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py(px(2.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(ico("check", 12., t.tenue))
                    .child("Probar conexión")
                    .on_click(
                        cx.listener(|this, _, _, cx| this.abrir_emergente(Emergente::Prueba, cx)),
                    ),
            )
            .child(format!("v{}", self.actualizador.version_actual()))
            .child(
                div()
                    .id("diag")
                    .px_2()
                    .py(px(2.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(ico("clipboard-copy", 12., t.tenue))
                    .child("Copiar diagnóstico")
                    .on_click(cx.listener(|this, _, _, cx| this.copiar_diagnostico(cx))),
            )
    }
}

/// "m:ss" (o "-m:ss" pasado el tiempo), igual que en el video.
fn formato_tiempo(ms: i64) -> String {
    let neg = ms < 0;
    let s = if neg { (-ms) / 1000 } else { (ms + 999) / 1000 };
    format!("{}{}:{:02}", if neg { "-" } else { "" }, s / 60, s % 60)
}
