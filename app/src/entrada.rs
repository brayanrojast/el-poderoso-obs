//! Campo de texto de una línea (gpui no trae uno): cursor, selección con mouse y teclado,
//! copiar/cortar/pegar, acentos (entrada de texto del sistema) y modo oculto para claves.
//! Adaptado del ejemplo `input.rs` de gpui (Apache-2.0).

use gpui::{
    actions, div, fill, point, px, relative, rgba, size, App, Bounds, ClipboardItem, Context,
    CursorStyle, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle,
    Focusable, GlobalElementId, Hsla, InteractiveElement, IntoElement, KeyBinding, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, Pixels,
    Point, Render, ShapedLine, SharedString, Style, Styled, TextRun, UTF16Selection,
    UnderlineStyle, Window,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

actions!(
    entrada,
    [
        Borrar,
        Suprimir,
        Izquierda,
        Derecha,
        SelIzquierda,
        SelDerecha,
        SelTodo,
        Inicio,
        Fin,
        Pegar,
        Cortar,
        Copiar,
    ]
);

/// Atajos del campo (solo cuando tiene el foco).
pub fn atajos(cx: &mut App) {
    let c = Some("Entrada");
    cx.bind_keys([
        KeyBinding::new("backspace", Borrar, c),
        KeyBinding::new("delete", Suprimir, c),
        KeyBinding::new("left", Izquierda, c),
        KeyBinding::new("right", Derecha, c),
        KeyBinding::new("shift-left", SelIzquierda, c),
        KeyBinding::new("shift-right", SelDerecha, c),
        KeyBinding::new("secondary-a", SelTodo, c),
        KeyBinding::new("secondary-v", Pegar, c),
        KeyBinding::new("secondary-c", Copiar, c),
        KeyBinding::new("secondary-x", Cortar, c),
        KeyBinding::new("home", Inicio, c),
        KeyBinding::new("end", Fin, c),
        KeyBinding::new("secondary-left", Inicio, c),
        KeyBinding::new("secondary-right", Fin, c),
    ]);
}

/// Carácter con el que se tapa una clave.
const TAPA: char = '•';

pub struct Entrada {
    foco: FocusHandle,
    contenido: SharedString,
    ejemplo: SharedString,
    /// Clave: se muestra tapada (salvo que `ver` esté activo).
    pub secreto: bool,
    pub ver: bool,
    sel: Range<usize>,
    sel_invertida: bool,
    marcado: Option<Range<usize>>,
    ultima_linea: Option<ShapedLine>,
    ultimos_bordes: Option<Bounds<Pixels>>,
    seleccionando: bool,
    pub color_texto: Hsla,
    pub color_ejemplo: Hsla,
    pub color_cursor: Hsla,
}

impl Entrada {
    pub fn nueva(cx: &mut Context<Self>, valor: &str, ejemplo: &str, secreto: bool) -> Entrada {
        let n = valor.len();
        Entrada {
            foco: cx.focus_handle(),
            contenido: valor.to_string().into(),
            ejemplo: ejemplo.to_string().into(),
            secreto,
            ver: false,
            sel: n..n,
            sel_invertida: false,
            marcado: None,
            ultima_linea: None,
            ultimos_bordes: None,
            seleccionando: false,
            color_texto: gpui::white(),
            color_ejemplo: gpui::hsla(0., 0., 0.5, 0.6),
            color_cursor: gpui::blue(),
        }
    }

    pub fn contenido(&self) -> &str {
        &self.contenido
    }

    /// Reemplaza todo el texto (desde fuera, por ejemplo al elegir una plataforma).
    pub fn poner(&mut self, texto: &str, cx: &mut Context<Self>) {
        self.contenido = texto.to_string().into();
        let n = self.contenido.len();
        self.sel = n..n;
        self.marcado = None;
        cx.notify();
    }

    fn tapado(&self) -> bool {
        self.secreto && !self.ver
    }

    /// Posición en el texto mostrado (con las letras tapadas cada una ocupa 3 bytes).
    fn a_mostrado(&self, i: usize) -> usize {
        if self.tapado() {
            self.contenido[..i].chars().count() * TAPA.len_utf8()
        } else {
            i
        }
    }

    fn de_mostrado(&self, i: usize) -> usize {
        if self.tapado() {
            let n = i / TAPA.len_utf8();
            self.contenido
                .char_indices()
                .nth(n)
                .map(|(b, _)| b)
                .unwrap_or(self.contenido.len())
        } else {
            i
        }
    }

    fn izquierda(&mut self, _: &Izquierda, _: &mut Window, cx: &mut Context<Self>) {
        if self.sel.is_empty() {
            self.mover(self.anterior(self.cursor()), cx);
        } else {
            self.mover(self.sel.start, cx)
        }
    }

    fn derecha(&mut self, _: &Derecha, _: &mut Window, cx: &mut Context<Self>) {
        if self.sel.is_empty() {
            self.mover(self.siguiente(self.sel.end), cx);
        } else {
            self.mover(self.sel.end, cx)
        }
    }

    fn sel_izquierda(&mut self, _: &SelIzquierda, _: &mut Window, cx: &mut Context<Self>) {
        self.seleccionar_hasta(self.anterior(self.cursor()), cx);
    }

    fn sel_derecha(&mut self, _: &SelDerecha, _: &mut Window, cx: &mut Context<Self>) {
        self.seleccionar_hasta(self.siguiente(self.cursor()), cx);
    }

    fn sel_todo(&mut self, _: &SelTodo, _: &mut Window, cx: &mut Context<Self>) {
        self.mover(0, cx);
        self.seleccionar_hasta(self.contenido.len(), cx)
    }

    fn inicio(&mut self, _: &Inicio, _: &mut Window, cx: &mut Context<Self>) {
        self.mover(0, cx);
    }

    fn fin(&mut self, _: &Fin, _: &mut Window, cx: &mut Context<Self>) {
        self.mover(self.contenido.len(), cx);
    }

    fn borrar(&mut self, _: &Borrar, window: &mut Window, cx: &mut Context<Self>) {
        if self.sel.is_empty() {
            self.seleccionar_hasta(self.anterior(self.cursor()), cx)
        }
        self.reemplazar(None, "", window, cx)
    }

    fn suprimir(&mut self, _: &Suprimir, window: &mut Window, cx: &mut Context<Self>) {
        if self.sel.is_empty() {
            self.seleccionar_hasta(self.siguiente(self.cursor()), cx)
        }
        self.reemplazar(None, "", window, cx)
    }

    fn al_bajar_mouse(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.foco);
        self.seleccionando = true;
        if ev.modifiers.shift {
            self.seleccionar_hasta(self.indice_en(ev.position), cx);
        } else {
            self.mover(self.indice_en(ev.position), cx)
        }
    }

    fn al_subir_mouse(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.seleccionando = false;
    }

    fn al_mover_mouse(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.seleccionando {
            self.seleccionar_hasta(self.indice_en(ev.position), cx);
        }
    }

    fn pegar(&mut self, _: &Pegar, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(t) = cx.read_from_clipboard().and_then(|i| i.text()) {
            let t = t.replace(['\n', '\r'], " ");
            self.reemplazar(None, t.trim_end(), window, cx);
        }
    }

    fn copiar(&mut self, _: &Copiar, _: &mut Window, cx: &mut Context<Self>) {
        // Una clave tapada no se copia.
        if !self.sel.is_empty() && !self.tapado() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.contenido[self.sel.clone()].to_string(),
            ));
        }
    }

    fn cortar(&mut self, _: &Cortar, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sel.is_empty() && !self.tapado() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.contenido[self.sel.clone()].to_string(),
            ));
            self.reemplazar(None, "", window, cx)
        }
    }

    fn reemplazar(
        &mut self,
        rango: Option<Range<usize>>,
        texto: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_text_in_range(rango, texto, window, cx)
    }

    fn mover(&mut self, i: usize, cx: &mut Context<Self>) {
        self.sel = i..i;
        cx.notify()
    }

    fn cursor(&self) -> usize {
        if self.sel_invertida {
            self.sel.start
        } else {
            self.sel.end
        }
    }

    fn indice_en(&self, p: Point<Pixels>) -> usize {
        if self.contenido.is_empty() {
            return 0;
        }
        let (Some(b), Some(l)) = (self.ultimos_bordes.as_ref(), self.ultima_linea.as_ref()) else {
            return 0;
        };
        if p.y < b.top() {
            return 0;
        }
        if p.y > b.bottom() {
            return self.contenido.len();
        }
        self.de_mostrado(l.closest_index_for_x(p.x - b.left()))
    }

    fn seleccionar_hasta(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.sel_invertida {
            self.sel.start = i
        } else {
            self.sel.end = i
        };
        if self.sel.end < self.sel.start {
            self.sel_invertida = !self.sel_invertida;
            self.sel = self.sel.end..self.sel.start;
        }
        cx.notify()
    }

    fn desde_utf16(&self, i: usize) -> usize {
        let (mut u8i, mut u16i) = (0, 0);
        for ch in self.contenido.chars() {
            if u16i >= i {
                break;
            }
            u16i += ch.len_utf16();
            u8i += ch.len_utf8();
        }
        u8i
    }

    fn a_utf16(&self, i: usize) -> usize {
        let (mut u16i, mut u8i) = (0, 0);
        for ch in self.contenido.chars() {
            if u8i >= i {
                break;
            }
            u8i += ch.len_utf8();
            u16i += ch.len_utf16();
        }
        u16i
    }

    fn rango_a_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.a_utf16(r.start)..self.a_utf16(r.end)
    }

    fn rango_desde_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.desde_utf16(r.start)..self.desde_utf16(r.end)
    }

    fn anterior(&self, i: usize) -> usize {
        self.contenido
            .grapheme_indices(true)
            .rev()
            .find_map(|(j, _)| (j < i).then_some(j))
            .unwrap_or(0)
    }

    fn siguiente(&self, i: usize) -> usize {
        self.contenido
            .grapheme_indices(true)
            .find_map(|(j, _)| (j > i).then_some(j))
            .unwrap_or(self.contenido.len())
    }
}

impl EntityInputHandler for Entrada {
    fn text_for_range(
        &mut self,
        r16: Range<usize>,
        real: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.rango_desde_utf16(&r16);
        real.replace(self.rango_a_utf16(&r));
        Some(self.contenido[r].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.rango_a_utf16(&self.sel),
            reversed: self.sel_invertida,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marcado.as_ref().map(|r| self.rango_a_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marcado = None;
    }

    fn replace_text_in_range(
        &mut self,
        r16: Option<Range<usize>>,
        nuevo: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = r16
            .as_ref()
            .map(|r| self.rango_desde_utf16(r))
            .or(self.marcado.clone())
            .unwrap_or(self.sel.clone());
        self.contenido =
            (self.contenido[0..r.start].to_owned() + nuevo + &self.contenido[r.end..]).into();
        self.sel = r.start + nuevo.len()..r.start + nuevo.len();
        self.marcado.take();
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        r16: Option<Range<usize>>,
        nuevo: &str,
        nueva_sel16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = r16
            .as_ref()
            .map(|r| self.rango_desde_utf16(r))
            .or(self.marcado.clone())
            .unwrap_or(self.sel.clone());
        self.contenido =
            (self.contenido[0..r.start].to_owned() + nuevo + &self.contenido[r.end..]).into();
        self.marcado = if nuevo.is_empty() {
            None
        } else {
            Some(r.start..r.start + nuevo.len())
        };
        self.sel = nueva_sel16
            .as_ref()
            .map(|s| self.rango_desde_utf16(s))
            .map(|s| s.start + r.start..s.end + r.start)
            .unwrap_or_else(|| r.start + nuevo.len()..r.start + nuevo.len());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        r16: Range<usize>,
        b: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let l = self.ultima_linea.as_ref()?;
        let r = self.rango_desde_utf16(&r16);
        Some(Bounds::from_corners(
            point(b.left() + l.x_for_index(self.a_mostrado(r.start)), b.top()),
            point(b.left() + l.x_for_index(self.a_mostrado(r.end)), b.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let local = self.ultimos_bordes?.localize(&p)?;
        let l = self.ultima_linea.as_ref()?;
        let i = l.index_for_x(p.x - local.x)?;
        Some(self.a_utf16(self.de_mostrado(i)))
    }
}

/// Elemento que dibuja el texto, la selección y el cursor.
struct Texto {
    entrada: Entity<Entrada>,
}

struct Preparado {
    linea: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    seleccion: Option<PaintQuad>,
}

impl IntoElement for Texto {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Texto {
    type RequestLayoutState = ();
    type PrepaintState = Preparado;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Preparado {
        let e = self.entrada.read(cx);
        let sel = e.a_mostrado(e.sel.start)..e.a_mostrado(e.sel.end);
        let cursor = e.a_mostrado(e.cursor());
        let style = window.text_style();
        let (mostrado, color): (SharedString, Hsla) = if e.contenido.is_empty() {
            (e.ejemplo.clone(), e.color_ejemplo)
        } else if e.tapado() {
            (
                std::iter::repeat_n(TAPA, e.contenido.chars().count())
                    .collect::<String>()
                    .into(),
                e.color_texto,
            )
        } else {
            (e.contenido.clone(), e.color_texto)
        };
        let corrida = TextRun {
            len: mostrado.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let corridas = match e.marcado.as_ref() {
            Some(m) if !e.contenido.is_empty() && !e.tapado() => vec![
                TextRun {
                    len: m.start,
                    ..corrida.clone()
                },
                TextRun {
                    len: m.end - m.start,
                    underline: Some(UnderlineStyle {
                        color: Some(corrida.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..corrida.clone()
                },
                TextRun {
                    len: mostrado.len() - m.end,
                    ..corrida
                },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect(),
            _ => vec![corrida],
        };
        let tam = style.font_size.to_pixels(window.rem_size());
        let linea = window
            .text_system()
            .shape_line(mostrado, tam, &corridas, None);
        let (seleccion, cursor) = if e.contenido.is_empty() || sel.is_empty() {
            let x = if e.contenido.is_empty() {
                px(0.)
            } else {
                linea.x_for_index(cursor)
            };
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + x, bounds.top()),
                        size(px(1.5), bounds.bottom() - bounds.top()),
                    ),
                    e.color_cursor,
                )),
            )
        } else {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(bounds.left() + linea.x_for_index(sel.start), bounds.top()),
                        point(bounds.left() + linea.x_for_index(sel.end), bounds.bottom()),
                    ),
                    rgba(0x7066F555),
                )),
                None,
            )
        };
        Preparado {
            linea: Some(linea),
            cursor,
            seleccion,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        p: &mut Preparado,
        window: &mut Window,
        cx: &mut App,
    ) {
        let foco = self.entrada.read(cx).foco.clone();
        window.handle_input(
            &foco,
            ElementInputHandler::new(bounds, self.entrada.clone()),
            cx,
        );
        if let Some(s) = p.seleccion.take() {
            window.paint_quad(s)
        }
        let Some(linea) = p.linea.take() else { return };
        let _ = linea.paint(bounds.origin, window.line_height(), window, cx);
        if foco.is_focused(window) {
            if let Some(c) = p.cursor.take() {
                window.paint_quad(c);
            }
        }
        self.entrada.update(cx, |e, _| {
            e.ultima_linea = Some(linea);
            e.ultimos_bordes = Some(bounds);
        });
    }
}

impl Render for Entrada {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .key_context("Entrada")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::borrar))
            .on_action(cx.listener(Self::suprimir))
            .on_action(cx.listener(Self::izquierda))
            .on_action(cx.listener(Self::derecha))
            .on_action(cx.listener(Self::sel_izquierda))
            .on_action(cx.listener(Self::sel_derecha))
            .on_action(cx.listener(Self::sel_todo))
            .on_action(cx.listener(Self::inicio))
            .on_action(cx.listener(Self::fin))
            .on_action(cx.listener(Self::pegar))
            .on_action(cx.listener(Self::cortar))
            .on_action(cx.listener(Self::copiar))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::al_bajar_mouse))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::al_subir_mouse))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::al_subir_mouse))
            .on_mouse_move(cx.listener(Self::al_mover_mouse))
            .line_height(px(20.))
            .child(Texto {
                entrada: cx.entity(),
            })
    }
}

impl Focusable for Entrada {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.foco.clone()
    }
}
