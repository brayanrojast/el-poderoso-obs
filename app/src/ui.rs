//! Estado de la interfaz y acciones (sin dibujar: eso está en vista.rs).

use crate::almacen;
use crate::formularios::{self, Campo};
use crate::plataforma::{
    AccionVideo, EstadoVideo, InfoDispositivo, InfoPantalla, InfoVentana, Motor, MotorApi, Permiso,
    SeccionPrivacidad, Sis, Sistema,
};
use crate::updater::{Actualizador, Estado as EstadoUpd};
use gpui::{AppContext, Bounds, ClipboardItem, Context, Pixels, Point};
use obs_core::chat::MensajeChat;
use obs_core::encuesta::{self, Conteo};
use obs_core::escenario::AccionReloj;
use obs_core::historial::Historial;
use obs_core::proyecto::{
    Destino, Esquina, Fuente, Lienzo, ModoReloj, Proyecto, Rect, Tema, Transicion,
};
use obs_core::prueba::Equipo;
use obs_core::publisher::EstadoDestino;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Diálogos y tareas en curso cuyo resultado llega por un canal.
pub enum Pendiente {
    ListaPantallas(Receiver<Result<Vec<InfoPantalla>, String>>),
    ListaVentanas(Receiver<Result<Vec<InfoVentana>, String>>),
    ListaTeams(Receiver<Result<Vec<InfoVentana>, String>>),
    ElegirPantalla(Vec<InfoPantalla>, Receiver<Option<usize>>),
    ElegirVentana(Vec<InfoVentana>, Receiver<Option<usize>>),
    ElegirTeams(Vec<InfoVentana>, Receiver<Option<usize>>),
    ElegirCamara(Vec<InfoDispositivo>, Receiver<Option<usize>>),
    ElegirMicrofono(Vec<InfoDispositivo>, Receiver<Option<usize>>),
    Texto(Option<u64>, Receiver<Option<Vec<String>>>),
    Navegador(Option<u64>, Receiver<Option<Vec<String>>>),
    Chat(Receiver<Option<Vec<String>>>),
    Encuesta(Receiver<Option<Vec<String>>>),
    /// Zócalo, cintillo o temporizador (nuevo o editado).
    Grafico(Grafico, Option<u64>, Receiver<Option<Vec<String>>>),
    FormDestino(Option<u64>, Receiver<Option<Vec<String>>>),
    BorrarDestino(u64, Receiver<bool>),
    RenombrarEscena(usize, Receiver<Option<Vec<String>>>),
    BorrarEscena(usize, Receiver<bool>),
    RenombrarCapa(u64, Receiver<Option<Vec<String>>>),
}

/// Encuesta para el panel: pregunta, opciones con votos, abierta y visible.
pub type EstadoEncuesta = (String, Vec<(String, u32)>, bool, bool);

/// Gráficos de noticiero.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Grafico {
    Zocalo,
    Cintillo,
    Temporizador,
    /// Pantalla de espera con cuenta regresiva.
    Cuenta,
    /// Tablero de resultados electorales.
    Resultados,
    /// Reloj: hora o tiempo en vivo.
    Reloj,
}

/// Colores de partido/canal sugeridos para los gráficos (nombre, 0xRRGGBB).
pub const COLORES_GRAFICOS: &[(&str, u32)] = &[
    ("Rojo", 0xC8102E),
    ("Azul", 0x0A3D91),
    ("Verde", 0x00843D),
    ("Naranja", 0xE87722),
    ("Morado", 0x5B2C83),
    ("Amarillo", 0xE0A800),
    ("Gris", 0x333A44),
];

/// Plataformas sugeridas al agregar un destino.
pub const PRESETS: &[(&str, &str, Lienzo)] = &[
    ("Twitch", "rtmp://live.twitch.tv/app", Lienzo::Horizontal),
    (
        "YouTube",
        "rtmp://a.rtmp.youtube.com/live2",
        Lienzo::Horizontal,
    ),
    (
        "YouTube Shorts (vertical)",
        "rtmp://a.rtmp.youtube.com/live2",
        Lienzo::Vertical,
    ),
    (
        "Kick",
        "rtmps://fa723fc1b171.global-contribute.live-video.net/app",
        Lienzo::Horizontal,
    ),
    (
        "Facebook",
        "rtmps://live-api-s.facebook.com:443/rtmp/",
        Lienzo::Horizontal,
    ),
    ("TikTok (vertical)", "", Lienzo::Vertical),
    ("Otro servidor (16:9)", "", Lienzo::Horizontal),
    ("Otro servidor vertical (9:16)", "", Lienzo::Vertical),
];

/// Menú o ventana flotante dentro de la app.
#[derive(Clone, Copy, PartialEq)]
pub enum Emergente {
    /// Menú de tipos de fuente, abierto en ese punto.
    Fuentes(Point<Pixels>),
    /// Menú de calidades, abierto en ese punto.
    Calidad(Point<Pixels>),
    AcercaDe,
    Ajustes,
    /// Filtros de la capa con ese id.
    Filtros(u64),
    Estadisticas,
    /// Prueba de conexión y equipo.
    Prueba,
}

/// Segundos de historia en la gráfica de estadísticas.
pub const MUESTRAS_RED: usize = 60;

#[derive(Clone, Copy)]
pub enum ModoArrastre {
    Mover,
    Escalar,
}

#[derive(Clone, Copy)]
pub struct Arrastre {
    pub capa: u64,
    pub lienzo: Lienzo,
    pub modo: ModoArrastre,
    pub inicio: Point<Pixels>,
    pub rect_inicial: Rect,
}

pub struct Estudio {
    pub proyecto: Proyecto,
    pub motor: Option<Arc<Motor>>,
    pub error_motor: Option<String>,
    pub actualizador: Arc<Actualizador>,
    pub estado_upd: EstadoUpd,
    pub seleccion: Option<u64>,
    pub arrastre: Option<Arrastre>,
    /// Posición de elementos medidos en el último frame (preview, barras de volumen).
    pub medidas: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    pub pendientes: Vec<Pendiente>,
    sucio: Option<Instant>,
    pub aviso: Option<(String, Instant)>,
    pub inicio_vivo: Option<Instant>,
    pub inicio_grabacion: Option<Instant>,
    pub ultima_grabacion: Option<std::path::PathBuf>,
    /// Archivo de la grabación en curso.
    grabacion_actual: Option<std::path::PathBuf>,
    pub permiso_pantalla: Permiso,
    /// CPU y RAM del equipo y de la app, medidos cada 2 s.
    pub uso: Arc<std::sync::Mutex<Equipo>>,
    ultimo_minuto_log: u64,
    tics: u32,
    pub vista_lienzos: Option<gpui::Entity<crate::vista::VistaLienzos>>,
    /// Ventana limpia con la salida, para compartirla en Teams o Zoom.
    pub proyector: Option<gpui::WindowHandle<crate::vista::VistaProyector>>,
    pub vista_panel: Option<gpui::Entity<crate::vista::VistaPanel>>,
    pub emergente: Option<Emergente>,
    ventana_activa: bool,
    ultimo_dibujo: Instant,
    /// Frames perdidos al empezar la transmisión (el log muestra solo los de esta).
    perdidos_al_empezar: u64,
    pub historial: Historial,
    /// Escena activa antes de pasar a «Ya vuelvo».
    escena_antes_pausa: Option<usize>,
    /// Escena activa en el último pulso (para arrancar la cuenta regresiva al entrar).
    escena_vista: Option<u64>,
    /// Últimos mensajes del chat (el más nuevo al final) y el número del último leído.
    pub chat: VecDeque<MensajeChat>,
    chat_seq: u64,
    /// Panel del chat a la derecha del lienzo.
    pub panel_chat: bool,
    /// Encuesta en curso: id y votos.
    pub encuesta: Option<(u64, Conteo)>,
    /// Archivo de marcadores de la grabación o transmisión en curso, y cuántos van.
    marcadores: Option<(std::path::PathBuf, u32)>,
    /// kbps enviados por destino, un valor por segundo.
    pub velocidad: HashMap<u64, VecDeque<f32>>,
    bytes_previos: HashMap<u64, (u64, Instant)>,
    /// Último toque de Transmitir/Grabar, para ignorar dobles clics.
    ultimo_toque: Option<Instant>,
    /// Formulario abierto (encima de todo).
    pub form: Option<formularios::Activo>,
    /// Prueba de conexión y equipo: líneas del resultado y si sigue corriendo.
    pub prueba: Arc<std::sync::Mutex<EstadoPrueba>>,
    /// Prueba de subida con Twitch en curso: destino y cuándo empezó.
    prueba_twitch: Option<(u64, Instant)>,
    /// Último aviso de equipo sobrecargado o de internet lento.
    ultimo_aviso_equipo: Option<Instant>,
    /// Segundos seguidos en que cada destino envió menos de lo que debería.
    red_baja: HashMap<u64, u32>,
}

/// Resultado de la prueba de conexión y equipo.
#[derive(Default)]
pub struct EstadoPrueba {
    pub lineas: Vec<(obs_core::prueba::Nivel, String)>,
    pub corriendo: bool,
}

impl Estudio {
    pub fn new(
        actualizador: Arc<Actualizador>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // En segundo plano la vista previa se redibuja menos (ahorra CPU; la salida no cambia).
        cx.observe_window_activation(window, |this, window, _| {
            this.ventana_activa = window.is_window_active();
        })
        .detach();
        let proyecto = almacen::cargar();
        let (motor, error_motor) = match Motor::nuevo(&proyecto.ajustes) {
            Ok(m) => (Some(Arc::new(m)), None),
            Err(e) => {
                log::error!("Motor: {e}");
                (None, Some(e))
            }
        };
        let permiso_pantalla = Sis::permiso_pantalla();
        log::info!(
            "Permisos — pantalla: {}, cámara: {}, micrófono: {}",
            permiso_pantalla.texto(),
            Sis::permiso_camara().texto(),
            Sis::permiso_microfono().texto()
        );
        if let Some(m) = &motor {
            m.actualizar(&proyecto);
            iniciar_audio(
                m.clone(),
                proyecto.ajustes.mic_id.clone(),
                permiso_pantalla == Permiso::Concedido,
            );
        }

        // Guardar y cerrar las salidas pase lo que pase (cerrar la ventana o salir con ⌘Q).
        cx.on_release(|this, _| this.cerrar()).detach();
        cx.on_app_quit(|this, _| {
            this.cerrar();
            async {}
        })
        .detach();

        // Vista previa: el compositor avisa con cada frame (30 por segundo); sin sondeos.
        if let Some(m) = &motor {
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
            *m.estado().aviso_frame.lock().unwrap() = Some(Box::new(move || {
                let _ = tx.unbounded_send(());
            }));
            cx.spawn(async move |this, cx| {
                use futures::StreamExt;
                while rx.next().await.is_some() {
                    // Si se juntaron varios avisos, basta con redibujar una vez.
                    while rx.try_recv().is_ok() {}
                    if this.update(cx, |v, cx| v.frame_nuevo(cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }

        // Pulso de la interfaz: diálogos, medidores, guardado y estado (10 Hz).
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            if this.update(cx, |v, cx| v.pulso(cx)).is_err() {
                break;
            }
        })
        .detach();

        let estado_upd = actualizador.estado();
        let proyecto_inicial = proyecto.clone();
        let yo = cx.weak_entity();
        let vista_lienzos = Some(cx.new(|_| crate::vista::VistaLienzos(yo.clone())));
        let vista_panel = Some(cx.new(|_| crate::vista::VistaPanel(yo)));
        Estudio {
            proyecto,
            motor,
            error_motor,
            actualizador,
            estado_upd,
            seleccion: None,
            arrastre: None,
            medidas: Rc::new(RefCell::new(HashMap::new())),
            pendientes: Vec::new(),
            sucio: None,
            aviso: None,
            inicio_vivo: None,
            inicio_grabacion: None,
            ultima_grabacion: None,
            grabacion_actual: None,
            permiso_pantalla,
            uso: medir_uso(),
            ultimo_minuto_log: 0,
            tics: 0,
            emergente: None,
            form: None,
            prueba: Arc::new(std::sync::Mutex::new(EstadoPrueba::default())),
            prueba_twitch: None,
            ultimo_aviso_equipo: None,
            red_baja: HashMap::new(),
            ventana_activa: true,
            ultimo_dibujo: Instant::now(),
            perdidos_al_empezar: 0,
            historial: {
                let mut h = Historial::default();
                h.registrar(&proyecto_inicial);
                h
            },
            escena_antes_pausa: None,
            escena_vista: None,
            chat: VecDeque::new(),
            chat_seq: 0,
            panel_chat: true,
            encuesta: None,
            marcadores: None,
            velocidad: HashMap::new(),
            bytes_previos: HashMap::new(),
            ultimo_toque: None,
            vista_lienzos,
            proyector: None,
            vista_panel,
        }
    }

    /// Llegó un frame compuesto: solo se redibujan los lienzos.
    fn frame_nuevo(&mut self, cx: &mut Context<Self>) {
        // El proyector va siempre a ritmo completo: Teams lo captura aunque esta ventana esté atrás.
        if let Some(p) = self.proyector {
            if p.update(cx, |_, _, cx| cx.notify()).is_err() {
                self.proyector = None;
            }
        }
        if !self.proyecto.ajustes.vista_previa {
            return;
        }
        // Ventana activa: cada frame. En segundo plano: unas 5 veces por segundo.
        let minimo = if self.ventana_activa {
            Duration::ZERO
        } else {
            Duration::from_millis(200)
        };
        if self.ultimo_dibujo.elapsed() < minimo {
            return;
        }
        self.ultimo_dibujo = Instant::now();
        if let Some(l) = &self.vista_lienzos {
            l.update(cx, |_, cx| cx.notify());
        }
    }

    pub fn elegir_gpu(&mut self, dedicada: bool, cx: &mut Context<Self>) {
        if self.proyecto.ajustes.gpu_dedicada != dedicada {
            self.proyecto.ajustes.gpu_dedicada = dedicada;
            self.avisar("Cierra y vuelve a abrir la app para cambiar de GPU");
            self.cambio(cx);
        }
    }

    pub fn refrescar_lienzos(&self, cx: &mut Context<Self>) {
        if let Some(l) = &self.vista_lienzos {
            l.update(cx, |_, cx| cx.notify());
        }
    }

    /// Redibuja el estudio y sus vistas hijas (que están en caché).
    pub fn refrescar(&self, cx: &mut Context<Self>) {
        if let Some(l) = &self.vista_lienzos {
            l.update(cx, |_, cx| cx.notify());
        }
        if let Some(p) = &self.vista_panel {
            p.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    pub fn cerrar(&mut self) {
        if let Some(m) = &self.motor {
            m.detener_transmision();
            m.detener_grabacion();
        }
        almacen::guardar(&self.proyecto);
    }

    pub fn avisar(&mut self, texto: impl Into<String>) {
        self.aviso = Some((texto.into(), Instant::now()));
    }

    /// Marca el proyecto como cambiado: el motor se actualiza ya y se guarda en disco poco después.
    pub fn cambio(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = &self.motor {
            m.actualizar(&self.proyecto);
        }
        // Mientras se arrastra una capa no se guardan pasos: se guarda uno al soltar.
        if self.arrastre.is_none() {
            self.historial.registrar(&self.proyecto);
        }
        self.sucio = Some(Instant::now());
        self.refrescar(cx);
    }

    fn pulso(&mut self, cx: &mut Context<Self>) {
        let mut redibujar = false;
        self.tics = self.tics.wrapping_add(1);
        // Formularios: abrir el siguiente pedido; mientras hay uno, redibujar seguido (pruebas).
        if self.form.is_none() {
            if let Some(f) = formularios::siguiente(cx) {
                self.form = Some(f);
                cx.notify();
            }
        } else if self.tics.is_multiple_of(3) {
            cx.notify();
        }
        // Prueba de conexión y equipo abierta: mostrar avances.
        if self.emergente == Some(Emergente::Prueba) && self.tics.is_multiple_of(3) {
            cx.notify();
        }
        if self.tics.is_multiple_of(10) {
            self.vigilar_equipo();
            self.seguir_prueba_twitch(cx);
        }
        // Actualizador.
        // Actualizador: dos veces por segundo basta.
        if self.tics.is_multiple_of(5) {
            let e = self.actualizador.estado();
            if format!("{e:?}") != format!("{:?}", self.estado_upd) {
                self.estado_upd = e;
                redibujar = true;
            }
        }
        // Guardado diferido.
        if let Some(t) = self.sucio {
            if t.elapsed() > Duration::from_millis(800) {
                almacen::guardar(&self.proyecto);
                self.sucio = None;
            }
        }
        if let Some((_, t)) = &self.aviso {
            if t.elapsed() > Duration::from_secs(5) {
                self.aviso = None;
                redibujar = true;
            }
        }
        // Error de la grabación (disco lleno, carpeta sin permiso…): avisar y detenerla.
        let error_rec = self.motor.as_ref().and_then(|m| m.error_grabacion());
        if let Some(e) = error_rec {
            log::error!("Grabación: {e}");
            if let Some(m) = &self.motor {
                m.detener_grabacion();
            }
            self.inicio_grabacion = None;
            self.avisar(format!("La grabación se detuvo: {e}"));
            redibujar = true;
        }
        // Velocidad de envío por destino, una muestra por segundo.
        if self.tics.is_multiple_of(10) {
            self.medir_red();
            if self.emergente == Some(Emergente::Estadisticas) {
                redibujar = true;
            }
        }
        // Cada minuto en vivo: una línea de estado en el log (para revisar transmisiones largas).
        if let (Some(m), Some(inicio)) = (&self.motor, self.inicio_vivo) {
            let minuto = inicio.elapsed().as_secs() / 60;
            if minuto > self.ultimo_minuto_log {
                self.ultimo_minuto_log = minuto;
                let mut linea = format!(
                    "En vivo {minuto} min — {} fps (máx {} ms), temperatura {}, {} frames perdidos",
                    m.estado().fps_real.load(Ordering::Relaxed),
                    m.estado().ms_max.load(Ordering::Relaxed),
                    Sis::estado_termico(),
                    m.estado()
                        .frames_perdidos
                        .load(Ordering::Relaxed)
                        .saturating_sub(self.perdidos_al_empezar)
                );
                for (destino, stats) in m.destinos() {
                    linea.push_str(&format!(
                        "; {}: {} {:.0} MB, {} reconexiones",
                        destino.nombre,
                        stats.estado().texto(),
                        stats.bytes.load(Ordering::Relaxed) as f64 / 1e6,
                        stats.reconexiones.load(Ordering::Relaxed)
                    ));
                }
                log::info!("{linea}");
            }
        } else {
            self.ultimo_minuto_log = 0;
        }
        if self.atender_pendientes(cx) {
            redibujar = true;
        }
        if self.revisar_cuenta(cx) {
            redibujar = true;
        }
        if self.tics.is_multiple_of(10) {
            if let Some(m) = &self.motor {
                m.mantener_subtitulos();
            }
        }
        // Chat: 5 veces por segundo. Solo se redibuja el estudio (el panel del chat).
        if self.tics.is_multiple_of(2) && self.leer_chat() {
            cx.notify();
        }
        // Temporizadores o videos corriendo: actualizar sus controles.
        if self.tics.is_multiple_of(5)
            && (self.temporizadores().iter().any(|t| t.4)
                || self.videos().iter().any(|v| v.3.reproduciendo))
        {
            redibujar = true;
        }
        if redibujar {
            self.refrescar(cx);
        } else {
            // Medidores de audio y relojes: solo el panel, ~10 veces por segundo.
            if let Some(p) = &self.vista_panel {
                p.update(cx, |_, cx| cx.notify());
            }
        }
    }

    // ---------- Diálogos ----------

    fn atender_pendientes(&mut self, cx: &mut Context<Self>) -> bool {
        let mut hubo = false;
        let pendientes = std::mem::take(&mut self.pendientes);
        for p in pendientes {
            match self.atender(p, cx) {
                Some(p) => self.pendientes.push(p),
                None => hubo = true,
            }
        }
        hubo
    }

    /// Devuelve el pendiente si todavía no terminó.
    fn atender(&mut self, p: Pendiente, cx: &mut Context<Self>) -> Option<Pendiente> {
        macro_rules! recibir {
            ($rx:expr, $p:expr) => {
                match $rx.try_recv() {
                    Ok(v) => v,
                    Err(TryRecvError::Empty) => return Some($p),
                    Err(TryRecvError::Disconnected) => return None,
                }
            };
        }
        match p {
            Pendiente::ListaPantallas(rx) => {
                let r = match rx.try_recv() {
                    Ok(r) => r,
                    Err(TryRecvError::Empty) => return Some(Pendiente::ListaPantallas(rx)),
                    Err(_) => return None,
                };
                match r {
                    Ok(l) if l.len() == 1 => self.agregar_pantalla(&l[0], cx),
                    Ok(l) if !l.is_empty() => {
                        let ops = l.iter().map(|p| p.nombre.clone()).collect();
                        let rx = formularios::elegir(
                            "Agregar pantalla",
                            "¿Qué pantalla quieres capturar?",
                            ops,
                            "Agregar",
                        );
                        self.pendientes.push(Pendiente::ElegirPantalla(l, rx));
                    }
                    Ok(_) => self.avisar("No se encontraron pantallas"),
                    Err(e) => self.error_captura(&e),
                }
                None
            }
            Pendiente::ListaVentanas(rx) => {
                let r = match rx.try_recv() {
                    Ok(r) => r,
                    Err(TryRecvError::Empty) => return Some(Pendiente::ListaVentanas(rx)),
                    Err(_) => return None,
                };
                match r {
                    Ok(l) if !l.is_empty() => {
                        let ops = l
                            .iter()
                            .map(|v| {
                                if v.titulo.is_empty() {
                                    v.app.clone()
                                } else {
                                    format!("{} — {}", v.app, v.titulo)
                                }
                            })
                            .collect();
                        let rx = formularios::elegir(
                            "Agregar ventana",
                            "¿Qué ventana quieres capturar?",
                            ops,
                            "Agregar",
                        );
                        self.pendientes.push(Pendiente::ElegirVentana(l, rx));
                    }
                    Ok(_) => self.avisar("No hay ventanas abiertas para capturar"),
                    Err(e) => self.error_captura(&e),
                }
                None
            }
            Pendiente::ListaTeams(rx) => {
                let r = match rx.try_recv() {
                    Ok(r) => r,
                    Err(TryRecvError::Empty) => return Some(Pendiente::ListaTeams(rx)),
                    Err(_) => return None,
                };
                match r {
                    // Una sola ventana de Teams: agregarla directo.
                    Ok(l) if l.len() == 1 => self.agregar_ventana_teams(&l[0], cx),
                    Ok(l) if !l.is_empty() => {
                        let ops = l
                            .iter()
                            .map(|v| {
                                if v.titulo.is_empty() {
                                    v.app.clone()
                                } else {
                                    v.titulo.clone()
                                }
                            })
                            .collect();
                        let rx = formularios::elegir(
                            "Invitado de Teams",
                            "¿Qué ventana de Teams? Elige la de la reunión.",
                            ops,
                            "Agregar",
                        );
                        self.pendientes.push(Pendiente::ElegirTeams(l, rx));
                    }
                    Ok(_) => self.avisar(
                        "No encontré Microsoft Teams abierto: entra a la reunión y vuelve a tocar «Invitado de Teams»",
                    ),
                    Err(e) => self.error_captura(&e),
                }
                None
            }
            Pendiente::ElegirTeams(l, rx) => {
                let r = recibir!(rx, Pendiente::ElegirTeams(l, rx));
                if let Some(i) = r {
                    let v = l[i].clone();
                    self.agregar_ventana_teams(&v, cx);
                }
                None
            }
            Pendiente::ElegirPantalla(l, rx) => {
                let r = recibir!(rx, Pendiente::ElegirPantalla(l, rx));
                if let Some(i) = r {
                    let p = l[i].clone();
                    self.agregar_pantalla(&p, cx);
                }
                None
            }
            Pendiente::ElegirVentana(l, rx) => {
                let r = recibir!(rx, Pendiente::ElegirVentana(l, rx));
                if let Some(i) = r {
                    let v = &l[i];
                    let nombre = if v.titulo.is_empty() {
                        v.app.clone()
                    } else {
                        v.titulo.clone()
                    };
                    let aspecto = v.ancho as f32 / v.alto.max(1) as f32;
                    self.agregar_capa(
                        nombre.clone(),
                        Fuente::Ventana {
                            window_id: v.id,
                            nombre,
                        },
                        Rect::COMPLETO,
                        Rect {
                            x: 0.0,
                            y: 0.0,
                            w: 1.0,
                            h: 0.5,
                        },
                        aspecto,
                        cx,
                    );
                }
                None
            }
            Pendiente::ElegirCamara(l, rx) => {
                let r = recibir!(rx, Pendiente::ElegirCamara(l, rx));
                if let Some(i) = r {
                    let d = l[i].clone();
                    let h = Rect::esquina(Esquina::InfDer, 0.26, 16.0 / 9.0, 16.0 / 9.0);
                    self.agregar_capa(
                        d.nombre.clone(),
                        Fuente::Camara {
                            device_id: d.id,
                            nombre: d.nombre,
                        },
                        h,
                        Rect {
                            x: 0.0,
                            y: 0.5,
                            w: 1.0,
                            h: 0.5,
                        },
                        16.0 / 9.0,
                        cx,
                    );
                }
                None
            }
            Pendiente::ElegirMicrofono(l, rx) => {
                let r = recibir!(rx, Pendiente::ElegirMicrofono(l, rx));
                if let Some(i) = r {
                    let d = l[i].clone();
                    self.proyecto.ajustes.mic_id = Some(d.id.clone());
                    if let Some(m) = self.motor.clone() {
                        std::thread::spawn(move || m.poner_microfono(true, Some(&d.id)));
                    }
                    self.avisar(format!("Micrófono: {}", d.nombre));
                    self.cambio(cx);
                }
                None
            }
            Pendiente::Texto(id, rx) => {
                let r = recibir!(rx, Pendiente::Texto(id, rx));
                if let Some(v) = r {
                    self.aplicar_texto(id, &v, cx);
                }
                None
            }
            Pendiente::Grafico(g, id, rx) => {
                let r = recibir!(rx, Pendiente::Grafico(g, id, rx));
                if let Some(v) = r {
                    self.aplicar_grafico(g, id, &v, cx);
                }
                None
            }
            Pendiente::Chat(rx) => {
                let r = recibir!(rx, Pendiente::Chat(rx));
                if let Some(v) = r {
                    self.aplicar_chat(&v[0], cx);
                }
                None
            }
            Pendiente::Encuesta(rx) => {
                let r = recibir!(rx, Pendiente::Encuesta(rx));
                if let Some(v) = r {
                    self.aplicar_encuesta(&v, cx);
                }
                None
            }
            Pendiente::Navegador(id, rx) => {
                let r = recibir!(rx, Pendiente::Navegador(id, rx));
                if let Some(v) = r {
                    self.aplicar_navegador(id, &v, cx);
                }
                None
            }
            Pendiente::FormDestino(id, rx) => {
                let r = recibir!(rx, Pendiente::FormDestino(id, rx));
                if let Some(v) = r {
                    self.guardar_destino(id, &v, cx);
                }
                None
            }
            Pendiente::BorrarDestino(id, rx) => {
                let r = recibir!(rx, Pendiente::BorrarDestino(id, rx));
                if r {
                    self.proyecto.destinos.retain(|d| d.id != id);
                    Sis::borrar_clave(id);
                    self.cambio(cx);
                }
                None
            }
            Pendiente::RenombrarEscena(i, rx) => {
                let r = recibir!(rx, Pendiente::RenombrarEscena(i, rx));
                if let Some(v) = r {
                    let n = v[0].trim();
                    if let (false, Some(e)) = (n.is_empty(), self.proyecto.escenas.get_mut(i)) {
                        e.nombre = n.to_string();
                        self.cambio(cx);
                    }
                }
                None
            }
            Pendiente::BorrarEscena(i, rx) => {
                let r = recibir!(rx, Pendiente::BorrarEscena(i, rx));
                if r {
                    self.proyecto.quitar_escena(i);
                    self.seleccion = None;
                    self.cambio(cx);
                }
                None
            }
            Pendiente::RenombrarCapa(id, rx) => {
                let r = recibir!(rx, Pendiente::RenombrarCapa(id, rx));
                if let Some(v) = r {
                    let n = v[0].trim().to_string();
                    if let (false, Some(c)) = (n.is_empty(), self.proyecto.capa_mut(id)) {
                        c.nombre = n;
                        self.cambio(cx);
                    }
                }
                None
            }
        }
    }

    fn error_captura(&mut self, e: &str) {
        log::warn!("Captura: {e}");
        if Sis::permiso_pantalla() != Permiso::Concedido {
            self.permiso_pantalla = Sis::permiso_pantalla();
            self.avisar("Falta el permiso de grabación de pantalla");
        } else {
            self.avisar(format!("No se pudo listar: {e}"));
        }
    }

    // ---------- Fuentes ----------

    fn agregar_capa(
        &mut self,
        nombre: String,
        fuente: Fuente,
        h: Rect,
        v: Rect,
        _aspecto: f32,
        cx: &mut Context<Self>,
    ) {
        let id = self.proyecto.agregar_capa(nombre, fuente, h, v);
        self.seleccion = Some(id);
        self.cambio(cx);
    }

    fn agregar_pantalla(&mut self, p: &InfoPantalla, cx: &mut Context<Self>) {
        self.agregar_capa(
            p.nombre.clone(),
            Fuente::Pantalla {
                display_id: p.id,
                nombre: p.nombre.clone(),
            },
            Rect::COMPLETO,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 0.5,
            },
            p.ancho as f32 / p.alto.max(1) as f32,
            cx,
        );
    }

    fn agregar_ventana_teams(&mut self, v: &InfoVentana, cx: &mut Context<Self>) {
        self.agregar_capa(
            "Invitado de Teams".into(),
            Fuente::Ventana {
                window_id: v.id,
                nombre: if v.titulo.is_empty() {
                    v.app.clone()
                } else {
                    v.titulo.clone()
                },
            },
            Rect {
                x: 0.5,
                y: 0.1,
                w: 0.46,
                h: 0.6,
            },
            Rect {
                x: 0.0,
                y: 0.5,
                w: 1.0,
                h: 0.5,
            },
            v.ancho as f32 / v.alto.max(1) as f32,
            cx,
        );
        self.avisar("Invitado de Teams agregado. Usa Filtros → Recortar para dejar solo su video; su voz entra con el audio del sistema");
    }

    /// Menú «+» de fuentes.
    /// Agrega una fuente del tipo elegido (0 pantalla, 1 ventana, 2 cámara, 3 imagen, 4 texto).
    pub fn agregar_tipo(&mut self, i: usize, cx: &mut Context<Self>) {
        match i {
            0 => self.pedir_pantalla(),
            1 => self.pedir_ventana(),
            2 => self.pedir_camara(),
            3 => self.pedir_imagen(cx),
            4 => self.pedir_texto(None),
            5 => self.pedir_navegador(None),
            6 => self.pedir_presentacion(cx),
            7 => self.pedir_chat(),
            8 => self.pedir_grafico(Grafico::Zocalo, None),
            9 => self.pedir_grafico(Grafico::Cintillo, None),
            10 => self.pedir_grafico(Grafico::Temporizador, None),
            12 => self.pedir_grafico(Grafico::Cuenta, None),
            13 => self.pedir_video(cx),
            14 => self.pedir_encuesta(),
            15 => self.agregar_subtitulos(cx),
            16 => self.pedir_grafico(Grafico::Resultados, None),
            17 => self.agregar_reloj(ModoReloj::Hora12, cx),
            18 => self.agregar_reloj(ModoReloj::EnVivo, cx),
            11 => self.pedir_teams(),
            _ => {}
        }
    }

    pub fn usar_calidad(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some((_, w, h, fps, kbps)) = CALIDADES.get(i).copied() {
            let a = &mut self.proyecto.ajustes;
            a.ancho = w;
            a.alto = h;
            a.fps = fps;
            a.bitrate_kbps = kbps;
            a.bitrate_vertical_kbps = kbps * 3 / 4;
            self.cambio(cx);
        }
    }

    /// Índice de la calidad que coincide con los ajustes actuales.
    pub fn calidad_actual(&self) -> Option<usize> {
        let a = &self.proyecto.ajustes;
        CALIDADES
            .iter()
            .position(|c| (c.1, c.2, c.3, c.4) == (a.ancho, a.alto, a.fps, a.bitrate_kbps))
    }

    pub fn abrir_emergente(&mut self, e: Emergente, cx: &mut Context<Self>) {
        if matches!(e, Emergente::Calidad(_))
            && (self.inicio_vivo.is_some() || self.inicio_grabacion.is_some())
        {
            self.avisar("Detén la transmisión y la grabación para cambiar la calidad");
        } else {
            self.emergente = if self.emergente == Some(e) {
                None
            } else {
                Some(e)
            };
        }
        self.refrescar(cx);
    }

    pub fn cerrar_emergente(&mut self, cx: &mut Context<Self>) {
        if self.emergente.take().is_some() {
            self.refrescar(cx);
        }
    }

    pub fn ir_a_escena(&mut self, i: usize, cx: &mut Context<Self>) {
        if i < self.proyecto.escenas.len() && i != self.proyecto.escena_activa {
            self.proyecto.escena_activa = i;
            self.seleccion = None;
            self.cambio(cx);
        }
    }

    pub fn alternar_vertical(&mut self, cx: &mut Context<Self>) {
        if self.inicio_vivo.is_some() || self.inicio_grabacion.is_some() {
            self.avisar("Detén la transmisión y la grabación para cambiar el lienzo vertical");
            self.refrescar(cx);
            return;
        }
        self.proyecto.ajustes.vertical_activo = !self.proyecto.ajustes.vertical_activo;
        self.cambio(cx);
    }

    pub fn abrir_grabaciones(&mut self, cx: &mut Context<Self>) {
        let c = almacen::carpeta_grabaciones(&self.proyecto);
        let _ = std::fs::create_dir_all(&c);
        match &self.ultima_grabacion {
            Some(r) => cx.reveal_path(r),
            None => cx.open_url(&format!("file://{}", c.display())),
        }
    }

    // ---------- Deshacer, «Ya vuelvo», marcadores y estadísticas ----------

    pub fn deshacer(&mut self, cx: &mut Context<Self>) {
        if self.historial.deshacer(&mut self.proyecto) {
            self.seleccion = None;
            self.cambio(cx);
        } else {
            self.avisar("No hay nada que deshacer");
            self.refrescar(cx);
        }
    }

    pub fn rehacer(&mut self, cx: &mut Context<Self>) {
        if self.historial.rehacer(&mut self.proyecto) {
            self.seleccion = None;
            self.cambio(cx);
        } else {
            self.avisar("No hay nada que rehacer");
            self.refrescar(cx);
        }
    }

    /// ¿Está activa la escena «Ya vuelvo»?
    pub fn en_pausa(&self) -> bool {
        self.proyecto.escena().pausa
    }

    /// Pasa a la escena «Ya vuelvo» (la crea si no existe) o vuelve a la escena de antes.
    pub fn alternar_pausa(&mut self, cx: &mut Context<Self>) {
        if self.en_pausa() {
            let volver = self
                .escena_antes_pausa
                .take()
                .filter(|i| *i < self.proyecto.escenas.len() && !self.proyecto.escenas[*i].pausa)
                .or_else(|| self.proyecto.escenas.iter().position(|e| !e.pausa));
            if let Some(i) = volver {
                self.proyecto.escena_activa = i;
            }
        } else {
            self.escena_antes_pausa = Some(self.proyecto.escena_activa);
            self.proyecto.escena_activa = self.proyecto.escena_pausa();
        }
        self.seleccion = None;
        self.cambio(cx);
    }

    /// Anota el momento actual de la grabación (o de la transmisión) en un .txt al lado del video.
    pub fn marcador(&mut self, cx: &mut Context<Self>) {
        let inicio = self.inicio_grabacion.or(self.inicio_vivo);
        let Some(inicio) = inicio else {
            self.avisar("Graba o transmite para poner marcadores");
            self.refrescar(cx);
            return;
        };
        if self.marcadores.is_none() {
            let ruta = match (&self.inicio_grabacion, &self.grabacion_actual) {
                (Some(_), Some(g)) => g.with_extension("marcadores.txt"),
                _ => almacen::archivo_nuevo(&self.proyecto, "Marcadores", "txt"),
            };
            self.marcadores = Some((ruta, 0));
        }
        let Some((ruta, n)) = self.marcadores.as_mut() else {
            return;
        };
        *n += 1;
        let t = duracion(inicio.elapsed());
        let linea = format!("{t} Marcador {n}\n");
        let r = std::fs::create_dir_all(ruta.parent().unwrap_or(ruta.as_path())).and_then(|_| {
            use std::io::Write;
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&*ruta)
                .and_then(|mut f| f.write_all(linea.as_bytes()))
        });
        let n = *n;
        match r {
            Ok(()) => {
                log::info!("Marcador {n} en {t}");
                self.avisar(format!("Marcador {n} · {t}"));
            }
            Err(e) => self.avisar(format!("No se pudo guardar el marcador: {e}")),
        }
        self.refrescar(cx);
    }

    /// Una muestra por segundo de los kbps que sale hacia cada destino.
    fn medir_red(&mut self) {
        let Some(m) = &self.motor else { return };
        let ahora = Instant::now();
        let mut vistos = Vec::new();
        let mut lentos = Vec::new();
        let a = &self.proyecto.ajustes;
        for (destino, stats) in m.destinos() {
            let id = destino.id;
            vistos.push(id);
            let bytes = stats.bytes.load(Ordering::Relaxed);
            if let Some((b0, t0)) = self.bytes_previos.get(&id) {
                let seg = ahora.duration_since(*t0).as_secs_f32().max(0.001);
                let kbps = bytes.saturating_sub(*b0) as f32 * 8.0 / 1000.0 / seg;
                // Salud de la red en vivo: 10 s seguidos enviando menos del 80 % de lo que sale
                // del encoder = el internet no alcanza.
                let esperado = match destino.lienzo {
                    Lienzo::Horizontal => a.bitrate_kbps,
                    Lienzo::Vertical => a.bitrate_vertical_kbps,
                } + a.audio_kbps;
                let baja = self.red_baja.entry(id).or_default();
                if self.inicio_vivo.is_some()
                    && stats.estado() == EstadoDestino::EnVivo
                    && kbps < esperado as f32 * 0.8
                {
                    *baja += 1;
                    if *baja == 10 {
                        lentos.push((destino.nombre.clone(), kbps, esperado));
                    }
                } else {
                    *baja = 0;
                }
                let v = self.velocidad.entry(id).or_default();
                v.push_back(kbps);
                while v.len() > MUESTRAS_RED {
                    v.pop_front();
                }
            }
            self.bytes_previos.insert(id, (bytes, ahora));
        }
        self.bytes_previos.retain(|id, _| vistos.contains(id));
        self.velocidad.retain(|id, _| vistos.contains(id));
        self.red_baja.retain(|id, _| vistos.contains(id));
        if let Some((nombre, kbps, esperado)) = lentos.into_iter().next() {
            let msg = format!(
                "Tu internet no alcanza para «{nombre}»: salen {kbps:.0} de {esperado} kbps. Baja la calidad o cierra descargas."
            );
            log::warn!("{msg}");
            self.avisar(msg);
        }
    }

    // ---------- Formularios ----------

    pub fn aceptar_form(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = self.form.as_mut() {
            if f.aceptar(cx) {
                self.form = None;
            }
        }
        cx.notify();
    }

    pub fn cancelar_form(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = self.form.take() {
            f.cancelar();
        }
        cx.notify();
    }

    // ---------- Prueba de conexión y equipo ----------

    /// Prueba cada destino (ping y conexión RTMP sin salir al aire), calcula la subida que
    /// hace falta y mira CPU, RAM y el video. Corre en segundo plano.
    pub fn iniciar_prueba(&mut self, cx: &mut Context<Self>) {
        use obs_core::prueba::{self as p, Nivel};
        let estado = self.prueba.clone();
        {
            let Ok(mut g) = estado.lock() else { return };
            if g.corriendo {
                return;
            }
            g.lineas.clear();
            g.corriendo = true;
        }
        let todos = self.proyecto.destinos.clone();
        let activos: Vec<Destino> = todos.iter().filter(|d| d.activo).cloned().collect();
        let destinos = if activos.is_empty() {
            todos
        } else {
            activos.clone()
        };
        let ajustes = self.proyecto.ajustes.clone();
        let necesario = p::subida_necesaria(&ajustes, &self.proyecto.destinos);
        let uso = self.uso.clone();
        let motor = self.motor.clone();
        std::thread::spawn(move || {
            let anotar = |n: Nivel, t: String| {
                if let Ok(mut g) = estado.lock() {
                    g.lineas.push((n, t));
                }
            };
            if destinos.is_empty() {
                anotar(
                    Nivel::Justo,
                    "No hay destinos: agrega uno para probar su servidor.".into(),
                );
            }
            for d in &destinos {
                match p::probar_destino(&d.url) {
                    Ok(r) => {
                        let v = p::evaluar_ping(&r.ping);
                        anotar(
                            v.nivel,
                            format!("{}: el servidor responde. Ping {}", d.nombre, v.mensaje),
                        );
                    }
                    Err(e) => anotar(Nivel::Insuficiente, format!("{}: {e}", d.nombre)),
                }
            }
            if necesario > 0 {
                anotar(
                    Nivel::Bien,
                    format!(
                        "La transmisión necesita {:.1} Mbps de subida ({} destino{} activo{}). Para medir tu subida real usa «Medir subida con Twitch» o mira las Estadísticas en vivo.",
                        necesario as f64 / 1000.0,
                        activos.len(),
                        if activos.len() == 1 { "" } else { "s" },
                        if activos.len() == 1 { "" } else { "s" },
                    ),
                );
            }
            // Equipo: una muestra nueva de CPU y RAM, y cómo va el video en ese rato.
            let perdidos0 = motor
                .as_ref()
                .map(|m| m.estado().frames_perdidos.load(Ordering::Relaxed))
                .unwrap_or(0);
            std::thread::sleep(Duration::from_millis(2500));
            let mut e = uso.lock().map(|g| *g).unwrap_or_default();
            if let Some(m) = &motor {
                e.ms_frame = m.estado().ms_frame.load(Ordering::Relaxed);
                e.fps = ajustes.fps;
                e.frames_perdidos = m
                    .estado()
                    .frames_perdidos
                    .load(Ordering::Relaxed)
                    .saturating_sub(perdidos0);
            }
            for v in p::evaluar_equipo(&e) {
                anotar(v.nivel, v.mensaje);
            }
            if let Ok(mut g) = estado.lock() {
                g.corriendo = false;
            }
        });
        cx.notify();
    }

    /// Mide la subida real transmitiendo 20 s a Twitch en modo prueba (no sale al aire).
    pub fn iniciar_prueba_twitch(&mut self, cx: &mut Context<Self>) {
        use obs_core::prueba::Nivel;
        let Some(m) = self.motor.clone() else {
            self.avisar("El video no está listo: no se puede medir la subida");
            return;
        };
        if m.transmitiendo() || self.prueba_twitch.is_some() {
            self.avisar("Detén la transmisión para medir la subida");
            return;
        }
        let Some(d) = self
            .proyecto
            .destinos
            .iter()
            .find(|d| d.url.contains("twitch.tv"))
            .cloned()
        else {
            self.avisar("Agrega un destino de Twitch para medir la subida");
            return;
        };
        let Some(k) = Sis::leer_clave(d.id).filter(|k| !k.is_empty()) else {
            self.avisar(format!("Falta la clave de «{}»", d.nombre));
            return;
        };
        log::info!("Prueba de subida con Twitch (bandwidthtest)");
        m.iniciar_transmision(vec![(d.clone(), format!("{k}?bandwidthtest=true"))]);
        self.prueba_twitch = Some((d.id, Instant::now()));
        if let Ok(mut g) = self.prueba.lock() {
            g.corriendo = true;
            g.lineas.push((
                Nivel::Bien,
                "Midiendo la subida con Twitch durante 20 s (modo prueba: no sale al aire)…".into(),
            ));
        }
        cx.notify();
    }

    fn seguir_prueba_twitch(&mut self, cx: &mut Context<Self>) {
        use obs_core::prueba::Nivel;
        let Some((id, t)) = self.prueba_twitch else {
            return;
        };
        if t.elapsed() < Duration::from_secs(20) {
            return;
        }
        self.prueba_twitch = None;
        let Some(m) = self.motor.clone() else { return };
        let reconexiones = m
            .destinos()
            .iter()
            .find(|(d, _)| d.id == id)
            .map(|(_, s)| s.reconexiones.load(Ordering::Relaxed))
            .unwrap_or(0);
        m.detener_transmision();
        let a = &self.proyecto.ajustes;
        let lienzo = self
            .proyecto
            .destinos
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.lienzo)
            .unwrap_or(Lienzo::Horizontal);
        let esperado = match lienzo {
            Lienzo::Horizontal => a.bitrate_kbps,
            Lienzo::Vertical => a.bitrate_vertical_kbps,
        } + a.audio_kbps;
        // Promedio de los últimos 10 s (los primeros son el arranque).
        let muestras: Vec<f32> = self
            .velocidad
            .get(&id)
            .map(|v| v.iter().rev().take(10).copied().collect())
            .unwrap_or_default();
        let kbps = if muestras.is_empty() {
            0.0
        } else {
            muestras.iter().sum::<f32>() / muestras.len() as f32
        };
        let r = kbps / esperado.max(1) as f32;
        let (nivel, texto) = if kbps <= 0.0 {
            (
                Nivel::Insuficiente,
                "No se pudo enviar nada a Twitch: revisa la clave y tu conexión.".to_string(),
            )
        } else if r >= 0.95 && reconexiones == 0 {
            (
                Nivel::Bien,
                format!("Tu internet sostuvo {kbps:.0} kbps hacia Twitch sin problemas (la transmisión usa {esperado})."),
            )
        } else if r >= 0.8 {
            (
                Nivel::Justo,
                format!("Salieron {kbps:.0} de {esperado} kbps: va justo. Baja el bitrate a unos {:.0} kbps para ir seguro.", kbps * 0.8),
            )
        } else {
            (
                Nivel::Insuficiente,
                format!("Solo salieron {kbps:.0} de {esperado} kbps: tu subida no alcanza. Baja el bitrate a unos {:.0} kbps.", kbps * 0.8),
            )
        };
        if let Ok(mut g) = self.prueba.lock() {
            g.lineas.push((nivel, texto));
            g.corriendo = false;
        }
        cx.notify();
    }

    /// En vivo: avisa si el equipo está sobrecargado (como mucho una vez por minuto).
    fn vigilar_equipo(&mut self) {
        if self.inicio_vivo.is_none() {
            return;
        }
        if self
            .ultimo_aviso_equipo
            .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        let e = self.uso.lock().map(|g| *g).unwrap_or_default();
        if let Some(msg) = obs_core::prueba::aviso_sobrecarga(&e) {
            log::warn!("{msg}");
            self.avisar(msg);
            self.ultimo_aviso_equipo = Some(Instant::now());
        }
    }

    /// kbps del último segundo hacia un destino.
    pub fn kbps(&self, id: u64) -> Option<f32> {
        self.velocidad.get(&id).and_then(|v| v.back().copied())
    }

    pub fn elegir_carpeta_grabaciones(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Usar esta carpeta".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(rutas))) = rx.await {
                if let Some(r) = rutas.into_iter().next() {
                    let _ = this.update(cx, |v, cx| {
                        v.proyecto.ajustes.carpeta_grabaciones =
                            Some(r.to_string_lossy().to_string());
                        v.cambio(cx);
                    });
                }
            }
        })
        .detach();
    }

    /// Cambia los filtros de una capa de la escena activa.
    pub fn filtros_de(
        &mut self,
        id: u64,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut obs_core::proyecto::Filtros),
    ) {
        if let Some(c) = self.proyecto.capa_mut(id) {
            f(&mut c.filtros);
            self.cambio(cx);
        }
    }

    /// Cambia un ajuste del video solo si no hay salidas activas.
    pub fn ajuste_video(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut obs_core::proyecto::Ajustes),
    ) {
        if self.inicio_vivo.is_some() || self.inicio_grabacion.is_some() {
            self.avisar("Detén la transmisión y la grabación para cambiar el video");
            self.refrescar(cx);
            return;
        }
        f(&mut self.proyecto.ajustes);
        self.cambio(cx);
    }

    /// Ignora un segundo toque de Transmitir/Grabar en menos de un segundo (doble clic).
    fn toque_repetido(&mut self) -> bool {
        let ahora = Instant::now();
        let repetido = self
            .ultimo_toque
            .is_some_and(|t| ahora.duration_since(t) < Duration::from_millis(1000));
        if !repetido {
            self.ultimo_toque = Some(ahora);
        }
        repetido
    }

    pub fn pedir_pantalla(&mut self) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Sis::listar_pantallas());
        });
        self.pendientes.push(Pendiente::ListaPantallas(rx));
    }

    pub fn pedir_ventana(&mut self) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Sis::listar_ventanas());
        });
        self.pendientes.push(Pendiente::ListaVentanas(rx));
    }

    pub fn pedir_camara(&mut self) {
        match Sis::permiso_camara() {
            Permiso::Denegado => {
                self.avisar("Sin permiso de cámara: actívalo en Ajustes del Sistema");
                Sis::abrir_ajustes(SeccionPrivacidad::Camara);
                return;
            }
            Permiso::SinPreguntar => {
                // Abrir la cámara antes de tener permiso la deja en negro: primero el permiso.
                Sis::pedir_av(false, |ok| log::info!("Permiso de cámara: {ok}"));
                self.avisar("Permite la cámara y vuelve a tocar «Cámara»");
                return;
            }
            Permiso::Concedido => {}
        }
        let l = Sis::listar_camaras();
        if l.is_empty() {
            self.avisar("No se encontró ninguna cámara");
            return;
        }
        let ops = l.iter().map(|d| d.nombre.clone()).collect();
        let rx = formularios::elegir(
            "Agregar cámara",
            "¿Qué cámara quieres usar?",
            ops,
            "Agregar",
        );
        self.pendientes.push(Pendiente::ElegirCamara(l, rx));
    }

    pub fn pedir_microfono(&mut self) {
        let l = Sis::listar_microfonos();
        if l.is_empty() {
            self.avisar("No se encontró ningún micrófono");
            return;
        }
        let ops = l.iter().map(|d| d.nombre.clone()).collect();
        let rx = formularios::elegir("Micrófono", "¿Qué micrófono quieres usar?", ops, "Usar");
        self.pendientes.push(Pendiente::ElegirMicrofono(l, rx));
    }

    pub fn pedir_video(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Agregar video".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(rutas))) = rx.await else {
                return;
            };
            let Some(r) = rutas.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |v, cx| {
                let ext = r
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if !Sis::EXTENSIONES_VIDEO.contains(&ext.as_str()) {
                    v.avisar("Elige un video MP4, MOV o M4V");
                    v.refrescar(cx);
                    return;
                }
                let nombre = r
                    .file_stem()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or("Video".into());
                log::info!("Video agregado (.{ext})");
                v.agregar_capa(
                    nombre,
                    Fuente::Video {
                        ruta: r.to_string_lossy().to_string(),
                    },
                    Rect {
                        x: 0.1,
                        y: 0.1,
                        w: 0.8,
                        h: 0.8,
                    },
                    Rect {
                        x: 0.0,
                        y: 0.3,
                        w: 1.0,
                        h: 0.4,
                    },
                    16.0 / 9.0,
                    cx,
                );
                v.avisar("Video agregado: dale ▶ en la barra de abajo del lienzo");
            });
        })
        .detach();
    }

    /// Videos de la escena, más los que siguen sonando en otras escenas:
    /// (id de capa, ruta, nombre, estado).
    pub fn videos(&self) -> Vec<(u64, String, String, EstadoVideo)> {
        let Some(m) = &self.motor else {
            return vec![];
        };
        let activa = self.proyecto.escena().id;
        let mut vistas = std::collections::HashSet::new();
        self.proyecto
            .escenas
            .iter()
            .flat_map(|e| e.capas.iter().map(move |c| (e.id == activa, c)))
            .filter_map(|(en_activa, c)| match &c.fuente {
                Fuente::Video { ruta } => m
                    .estado_video(ruta)
                    .filter(|e| en_activa || e.reproduciendo)
                    .map(|e| (c.id, ruta.clone(), c.nombre.clone(), e)),
                _ => None,
            })
            .filter(|v| vistas.insert(v.1.clone()))
            .collect()
    }

    // ---------- Chat en pantalla y encuesta ----------

    /// ¿Hay algún chat agregado (en cualquier escena)?
    pub fn hay_chat(&self) -> bool {
        self.proyecto
            .escenas
            .iter()
            .flat_map(|e| e.capas.iter())
            .any(|c| match &c.fuente {
                Fuente::Navegador { url, .. } => obs_core::chat::reconocer(url)
                    .map(|ch| ch.url() == *url)
                    .unwrap_or(false),
                _ => false,
            })
    }

    pub fn alternar_panel_chat(&mut self, cx: &mut Context<Self>) {
        self.panel_chat = !self.panel_chat;
        self.refrescar(cx);
    }

    /// Lee los mensajes nuevos del chat y cuenta los votos. Devuelve si llegó algo.
    fn leer_chat(&mut self) -> bool {
        let Some(m) = self.motor.clone() else {
            return false;
        };
        let (nuevos, ultimo) = m.chat_desde(self.chat_seq);
        self.chat_seq = ultimo;
        if nuevos.is_empty() {
            return false;
        }
        if let Some((id, opciones)) = self.encuesta_activa() {
            if self.encuesta.as_ref().map(|e| e.0) != Some(id) {
                self.encuesta = Some((id, Conteo::nueva()));
            }
            if let Some((_, conteo)) = self.encuesta.as_mut() {
                let mut cambio = false;
                for n in &nuevos {
                    cambio |= conteo.registrar(&n.autor, &n.texto, &opciones);
                }
                if cambio {
                    m.poner_votos(id, conteo.totales(opciones.len()));
                }
            }
        }
        self.chat.extend(nuevos);
        while self.chat.len() > 100 {
            self.chat.pop_front();
        }
        true
    }

    /// Encuesta de la escena activa: (id, opciones).
    pub fn encuesta_activa(&self) -> Option<(u64, Vec<String>)> {
        self.proyecto
            .escena()
            .capas
            .iter()
            .find_map(|c| match &c.fuente {
                Fuente::Encuesta { id, opciones, .. } => Some((*id, opciones.clone())),
                _ => None,
            })
    }

    /// Para el panel: (pregunta, opciones con sus votos, abierta, visible en pantalla).
    pub fn estado_encuesta(&self) -> Option<EstadoEncuesta> {
        let c = self
            .proyecto
            .escena()
            .capas
            .iter()
            .find(|c| matches!(c.fuente, Fuente::Encuesta { .. }))?;
        let Fuente::Encuesta {
            id,
            pregunta,
            opciones,
            ..
        } = &c.fuente
        else {
            return None;
        };
        let (totales, abierta) = match &self.encuesta {
            Some((i, conteo)) if i == id => (conteo.totales(opciones.len()), conteo.abierta),
            _ => (vec![0; opciones.len()], true),
        };
        Some((
            pregunta.clone(),
            opciones.iter().cloned().zip(totales).collect(),
            abierta,
            c.visible,
        ))
    }

    pub fn pedir_encuesta(&mut self) {
        let hex = |c: u32| format!("#{c:06X}");
        let rx = formularios::pedir(
            "Encuesta del chat",
            "Escribe la pregunta y de 2 a 6 opciones. El público vota escribiendo 1, 2, 3… (o el nombre de la opción) en el chat. Cuenta un voto por persona: si cambia de opinión, vale el último.",
            vec![
                Campo::texto("Pregunta", "", "¿Quién ganó el debate?"),
                Campo::lista("Opciones", "", "Candidato A", 2, 6),
                Campo::color("Color", &hex(0x0A3D91)),
            ],
            "Empezar",
        );
        self.pendientes.push(Pendiente::Encuesta(rx));
    }

    fn aplicar_encuesta(&mut self, v: &[String], cx: &mut Context<Self>) {
        let opciones = encuesta::opciones(&v[1]);
        let pregunta = v[0].trim().to_string();
        if opciones.len() < 2 || pregunta.is_empty() {
            self.avisar("La encuesta necesita una pregunta y al menos 2 opciones");
            self.refrescar(cx);
            return;
        }
        let id = id_reloj_nuevo();
        let n = opciones.len();
        let fuente = Fuente::Encuesta {
            id,
            pregunta,
            opciones,
            color: parse_color(&v[2]).map(|c| c >> 8).unwrap_or(0x0A3D91),
        };
        self.encuesta = Some((id, Conteo::nueva()));
        if let Some(m) = &self.motor {
            m.poner_votos(id, vec![0; n]);
        }
        log::info!("Encuesta iniciada ({n} opciones)");
        let existente = self
            .proyecto
            .escena()
            .capas
            .iter()
            .find(|c| matches!(c.fuente, Fuente::Encuesta { .. }))
            .map(|c| c.id);
        match existente {
            Some(i) => {
                if let Some(c) = self.proyecto.capa_mut(i) {
                    c.fuente = fuente;
                    c.visible = true;
                }
                self.cambio(cx);
            }
            None => self.agregar_capa(
                "Encuesta".into(),
                fuente,
                Rect {
                    x: 0.56,
                    y: 0.08,
                    w: 0.4,
                    h: 0.6,
                },
                Rect {
                    x: 0.05,
                    y: 0.12,
                    w: 0.9,
                    h: 0.4,
                },
                1.0,
                cx,
            ),
        }
        if !self.hay_chat() {
            self.avisar("Agrega el chat de tu directo (+ → Chat) para que se cuenten los votos");
        }
    }

    /// 0 = cerrar o reabrir la votación, 1 = votos a cero, 2 = mostrar u ocultar.
    pub fn controlar_encuesta(&mut self, accion: u8, cx: &mut Context<Self>) {
        let Some((id, opciones)) = self.encuesta_activa() else {
            return;
        };
        if self.encuesta.as_ref().map(|e| e.0) != Some(id) {
            self.encuesta = Some((id, Conteo::nueva()));
        }
        match accion {
            0 => {
                if let Some((_, c)) = self.encuesta.as_mut() {
                    c.abierta = !c.abierta;
                }
            }
            1 => {
                if let Some((_, c)) = self.encuesta.as_mut() {
                    c.reiniciar();
                }
                if let Some(m) = &self.motor {
                    m.poner_votos(id, vec![0; opciones.len()]);
                }
            }
            _ => {
                let capa = self
                    .proyecto
                    .escena()
                    .capas
                    .iter()
                    .find(|c| matches!(c.fuente, Fuente::Encuesta { .. }))
                    .map(|c| c.id);
                if let Some(c) = capa.and_then(|i| self.proyecto.capa_mut(i)) {
                    c.visible = !c.visible;
                }
                self.cambio(cx);
                return;
            }
        }
        self.refrescar(cx);
    }

    /// Muestra en pantalla el mensaje `i` del panel (reemplaza al comentario anterior).
    pub fn mostrar_comentario(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(m) = self.chat.get(i).cloned() else {
            return;
        };
        let existente = self
            .proyecto
            .escena()
            .capas
            .iter()
            .find_map(|c| match &c.fuente {
                Fuente::Comentario { color, .. } => Some((c.id, *color)),
                _ => None,
            });
        let fuente = |color: u32| Fuente::Comentario {
            autor: m.autor.clone(),
            texto: m.texto.clone(),
            monto: m.monto.clone(),
            color,
        };
        match existente {
            Some((id, color)) => {
                if let Some(c) = self.proyecto.capa_mut(id) {
                    c.fuente = fuente(color);
                    c.visible = true;
                }
                self.cambio(cx);
            }
            None => self.agregar_capa(
                "Comentario del chat".into(),
                fuente(0xC8102E),
                Rect {
                    x: 0.04,
                    y: 0.52,
                    w: 0.5,
                    h: 0.34,
                },
                Rect {
                    x: 0.04,
                    y: 0.58,
                    w: 0.92,
                    h: 0.2,
                },
                1.0,
                cx,
            ),
        }
    }

    /// Autor del comentario que está en pantalla, si hay uno visible.
    pub fn comentario_visible(&self) -> Option<String> {
        self.proyecto
            .escena()
            .capas
            .iter()
            .filter(|c| c.visible)
            .find_map(|c| match &c.fuente {
                Fuente::Comentario { autor, .. } => Some(autor.clone()),
                _ => None,
            })
    }

    pub fn quitar_comentario(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<u64> = self
            .proyecto
            .escena()
            .capas
            .iter()
            .filter(|c| matches!(c.fuente, Fuente::Comentario { .. }))
            .map(|c| c.id)
            .collect();
        for i in ids {
            if let Some(c) = self.proyecto.capa_mut(i) {
                c.visible = false;
            }
        }
        self.cambio(cx);
    }

    pub fn controlar_video(&mut self, ruta: &str, a: AccionVideo, cx: &mut Context<Self>) {
        if let Some(m) = &self.motor {
            m.video(ruta, a);
        }
        self.refrescar(cx);
    }

    /// ⌘⇧V: reproduce o pausa el video elegido (o el primero de la escena).
    pub fn alternar_video(&mut self, cx: &mut Context<Self>) {
        let vs = self.videos();
        let v = vs
            .iter()
            .find(|v| Some(v.0) == self.seleccion)
            .or(vs.first())
            .map(|v| v.1.clone());
        match v {
            Some(ruta) => self.controlar_video(&ruta, AccionVideo::Alternar, cx),
            None => {
                self.avisar("No hay videos en esta escena: agrégalo con + → Video");
                self.refrescar(cx);
            }
        }
    }

    pub fn pedir_imagen(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Agregar imagen".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(rutas))) = rx.await {
                if let Some(r) = rutas.into_iter().next() {
                    let _ = this.update(cx, |v, cx| {
                        let nombre = r
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or("Imagen".into());
                        v.agregar_capa(
                            nombre,
                            Fuente::Imagen {
                                ruta: r.to_string_lossy().to_string(),
                            },
                            Rect {
                                x: 0.3,
                                y: 0.25,
                                w: 0.4,
                                h: 0.5,
                            },
                            Rect {
                                x: 0.1,
                                y: 0.35,
                                w: 0.8,
                                h: 0.3,
                            },
                            1.0,
                            cx,
                        );
                    });
                }
            }
        })
        .detach();
    }

    /// Nuevo texto (`id` = None) o edición de uno existente.
    pub fn pedir_texto(&mut self, id: Option<u64>) {
        let actual = id
            .and_then(|i| self.proyecto.escena().capas.iter().find(|c| c.id == i))
            .and_then(|c| match &c.fuente {
                Fuente::Texto {
                    texto,
                    tamano,
                    color,
                    fondo,
                } => Some((texto.clone(), *tamano, *color, *fondo)),
                _ => None,
            })
            .unwrap_or(("¡Hola!".into(), 64.0, 0xFFFF_FFFF, None));
        let hex = |c: u32| format!("#{:06X}", c >> 8);
        let rx = formularios::pedir(
            if id.is_some() {
                "Editar texto"
            } else {
                "Agregar texto"
            },
            "Colores en hexadecimal (#RRGGBB). Deja el fondo vacío para que sea transparente.",
            vec![
                Campo::texto(
                    "Texto (usa \\n para otra línea)",
                    &actual.0.replace('\n', "\\n"),
                    "¡Hola!",
                ),
                Campo::texto("Tamaño", &format!("{}", actual.1 as u32), "64"),
                Campo::color("Color", &hex(actual.2)),
                Campo::texto("Fondo", &actual.3.map(hex).unwrap_or_default(), "#000000"),
            ],
            if id.is_some() { "Guardar" } else { "Agregar" },
        );
        self.pendientes.push(Pendiente::Texto(id, rx));
    }

    /// Agrega una presentación: PDF directo; PowerPoint o Keynote se convierten a PDF con Keynote
    /// (o PowerPoint si está instalado), en segundo plano.
    pub fn pedir_presentacion(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Agregar presentación".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(rutas))) = rx.await else {
                return;
            };
            let Some(r) = rutas.into_iter().next() else {
                return;
            };
            let ext = r
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let pdf = if ext == "pdf" {
                Ok(r.clone())
            } else if ["ppt", "pptx", "key", "odp"].contains(&ext.as_str()) {
                let _ = this.update(cx, |v, cx| {
                    v.avisar("Convirtiendo la presentación a PDF…");
                    v.refrescar(cx);
                });
                let entrada = r.clone();
                cx.background_executor()
                    .spawn(async move { convertir_a_pdf(&entrada) })
                    .await
            } else {
                Err("Elige un PDF, PowerPoint (.pptx) o Keynote (.key)".to_string())
            };
            let _ = this.update(cx, |v, cx| match pdf {
                Ok(pdf) => {
                    let nombre = r
                        .file_stem()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or("Presentación".into());
                    v.agregar_capa(
                        nombre,
                        Fuente::Presentacion {
                            ruta: pdf.to_string_lossy().to_string(),
                            pagina: 1,
                        },
                        Rect::COMPLETO,
                        Rect {
                            x: 0.0,
                            y: 0.3,
                            w: 1.0,
                            h: 0.4,
                        },
                        16.0 / 9.0,
                        cx,
                    );
                    v.avisar("Usa ← → (o el control de diapositivas) para pasar de página");
                }
                Err(e) => {
                    log::warn!("Presentación: {e}");
                    v.avisar(e);
                    v.refrescar(cx);
                }
            });
        })
        .detach();
    }

    /// Diálogo para crear (`id` = None) o editar un zócalo, cintillo o temporizador.
    pub fn pedir_grafico(&mut self, g: Grafico, id: Option<u64>) {
        let fuente = id
            .and_then(|i| self.proyecto.escena().capas.iter().find(|c| c.id == i))
            .map(|c| c.fuente.clone());
        let hex = |c: u32| format!("#{c:06X}");
        let colores = COLORES_GRAFICOS
            .iter()
            .map(|(n, c)| format!("{n} {}", hex(*c)))
            .collect::<Vec<_>>()
            .join(", ");
        let editar = id.is_some();
        let (titulo, info, campos) = match g {
            Grafico::Zocalo => {
                let (n, c, col) = match fuente {
                    Some(Fuente::Zocalo {
                        nombre,
                        cargo,
                        color,
                    }) => (nombre, cargo, color),
                    _ => ("Nombre Apellido".into(), "Cargo o partido".into(), 0xC8102E),
                };
                (
                    "Zócalo (nombre y cargo)",
                    "La franja con el nombre del invitado o del candidato.".to_string(),
                    vec![
                        Campo::texto("Nombre", &n, "María López"),
                        Campo::texto("Cargo o descripción", &c, "Senadora · Partido X"),
                        Campo::color("Color", &hex(col)),
                    ],
                )
            }
            Grafico::Cintillo => {
                let (t, x, col, v) = match fuente {
                    Some(Fuente::Cintillo {
                        titulo,
                        texto,
                        color,
                        velocidad,
                    }) => (titulo, texto, color, velocidad),
                    _ => (
                        "Última hora".into(),
                        "Escribe aquí tu primer titular | Agrega más con «+ Agregar»".into(),
                        0xC8102E,
                        120,
                    ),
                };
                (
                    "Cintillo de noticias",
                    "Los titulares pasan de derecha a izquierda en la parte de abajo. Agrega un titular por fila.".to_string(),
                    vec![
                        Campo::texto("Etiqueta", &t, "Última hora"),
                        Campo::lista("Titulares", &x, "Titular", 1, 20),
                        Campo::color("Color", &hex(col)),
                        Campo::numero("Velocidad", v as i64, 20, 600, 20).ayuda("40 lenta · 120 normal · 250 rápida"),
                    ],
                )
            }
            Grafico::Temporizador => {
                let (e, s, col) = match fuente {
                    Some(Fuente::Temporizador {
                        etiqueta,
                        segundos,
                        color,
                        ..
                    }) => (etiqueta, segundos, color),
                    _ => ("Candidato A".into(), 120, 0x0A3D91),
                };
                (
                    "Temporizador de debate",
                    "Cuenta regresiva para cada intervención. Se pone amarilla en los últimos 10 segundos y roja al pasarse. Agrega uno por candidato.".to_string(),
                    vec![
                        Campo::texto("Etiqueta (vacía = solo el tiempo)", &e, "Candidato A"),
                        Campo::texto("Tiempo (minutos o m:ss)", &format!("{}:{:02}", s / 60, s % 60), "2:00"),
                        Campo::color("Color", &hex(col)),
                    ],
                )
            }
            Grafico::Reloj => {
                let (modo, col) = match fuente {
                    Some(Fuente::Reloj { modo, color }) => (modo, color),
                    _ => (ModoReloj::Hora12, 0xC8102E),
                };
                let formato = match modo {
                    ModoReloj::Hora12 => "12 h (3:45 p. m.)",
                    ModoReloj::Hora24 => "24 h (15:45)",
                    ModoReloj::EnVivo => "En vivo (tiempo transmitiendo)",
                };
                (
                    "Reloj",
                    "«En vivo» muestra cuánto llevas transmitiendo (corre solo mientras transmites).".to_string(),
                    vec![
                        Campo::opciones("Formato", &["12 h (3:45 p. m.)", "24 h (15:45)", "En vivo (tiempo transmitiendo)"], formato),
                        Campo::color("Color", &hex(col)),
                    ],
                )
            }
            Grafico::Resultados => {
                let (ti, nota, filas, pct) = match fuente {
                    Some(Fuente::Resultados {
                        titulo,
                        nota,
                        filas,
                        en_porcentaje,
                    }) => (titulo, nota, filas, en_porcentaje),
                    _ => (
                        "Resultados".into(),
                        "Boletín 1 · 0 % de mesas informadas".into(),
                        vec![],
                        true,
                    ),
                };
                let mut campos = vec![
                    Campo::texto("Título", &ti, "Elección presidencial"),
                    Campo::texto(
                        "Nota de abajo (vacía = sin nota)",
                        &nota,
                        "Boletín 3 · 62 % de mesas",
                    ),
                ];
                for i in 0..6 {
                    let valor = filas
                        .get(i)
                        .map(|f| {
                            let v = if pct {
                                format!("{} %", f.valor).replace('.', ",")
                            } else {
                                obs_core::resultados::miles(f.valor)
                            };
                            format!("{} | {v} | {}", f.nombre, hex(f.color))
                        })
                        .unwrap_or_default();
                    let ejemplo = [
                        "Candidato A | 45,2 % | #C8102E",
                        "Candidato B | 38,9 % | #0A3D91",
                    ]
                    .get(i)
                    .copied()
                    .unwrap_or("");
                    campos.push(Campo::texto(
                        &format!("Candidato {}", i + 1),
                        &valor,
                        ejemplo,
                    ));
                }
                (
                    "Tablero de resultados",
                    format!("Escribe cada candidato como «Nombre | votos o % | #color». Si escribes %, se muestran tal cual; si son votos, la app calcula el porcentaje. Se ordenan de mayor a menor. Vuelve a abrir este cuadro (lápiz) para actualizar las cifras. Colores: {colores}."),
                    campos,
                )
            }
            Grafico::Cuenta => {
                let (ti, s, col, d) = match fuente {
                    Some(Fuente::Cuenta {
                        titulo,
                        segundos,
                        color,
                        despues,
                        ..
                    }) => (titulo, segundos, color, despues),
                    _ => (
                        "Empezamos en".into(),
                        300,
                        0xC8102E,
                        Some(self.proyecto.escena().id),
                    ),
                };
                let sig = d
                    .and_then(|d| self.proyecto.escenas.iter().find(|e| e.id == d))
                    .map(|e| e.nombre.clone())
                    .unwrap_or_default();
                (
                    "Pantalla de espera",
                    "Crea la escena «Empezamos pronto» con una cuenta regresiva a pantalla completa. La cuenta arranca sola al entrar a esa escena y, al llegar a cero, pasa a la escena que elijas.".to_string(),
                    vec![
                        Campo::texto("Título", &ti, "Empezamos en"),
                        Campo::texto("Tiempo (minutos o m:ss)", &format!("{}:{:02}", s / 60, s % 60), "5:00"),
                        Campo::color("Color", &hex(col)),
                        {
                            let mut ops: Vec<&str> = vec!["Quedarse aquí"];
                            ops.extend(self.proyecto.escenas.iter().map(|e| e.nombre.as_str()));
                            let actual = if sig.is_empty() { "Quedarse aquí" } else { sig.as_str() };
                            Campo::opciones("Al terminar, pasar a", &ops, actual)
                        },
                    ],
                )
            }
        };
        let rx = formularios::pedir(
            titulo,
            &info,
            campos,
            if editar { "Guardar" } else { "Agregar" },
        );
        self.pendientes.push(Pendiente::Grafico(g, id, rx));
    }

    fn aplicar_grafico(
        &mut self,
        g: Grafico,
        id: Option<u64>,
        v: &[String],
        cx: &mut Context<Self>,
    ) {
        if g == Grafico::Cuenta {
            self.aplicar_cuenta(id, v, cx);
            return;
        }
        if g == Grafico::Resultados {
            self.aplicar_resultados(id, v, cx);
            return;
        }
        if g == Grafico::Reloj {
            let x = v[0].trim().to_lowercase();
            let modo = if x.starts_with("24") {
                ModoReloj::Hora24
            } else if x.contains("viv") {
                ModoReloj::EnVivo
            } else {
                ModoReloj::Hora12
            };
            let color = parse_color(&v[1]).map(|c| c >> 8).unwrap_or(0xC8102E);
            if let Some(i) = id {
                if let Some(c) = self.proyecto.capa_mut(i) {
                    c.fuente = Fuente::Reloj { modo, color };
                }
                self.cambio(cx);
            }
            return;
        }
        let color = |i: usize, defecto: u32| parse_color(&v[i]).map(|c| c >> 8).unwrap_or(defecto);
        let (nombre, fuente, h, vert) = match g {
            Grafico::Cuenta | Grafico::Resultados | Grafico::Reloj => return,
            Grafico::Zocalo => (
                format!("Zócalo: {}", resumen(&v[0])),
                Fuente::Zocalo {
                    nombre: v[0].trim().to_string(),
                    cargo: v[1].trim().to_string(),
                    color: color(2, 0xC8102E),
                },
                Rect {
                    x: 0.04,
                    y: 0.74,
                    w: 0.42,
                    h: 0.13,
                },
                Rect {
                    x: 0.04,
                    y: 0.62,
                    w: 0.8,
                    h: 0.08,
                },
            ),
            Grafico::Cintillo => (
                format!("Cintillo: {}", resumen(&v[0])),
                Fuente::Cintillo {
                    titulo: v[0].trim().to_string(),
                    texto: v[1].trim().to_string(),
                    color: color(2, 0xC8102E),
                    velocidad: v[3].trim().parse::<u32>().unwrap_or(120).clamp(20, 600),
                },
                Rect {
                    x: 0.0,
                    y: 0.925,
                    w: 1.0,
                    h: 0.0375 * 2.0,
                },
                Rect {
                    x: 0.0,
                    y: 0.94,
                    w: 1.0,
                    h: 0.04,
                },
            ),
            Grafico::Temporizador => {
                let segundos = leer_tiempo(&v[1]).unwrap_or(120).clamp(1, 99 * 60);
                // Al editar se conserva el id (y su estado).
                let id_reloj = id
                    .and_then(|i| self.proyecto.escena().capas.iter().find(|c| c.id == i))
                    .and_then(|c| match &c.fuente {
                        Fuente::Temporizador { id, .. } => Some(*id),
                        _ => None,
                    })
                    .unwrap_or_else(id_reloj_nuevo);
                let etiqueta = v[0].trim().to_string();
                (
                    if etiqueta.is_empty() {
                        "Temporizador".to_string()
                    } else {
                        format!("Temporizador: {}", resumen(&etiqueta))
                    },
                    Fuente::Temporizador {
                        id: id_reloj,
                        etiqueta,
                        segundos,
                        color: color(2, 0x0A3D91),
                    },
                    Rect {
                        x: 0.70,
                        y: 0.04,
                        w: 0.26,
                        h: 0.09,
                    },
                    Rect {
                        x: 0.25,
                        y: 0.04,
                        w: 0.5,
                        h: 0.05,
                    },
                )
            }
        };
        match id {
            Some(i) => {
                if let Some(c) = self.proyecto.capa_mut(i) {
                    c.fuente = fuente;
                    c.nombre = nombre;
                }
                self.cambio(cx);
            }
            None => self.agregar_capa(nombre, fuente, h, vert, 4.0, cx),
        }
    }

    fn aplicar_resultados(&mut self, id: Option<u64>, v: &[String], cx: &mut Context<Self>) {
        let paleta = [0xC8102E, 0x0A3D91, 0x00843D, 0xE87722, 0x5B2C83, 0xE0A800];
        let mut filas = Vec::new();
        let mut alguno_pct = false;
        for (i, s) in v.iter().skip(2).enumerate() {
            if let Some((f, pct)) = obs_core::resultados::leer_fila(s, paleta[i % paleta.len()]) {
                alguno_pct |= pct;
                filas.push(f);
            }
        }
        if filas.is_empty() {
            self.avisar("Escribe al menos un candidato: «Nombre | votos o % | #color»");
            self.refrescar(cx);
            return;
        }
        let fuente = Fuente::Resultados {
            titulo: v[0].trim().to_string(),
            nota: v[1].trim().to_string(),
            filas,
            en_porcentaje: alguno_pct,
        };
        match id {
            Some(i) => {
                if let Some(c) = self.proyecto.capa_mut(i) {
                    c.fuente = fuente;
                }
                self.cambio(cx);
            }
            None => self.agregar_capa(
                "Resultados".into(),
                fuente,
                Rect {
                    x: 0.25,
                    y: 0.1,
                    w: 0.5,
                    h: 0.7,
                },
                Rect {
                    x: 0.04,
                    y: 0.15,
                    w: 0.92,
                    h: 0.45,
                },
                1.0,
                cx,
            ),
        }
    }

    /// Reloj en la esquina de arriba a la derecha.
    pub fn agregar_reloj(&mut self, modo: ModoReloj, cx: &mut Context<Self>) {
        let nombre = match modo {
            ModoReloj::EnVivo => "Tiempo en vivo",
            _ => "Reloj",
        };
        self.agregar_capa(
            nombre.into(),
            Fuente::Reloj {
                modo,
                color: 0xC8102E,
            },
            Rect {
                x: 0.80,
                y: 0.03,
                w: 0.17,
                h: 0.06,
            },
            Rect {
                x: 0.55,
                y: 0.02,
                w: 0.42,
                h: 0.04,
            },
            1.0,
            cx,
        );
        if modo == ModoReloj::EnVivo {
            self.avisar("Marca 0:00 hasta que empieces a transmitir");
        }
    }

    /// Retraso de seguridad: lo que todavía no salió al aire no sale.
    pub fn tapar(&mut self, cx: &mut Context<Self>) {
        let Some(m) = &self.motor else {
            return;
        };
        let s = m.retraso_en_curso();
        if s == 0 {
            self.avisar("«Tapar» funciona cuando transmites con retraso de seguridad (Ajustes)");
        } else {
            m.tapar();
            log::warn!("Tapar: se borraron los últimos {s} s antes de salir al aire");
            self.avisar(format!(
                "Tapado: los últimos {s} s no salen al aire (la transmisión sigue)"
            ));
        }
        self.refrescar(cx);
    }

    /// Elegir el video del stinger.
    pub fn elegir_stinger(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Elegir stinger".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(rutas))) = rx.await else {
                return;
            };
            let Some(r) = rutas.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |v, cx| {
                let ext = r
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if !Sis::EXTENSIONES_VIDEO.contains(&ext.as_str()) {
                    v.avisar("Elige un video MOV (con transparencia) o MP4");
                    v.refrescar(cx);
                    return;
                }
                log::info!("Stinger elegido (.{ext})");
                v.proyecto.ajustes.stinger_ruta = Some(r.to_string_lossy().to_string());
                v.proyecto.ajustes.transicion = Transicion::Stinger;
                v.cambio(cx);
            });
        })
        .detach();
    }

    /// Agrega la capa de subtítulos (una por escena).
    pub fn agregar_subtitulos(&mut self, cx: &mut Context<Self>) {
        if self
            .proyecto
            .escena()
            .capas
            .iter()
            .any(|c| matches!(c.fuente, Fuente::Subtitulos {}))
        {
            self.avisar("Esta escena ya tiene subtítulos");
            self.refrescar(cx);
            return;
        }
        self.agregar_capa(
            "Subtítulos en vivo".into(),
            Fuente::Subtitulos {},
            Rect {
                x: 0.1,
                y: 0.78,
                w: 0.8,
                h: 0.1,
            },
            Rect {
                x: 0.04,
                y: 0.7,
                w: 0.92,
                h: 0.08,
            },
            1.0,
            cx,
        );
        log::info!("Subtítulos agregados");
        self.avisar("La primera vez macOS te pide permiso de «Reconocimiento de voz»: acéptalo");
    }

    fn aplicar_cuenta(&mut self, id: Option<u64>, v: &[String], cx: &mut Context<Self>) {
        let segundos = leer_tiempo(&v[1]).unwrap_or(300).clamp(5, 99 * 60);
        let color = parse_color(&v[2]).map(|c| c >> 8).unwrap_or(0xC8102E);
        let buscada = if v[3] == "Quedarse aquí" {
            String::new()
        } else {
            v[3].trim().to_lowercase()
        };
        let despues = self
            .proyecto
            .escenas
            .iter()
            .find(|e| !buscada.is_empty() && e.nombre.trim().to_lowercase() == buscada)
            .map(|e| e.id);
        if !buscada.is_empty() && despues.is_none() {
            self.avisar(format!(
                "No encontré la escena «{}»: al terminar la cuenta te quedas en la pantalla de espera",
                v[3].trim()
            ));
        }
        let id_reloj = id
            .and_then(|i| self.proyecto.escena().capas.iter().find(|c| c.id == i))
            .and_then(|c| match &c.fuente {
                Fuente::Cuenta { id, .. } => Some(*id),
                _ => None,
            })
            .unwrap_or_else(id_reloj_nuevo);
        let titulo = v[0].trim().to_string();
        let fuente = Fuente::Cuenta {
            id: id_reloj,
            titulo,
            segundos,
            color,
            despues,
        };
        match id {
            Some(i) => {
                if let Some(c) = self.proyecto.capa_mut(i) {
                    c.fuente = fuente;
                }
            }
            None => {
                self.proyecto.crear_pantalla_espera(fuente);
                self.seleccion = None;
                log::info!("Pantalla de espera creada ({segundos} s)");
            }
        }
        self.cambio(cx);
    }

    /// Arranca la cuenta regresiva al entrar a su escena y, al llegar a cero, pasa a la siguiente.
    /// Devuelve si hay que redibujar.
    fn revisar_cuenta(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(m) = self.motor.clone() else {
            return false;
        };
        let actual = self.proyecto.escena().id;
        let cuenta = self.proyecto.cuenta_activa();
        if self.escena_vista != Some(actual) {
            // Al abrir la app no arranca sola: solo al cambiar de escena.
            let al_abrir = self.escena_vista.is_none();
            self.escena_vista = Some(actual);
            if let (false, Some((id, s, _))) = (al_abrir, cuenta) {
                m.temporizador(id, s, AccionReloj::Reiniciar);
                m.temporizador(id, s, AccionReloj::Alternar);
                return true;
            }
        }
        if let Some((id, s, Some(sig))) = cuenta {
            let (ms, corre) = m.estado_temporizador(id, s);
            if corre && ms <= 0 && sig != self.proyecto.escena_activa {
                m.temporizador(id, s, AccionReloj::Reiniciar);
                log::info!("Cuenta regresiva terminada: cambio de escena");
                self.ir_a_escena(sig, cx);
                return true;
            }
        }
        false
    }

    /// Temporizadores de la escena: (id de capa, id del reloj, segundos, etiqueta, corriendo, ms restantes).
    pub fn temporizadores(&self) -> Vec<(u64, u64, u32, String, bool, i64)> {
        let Some(m) = &self.motor else {
            return vec![];
        };
        self.proyecto
            .escena()
            .capas
            .iter()
            .filter_map(|c| match &c.fuente {
                Fuente::Temporizador {
                    id,
                    etiqueta,
                    segundos,
                    ..
                } => {
                    let (ms, corre) = m.estado_temporizador(*id, *segundos);
                    Some((c.id, *id, *segundos, etiqueta.clone(), corre, ms))
                }
                Fuente::Cuenta {
                    id,
                    titulo,
                    segundos,
                    ..
                } => {
                    let (ms, corre) = m.estado_temporizador(*id, *segundos);
                    Some((c.id, *id, *segundos, titulo.clone(), corre, ms.max(0)))
                }
                _ => None,
            })
            .collect()
    }

    pub fn controlar_temporizador(
        &mut self,
        id: u64,
        segundos: u32,
        a: AccionReloj,
        cx: &mut Context<Self>,
    ) {
        if let Some(m) = &self.motor {
            m.temporizador(id, segundos, a);
        }
        self.refrescar(cx);
    }

    /// ⌘T: inicia o pausa el temporizador elegido (o el primero de la escena).
    pub fn alternar_temporizador(&mut self, cx: &mut Context<Self>) {
        let ts = self.temporizadores();
        let t = ts
            .iter()
            .find(|t| Some(t.0) == self.seleccion)
            .or(ts.first())
            .map(|t| (t.1, t.2));
        match t {
            Some((id, s)) => self.controlar_temporizador(id, s, AccionReloj::Alternar, cx),
            None => {
                self.avisar("No hay temporizadores en esta escena: agrégalo con + → Temporizador");
                self.refrescar(cx);
            }
        }
    }

    /// Abre o cierra la ventana Proyector (la salida limpia, para compartirla en Teams o Zoom).
    pub fn alternar_proyector(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.proyector.take() {
            if p.update(cx, |_, window, _| window.remove_window()).is_ok() {
                return;
            }
        }
        let Some(ranura) = self.motor.as_ref().map(|m| m.vista(Lienzo::Horizontal)) else {
            return;
        };
        // Abrir fuera de esta actualización: la ventana nueva se dibuja al abrirse.
        cx.spawn(async move |this, cx| {
            let r = cx.update(|cx| {
                let bounds =
                    gpui::Bounds::centered(None, gpui::size(gpui::px(960.), gpui::px(540.)), cx);
                cx.open_window(
                    gpui::WindowOptions {
                        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                        titlebar: Some(gpui::TitlebarOptions {
                            title: Some(format!("{} – Proyector", obs_core::NOMBRE_APP).into()),
                            appears_transparent: false,
                            traffic_light_position: None,
                        }),
                        ..Default::default()
                    },
                    move |_, cx| cx.new(|_| crate::vista::VistaProyector(ranura)),
                )
            });
            let _ = this.update(cx, |v, cx| {
                match r {
                    Ok(Ok(h)) => {
                        v.proyector = Some(h);
                        v.avisar("Proyector abierto. En Teams: Compartir → Ventana → «Proyector», con «Incluir el sonido de la computadora»");
                        log::info!("Proyector abierto");
                    }
                    Ok(Err(e)) => {
                        log::warn!("Proyector: {e}");
                        v.avisar("No se pudo abrir el proyector");
                    }
                    Err(_) => {}
                }
                v.refrescar(cx);
            });
        })
        .detach();
    }

    /// Invitado de una reunión de Microsoft Teams: captura la ventana de la reunión.
    pub fn pedir_teams(&mut self) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Sis::listar_ventanas().map(|l| {
                l.into_iter()
                    .filter(|v| v.app.to_lowercase().contains("teams"))
                    .collect::<Vec<_>>()
            }));
        });
        self.pendientes.push(Pendiente::ListaTeams(rx));
    }

    pub fn pedir_chat(&mut self) {
        let rx = formularios::pedir(
            "Agregar chat",
            "Pega el link de tu directo de YouTube (o de YouTube Studio) o el de tu canal de Twitch. El chat aparece como la ventana de chat, con su fondo oscuro.",
            vec![Campo::texto("Link del directo o canal", "", "https://www.youtube.com/watch?v=…")],
            "Agregar",
        );
        self.pendientes.push(Pendiente::Chat(rx));
    }

    fn aplicar_chat(&mut self, entrada: &str, cx: &mut Context<Self>) {
        let Some(chat) = obs_core::chat::reconocer(entrada) else {
            self.avisar(
                "No reconocí el link. Pega el de tu directo de YouTube o tu canal de Twitch",
            );
            self.refrescar(cx);
            return;
        };
        self.agregar_capa(
            chat.nombre(),
            Fuente::Navegador {
                url: chat.url(),
                ancho: 420,
                alto: 720,
                css: chat.css().to_string(),
            },
            Rect {
                x: 0.72,
                y: 0.08,
                w: 0.26,
                h: 0.84,
            },
            Rect {
                x: 0.04,
                y: 0.5,
                w: 0.92,
                h: 0.3,
            },
            420.0 / 720.0,
            cx,
        );
    }

    /// Pasa de página en la presentación elegida (o la visible de más arriba).
    pub fn pagina(&mut self, delta: i32, cx: &mut Context<Self>) {
        let Some(id) = self.proyecto.presentacion_activa(self.seleccion) else {
            return;
        };
        let total = self
            .proyecto
            .escena()
            .capas
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| self.motor.as_ref()?.info_fuente(&c.fuente).paginas)
            .unwrap_or(1) as u32;
        if self.proyecto.pasar_pagina(id, delta, total) {
            self.cambio(cx);
        }
    }

    /// (página, total, nombre) de la presentación activa, para la barra de control.
    pub fn estado_presentacion(&self) -> Option<(u32, usize, String)> {
        let id = self.proyecto.presentacion_activa(self.seleccion)?;
        let c = self.proyecto.escena().capas.iter().find(|c| c.id == id)?;
        let Fuente::Presentacion { pagina, .. } = &c.fuente else {
            return None;
        };
        let total = self
            .motor
            .as_ref()?
            .info_fuente(&c.fuente)
            .paginas
            .unwrap_or(0);
        Some((*pagina, total, c.nombre.clone()))
    }

    /// Nueva fuente de navegador (`id` = None) o edición de una existente.
    pub fn pedir_navegador(&mut self, id: Option<u64>) {
        let actual = id
            .and_then(|i| self.proyecto.escena().capas.iter().find(|c| c.id == i))
            .and_then(|c| match &c.fuente {
                Fuente::Navegador {
                    url, ancho, alto, ..
                } => Some((url.clone(), *ancho, *alto)),
                _ => None,
            })
            .unwrap_or((String::new(), 800, 600));
        let rx = formularios::pedir(
            if id.is_some() {
                "Editar navegador"
            } else {
                "Agregar navegador"
            },
            "Pega la dirección de tus alertas o del chat (StreamElements, Streamlabs, el chat emergente de Twitch o YouTube…). El fondo de la página queda transparente.",
            vec![
                Campo::texto("Dirección", &actual.0, "https://"),
                Campo::texto("Ancho", &actual.1.to_string(), "800"),
                Campo::texto("Alto", &actual.2.to_string(), "600"),
            ],
            if id.is_some() { "Guardar" } else { "Agregar" },
        );
        self.pendientes.push(Pendiente::Navegador(id, rx));
    }

    fn aplicar_navegador(&mut self, id: Option<u64>, v: &[String], cx: &mut Context<Self>) {
        let url = v[0].trim().to_string();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            self.avisar("La dirección debe empezar con https://");
            self.refrescar(cx);
            return;
        }
        let ancho = v[1].trim().parse::<u32>().unwrap_or(800).clamp(100, 3840);
        let alto = v[2].trim().parse::<u32>().unwrap_or(600).clamp(100, 2160);
        // El nombre visible es solo el dominio: la dirección completa puede llevar un token.
        let nombre = obs_core::escenario::dominio(&url);
        match id {
            Some(i) => {
                if let Some(c) = self.proyecto.capa_mut(i) {
                    // Al editar se conserva el CSS (el del chat, por ejemplo).
                    let css = match &c.fuente {
                        Fuente::Navegador { css, .. } => css.clone(),
                        _ => String::new(),
                    };
                    c.fuente = Fuente::Navegador {
                        url,
                        ancho,
                        alto,
                        css,
                    };
                    c.nombre = nombre;
                }
                self.cambio(cx);
            }
            None => self.agregar_capa(
                nombre,
                Fuente::Navegador {
                    url,
                    ancho,
                    alto,
                    css: String::new(),
                },
                Rect {
                    x: 0.6,
                    y: 0.05,
                    w: 0.36,
                    h: 0.5,
                },
                Rect {
                    x: 0.05,
                    y: 0.55,
                    w: 0.9,
                    h: 0.35,
                },
                ancho as f32 / alto as f32,
                cx,
            ),
        }
    }

    fn aplicar_texto(&mut self, id: Option<u64>, v: &[String], cx: &mut Context<Self>) {
        let texto = v[0].replace("\\n", "\n");
        let tamano = v[1].trim().parse::<f32>().unwrap_or(64.0).clamp(8.0, 400.0);
        let color = parse_color(&v[2]).unwrap_or(0xFFFF_FFFF);
        let fondo = parse_color(&v[3]);
        let fuente = Fuente::Texto {
            texto: texto.clone(),
            tamano,
            color,
            fondo,
        };
        match id {
            Some(i) => {
                if let Some(c) = self.proyecto.capa_mut(i) {
                    c.fuente = fuente;
                    c.nombre = resumen(&texto);
                }
                self.cambio(cx);
            }
            None => self.agregar_capa(
                resumen(&texto),
                fuente,
                Rect {
                    x: 0.04,
                    y: 0.80,
                    w: 0.5,
                    h: 0.14,
                },
                Rect {
                    x: 0.05,
                    y: 0.06,
                    w: 0.9,
                    h: 0.1,
                },
                4.0,
                cx,
            ),
        }
    }

    pub fn pedir_renombrar_capa(&mut self, id: u64) {
        let nombre = self
            .proyecto
            .escena()
            .capas
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.nombre.clone())
            .unwrap_or_default();
        let rx = formularios::pedir(
            "Renombrar fuente",
            "",
            vec![Campo::texto("Nombre", &nombre, "")],
            "Guardar",
        );
        self.pendientes.push(Pendiente::RenombrarCapa(id, rx));
    }

    pub fn pedir_renombrar_escena(&mut self, i: usize) {
        let nombre = self
            .proyecto
            .escenas
            .get(i)
            .map(|e| e.nombre.clone())
            .unwrap_or_default();
        let rx = formularios::pedir(
            "Renombrar escena",
            "",
            vec![Campo::texto("Nombre", &nombre, "")],
            "Guardar",
        );
        self.pendientes.push(Pendiente::RenombrarEscena(i, rx));
    }

    pub fn pedir_borrar_escena(&mut self, i: usize) {
        if self.proyecto.escenas.len() <= 1 {
            self.avisar("Tiene que quedar al menos una escena");
            return;
        }
        let nombre = self
            .proyecto
            .escenas
            .get(i)
            .map(|e| e.nombre.clone())
            .unwrap_or_default();
        let rx = formularios::confirmar(
            &format!("¿Borrar «{nombre}»?"),
            "Se borran también sus fuentes.",
            "Borrar",
        );
        self.pendientes.push(Pendiente::BorrarEscena(i, rx));
    }

    // ---------- Destinos ----------

    pub fn pedir_destino_nuevo(&mut self) {
        self.formulario_destino(None);
    }

    pub fn pedir_editar_destino(&mut self, id: u64) {
        self.formulario_destino(Some(id));
    }

    /// Formulario de destino: plataforma (rellena nombre, servidor y lienzo), clave oculta,
    /// lienzo, si se usa al transmitir y prueba de conexión.
    fn formulario_destino(&mut self, id: Option<u64>) {
        let d = id.and_then(|id| self.proyecto.destinos.iter().find(|d| d.id == id).cloned());
        let nombre_preset = |p: &str| p.split(" (").next().unwrap_or(p).to_string();
        // Una opción por preset, en el mismo orden (los rellenos van por posición).
        let plataformas: Vec<&str> = PRESETS.iter().map(|p| p.0).collect();
        let lienzo_txt = |l: Lienzo| match l {
            Lienzo::Horizontal => "Horizontal (16:9)",
            Lienzo::Vertical => "Vertical (9:16)",
        };
        // Al editar: la plataforma que coincide con su servidor y su lienzo.
        let plataforma = match &d {
            Some(d) => PRESETS
                .iter()
                .find(|p| !p.1.is_empty() && p.1 == d.url && p.2 == d.lienzo)
                .or_else(|| PRESETS.iter().find(|p| p.1.is_empty() && p.2 == d.lienzo))
                .map(|p| p.0)
                .unwrap_or(PRESETS[0].0),
            None => PRESETS[0].0,
        };
        let (nombre, url, lienzo, activo) = match &d {
            Some(d) => (d.nombre.clone(), d.url.clone(), d.lienzo, d.activo),
            None => (
                nombre_preset(PRESETS[0].0),
                PRESETS[0].1.to_string(),
                PRESETS[0].2,
                true,
            ),
        };
        let tiene_clave = id.map(|i| Sis::leer_clave(i).is_some()).unwrap_or(false);
        let campos = vec![
            Campo::opciones("Plataforma", &plataformas, plataforma)
                .rellena(1, PRESETS.iter().map(|p| nombre_preset(p.0)).collect())
                .rellena(2, PRESETS.iter().map(|p| p.1.to_string()).collect())
                .rellena(
                    4,
                    PRESETS
                        .iter()
                        .map(|p| lienzo_txt(p.2).to_string())
                        .collect(),
                ),
            Campo::texto("Nombre", &nombre, "Mi canal"),
            Campo::texto("Servidor (URL)", &url, "rtmp://servidor/app").ayuda(
                "Lo da la plataforma junto a la clave (en Twitch y YouTube ya viene puesto).",
            ),
            Campo::secreto("Clave de transmisión", "").ayuda(if tiene_clave {
                "Déjala vacía para mantener la que ya tienes guardada."
            } else if cfg!(windows) {
                "Se guarda en el Administrador de credenciales de Windows, nunca en archivos."
            } else {
                "Se guarda en el Llavero de macOS, nunca en archivos."
            }),
            Campo::opciones(
                "Lienzo",
                &["Horizontal (16:9)", "Vertical (9:16)"],
                lienzo_txt(lienzo),
            )
            .ayuda("Vertical para TikTok, Shorts y Reels."),
            Campo::interruptor("Usar al transmitir", activo),
            Campo::probar_rtmp(2),
        ];
        let titulo = match &d {
            Some(d) => format!("Editar {}", d.nombre),
            None => "Nuevo destino".to_string(),
        };
        let rx = formularios::pedir(
            &titulo,
            "¿A dónde quieres transmitir?",
            campos,
            if id.is_some() { "Guardar" } else { "Agregar" },
        );
        self.pendientes.push(Pendiente::FormDestino(id, rx));
    }

    pub fn pedir_borrar_destino(&mut self, id: u64) {
        let nombre = self
            .proyecto
            .destinos
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.nombre.clone())
            .unwrap_or_default();
        let rx = formularios::confirmar(
            &format!("¿Borrar el destino «{nombre}»?"),
            "También se borra su clave del Llavero.",
            "Borrar",
        );
        self.pendientes.push(Pendiente::BorrarDestino(id, rx));
    }

    /// `v`: plataforma, nombre, servidor, clave, lienzo, usar al transmitir (y la prueba).
    fn guardar_destino(&mut self, id: Option<u64>, v: &[String], cx: &mut Context<Self>) {
        let nombre = v[1].trim().to_string();
        let url = v[2].trim().to_string();
        let clave = v[3].trim().to_string();
        let lienzo = if v[4].starts_with("Vertical") {
            Lienzo::Vertical
        } else {
            Lienzo::Horizontal
        };
        let activo = v[5] == "1";
        if let Err(e) = obs_core::rtmp::UrlRtmp::parse(&url) {
            self.avisar(format!("URL inválida: {e}"));
            return;
        }
        let id = match id {
            Some(id) => {
                if let Some(d) = self.proyecto.destinos.iter_mut().find(|d| d.id == id) {
                    d.nombre = if nombre.is_empty() {
                        d.nombre.clone()
                    } else {
                        nombre
                    };
                    d.url = url;
                    d.lienzo = lienzo;
                    d.activo = activo;
                }
                if lienzo == Lienzo::Vertical {
                    self.proyecto.ajustes.vertical_activo = true;
                }
                id
            }
            None => {
                let id = self.proyecto.nuevo_id();
                self.proyecto.destinos.push(Destino {
                    id,
                    nombre: if nombre.is_empty() {
                        "Destino".into()
                    } else {
                        nombre
                    },
                    url,
                    lienzo,
                    activo,
                });
                if lienzo == Lienzo::Vertical {
                    self.proyecto.ajustes.vertical_activo = true;
                }
                id
            }
        };
        if !clave.is_empty() {
            if let Err(e) = Sis::guardar_clave(id, &clave) {
                self.avisar(e);
            }
        }
        self.cambio(cx);
    }

    // ---------- Transmisión y grabación ----------

    pub fn alternar_transmision(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.motor.clone() else { return };
        if self.toque_repetido() {
            return;
        }
        if m.transmitiendo() {
            log::info!("Transmisión detenida por el usuario");
            m.detener_transmision();
            self.inicio_vivo = None;
            self.avisar("Transmisión detenida");
        } else {
            let mut lista = Vec::new();
            let mut sin_clave = Vec::new();
            for d in self.proyecto.destinos.iter().filter(|d| d.activo) {
                match Sis::leer_clave(d.id) {
                    Some(k) if !k.is_empty() => lista.push((d.clone(), k)),
                    _ => sin_clave.push(d.nombre.clone()),
                }
            }
            if !sin_clave.is_empty() {
                self.avisar(format!("Falta la clave de: {}", sin_clave.join(", ")));
            }
            if lista.is_empty() {
                if self.proyecto.destinos.is_empty() {
                    self.pedir_destino_nuevo();
                }
                self.refrescar(cx);
                return;
            }
            log::info!("Transmitiendo a {} destino(s)", lista.len());
            m.iniciar_transmision(lista);
            self.inicio_vivo = Some(Instant::now());
            self.perdidos_al_empezar = m.estado().frames_perdidos.load(Ordering::Relaxed);
            if self.inicio_grabacion.is_none() {
                self.marcadores = None;
            }
        }
        self.refrescar(cx);
    }

    pub fn alternar_grabacion(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.motor.clone() else { return };
        if self.toque_repetido() {
            return;
        }
        if m.grabando() {
            if let Some(r) = m.detener_grabacion() {
                self.avisar(format!(
                    "Guardado: {}",
                    r.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                ));
                self.ultima_grabacion = Some(r);
            }
            self.inicio_grabacion = None;
            self.grabacion_actual = None;
            self.marcadores = None;
        } else {
            let r = almacen::nueva_grabacion(&self.proyecto);
            m.iniciar_grabacion(r.clone());
            self.grabacion_actual = Some(r);
            self.inicio_grabacion = Some(Instant::now());
            // Los marcadores pasan a anotarse junto a esta grabación.
            self.marcadores = None;
        }
        self.refrescar(cx);
    }

    /// ¿Algún destino está realmente al aire?
    pub fn alguno_en_vivo(&self) -> bool {
        self.motor
            .as_ref()
            .map(|m| {
                m.destinos()
                    .iter()
                    .any(|(_, s)| s.estado() == EstadoDestino::EnVivo)
            })
            .unwrap_or(false)
    }

    pub fn estado_destino(&self, id: u64) -> Option<(EstadoDestino, u64, String)> {
        let m = self.motor.as_ref()?;
        let (_, stats) = m.destinos().into_iter().find(|(d, _)| d.id == id)?;
        let err = stats
            .ultimo_error
            .lock()
            .map(|e| e.clone())
            .unwrap_or_default();
        Some((stats.estado(), stats.bytes.load(Ordering::Relaxed), err))
    }

    // ---------- Edición en la preview ----------

    pub fn aspecto_capa(&self, f: &Fuente) -> Option<f32> {
        self.motor.as_ref().and_then(|m| m.info_fuente(f).aspecto)
    }

    /// Rect visible de una capa (encajado sin deformar).
    pub fn rect_visible(&self, id: u64, lienzo: Lienzo) -> Option<Rect> {
        let c = self.proyecto.escena().capas.iter().find(|c| c.id == id)?;
        let aspecto_lienzo = aspecto(&self.proyecto, lienzo);
        let r = match lienzo {
            Lienzo::Horizontal => c.horizontal,
            Lienzo::Vertical => c.vertical,
        };
        Some(
            match self.aspecto_capa(&c.fuente).map(|a| c.filtros.aspecto(a)) {
                Some(a) => r.ajustar(a, aspecto_lienzo),
                None => r,
            },
        )
    }

    pub fn presionar(&mut self, lienzo: Lienzo, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(area) = self.area_video(lienzo) else {
            return;
        };
        let (nx, ny) = normalizar(area, pos);
        // ¿Asa de la capa seleccionada?
        if let Some(sel) = self.seleccion {
            if let Some(r) = self.rect_visible(sel, lienzo) {
                let ax = f32::from(area.origin.x) + (r.x + r.w) * f32::from(area.size.width);
                let ay = f32::from(area.origin.y) + (r.y + r.h) * f32::from(area.size.height);
                if (f32::from(pos.x) - ax).abs() < 14.0 && (f32::from(pos.y) - ay).abs() < 14.0 {
                    self.empezar(sel, lienzo, ModoArrastre::Escalar, pos);
                    self.refrescar(cx);
                    return;
                }
            }
        }
        let ids: Vec<u64> = self
            .proyecto
            .escena()
            .capas
            .iter()
            .rev()
            .filter(|c| c.visible)
            .map(|c| c.id)
            .collect();
        let tocada = ids.into_iter().find(|id| {
            self.rect_visible(*id, lienzo)
                .map(|r| r.contiene(nx, ny))
                .unwrap_or(false)
        });
        self.seleccion = tocada;
        if let Some(id) = tocada {
            self.empezar(id, lienzo, ModoArrastre::Mover, pos);
        }
        self.refrescar(cx);
    }

    fn empezar(&mut self, id: u64, lienzo: Lienzo, modo: ModoArrastre, pos: Point<Pixels>) {
        if let Some(c) = self
            .proyecto
            .escena()
            .capas
            .iter()
            .find(|c| c.id == id && !c.bloqueada)
        {
            let r = match lienzo {
                Lienzo::Horizontal => c.horizontal,
                Lienzo::Vertical => c.vertical,
            };
            self.arrastre = Some(Arrastre {
                capa: id,
                lienzo,
                modo,
                inicio: pos,
                rect_inicial: r,
            });
        }
    }

    pub fn mover(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(a) = self.arrastre else { return };
        let Some(area) = self.area_video(a.lienzo) else {
            return;
        };
        let dx = (f32::from(pos.x) - f32::from(a.inicio.x)) / f32::from(area.size.width).max(1.0);
        let dy = (f32::from(pos.y) - f32::from(a.inicio.y)) / f32::from(area.size.height).max(1.0);
        let r0 = a.rect_inicial;
        let nuevo = match a.modo {
            ModoArrastre::Mover => Rect {
                x: r0.x + dx,
                y: r0.y + dy,
                ..r0
            },
            ModoArrastre::Escalar => {
                // Escala uniforme desde la esquina superior izquierda.
                let f = ((r0.w + dx) / r0.w.max(0.01))
                    .max((r0.h + dy) / r0.h.max(0.01))
                    .max(0.05);
                Rect {
                    w: r0.w * f,
                    h: r0.h * f,
                    ..r0
                }
            }
        }
        .sujetar();
        if let Some(c) = self.proyecto.capa_mut(a.capa) {
            match a.lienzo {
                Lienzo::Horizontal => c.horizontal = nuevo,
                Lienzo::Vertical => c.vertical = nuevo,
            }
            self.cambio(cx);
        }
    }

    pub fn soltar(&mut self, cx: &mut Context<Self>) {
        if self.arrastre.take().is_some() {
            self.historial.registrar(&self.proyecto);
            self.refrescar(cx);
        }
    }

    /// Posiciones rápidas para la capa seleccionada.
    pub fn colocar(&mut self, lienzo: Lienzo, como: &str, cx: &mut Context<Self>) {
        let Some(id) = self.seleccion else { return };
        let al = aspecto(&self.proyecto, lienzo);
        let af = self
            .proyecto
            .escena()
            .capas
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| self.aspecto_capa(&c.fuente).map(|a| c.filtros.aspecto(a)))
            .unwrap_or(al);
        let r = match como {
            "llenar" => Rect::COMPLETO,
            "centro" => Rect {
                x: 0.2,
                y: 0.2,
                w: 0.6,
                h: 0.6,
            }
            .ajustar(af, al),
            "↖" => Rect::esquina(Esquina::SupIzq, 0.28, af, al),
            "↗" => Rect::esquina(Esquina::SupDer, 0.28, af, al),
            "↙" => Rect::esquina(Esquina::InfIzq, 0.28, af, al),
            "↘" => Rect::esquina(Esquina::InfDer, 0.28, af, al),
            "arriba" => Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 0.5,
            },
            "abajo" => Rect {
                x: 0.0,
                y: 0.5,
                w: 1.0,
                h: 0.5,
            },
            _ => return,
        };
        if let Some(c) = self.proyecto.capa_mut(id) {
            match lienzo {
                Lienzo::Horizontal => c.horizontal = r,
                Lienzo::Vertical => c.vertical = r,
            }
        }
        self.cambio(cx);
    }

    pub fn area_video(&self, lienzo: Lienzo) -> Option<Bounds<Pixels>> {
        let clave = match lienzo {
            Lienzo::Horizontal => "preview_h",
            Lienzo::Vertical => "preview_v",
        };
        let b = *self.medidas.borrow().get(clave)?;
        Some(encajar(b, aspecto(&self.proyecto, lienzo)))
    }

    // ---------- Audio ----------

    pub fn volumen_desde(
        &mut self,
        cual: &'static str,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(b) = self.medidas.borrow().get(cual).copied() else {
            return;
        };
        let f = ((f32::from(pos.x) - f32::from(b.origin.x)) / f32::from(b.size.width).max(1.0))
            .clamp(0.0, 1.0);
        // La barra llega hasta 150 %.
        let v = (f * 1.5 * 20.0).round() / 20.0;
        match cual {
            "vol_mic" => self.proyecto.ajustes.vol_mic = v,
            _ => self.proyecto.ajustes.vol_sistema = v,
        }
        self.cambio(cx);
    }

    pub fn alternar_sistema(&mut self, cx: &mut Context<Self>) {
        self.proyecto.ajustes.sistema_silenciado = !self.proyecto.ajustes.sistema_silenciado;
        self.cambio(cx);
    }

    pub fn alternar_mic(&mut self, cx: &mut Context<Self>) {
        self.proyecto.ajustes.mic_silenciado = !self.proyecto.ajustes.mic_silenciado;
        self.cambio(cx);
    }

    pub fn pedir_permiso_pantalla(&mut self) {
        if !Sis::pedir_pantalla() {
            Sis::abrir_ajustes(SeccionPrivacidad::Pantalla);
        }
        self.avisar("Después de dar el permiso, cierra y vuelve a abrir la app");
    }

    // ---------- Diagnóstico ----------

    pub fn copiar_diagnostico(&mut self, cx: &mut Context<Self>) {
        let mut extra: Vec<(String, String)> = Vec::new();
        extra.push((
            "Permiso pantalla".into(),
            Sis::permiso_pantalla().texto().into(),
        ));
        extra.push((
            "Permiso cámara".into(),
            Sis::permiso_camara().texto().into(),
        ));
        extra.push((
            "Permiso micrófono".into(),
            Sis::permiso_microfono().texto().into(),
        ));
        match &self.motor {
            Some(m) => {
                extra.push(("GPU composición".into(), m.gpu_nombre()));
                let a = &self.proyecto.ajustes;
                extra.push((
                    "Lienzo".into(),
                    format!(
                        "{}×{} @{} fps, {} kbps{}",
                        a.ancho,
                        a.alto,
                        a.fps,
                        a.bitrate_kbps,
                        if a.vertical_activo { " + vertical" } else { "" }
                    ),
                ));
                extra.push((
                    "Composición".into(),
                    format!(
                        "{} fps reales, {} ms/frame (máx {} ms, atraso máx {} ms), {} frames perdidos",
                        m.estado().fps_real.load(Ordering::Relaxed),
                        m.estado().ms_frame.load(Ordering::Relaxed),
                        m.estado().ms_max.load(Ordering::Relaxed),
                        m.estado().atraso_max.load(Ordering::Relaxed),
                        m.estado().frames_perdidos.load(Ordering::Relaxed)
                    ),
                ));
                let e = &m.estado().etapas_max;
                extra.push((
                    "Etapas (peor del último segundo)".into(),
                    format!(
                        "fuentes {} ms, subir imágenes {} ms, GPU {} ms, encoder {} ms",
                        e[0].load(Ordering::Relaxed),
                        e[1].load(Ordering::Relaxed),
                        e[2].load(Ordering::Relaxed),
                        e[3].load(Ordering::Relaxed)
                    ),
                ));
                extra.push(("Temperatura".into(), Sis::estado_termico().into()));
                extra.push((
                    "Encoder por hardware".into(),
                    if m.estado().hardware.load(Ordering::Relaxed) {
                        "sí".into()
                    } else {
                        "no / sin usar".into()
                    },
                ));
                extra.push((
                    "Micrófono".into(),
                    m.nombre_microfono()
                        .or_else(|| m.error_microfono().map(|e| format!("error: {e}")))
                        .unwrap_or_else(|| "apagado".into()),
                ));
                extra.push((
                    "Audio del sistema".into(),
                    if m.audio_sistema_activo() {
                        "activo".into()
                    } else {
                        m.error_audio_sistema()
                            .map(|e| format!("error: {e}"))
                            .unwrap_or("apagado".into())
                    },
                ));
                extra.push((
                    "Audio (bloques / desbordes)".into(),
                    format!(
                        "{} / {}",
                        m.control_audio().bloques.load(Ordering::Relaxed),
                        m.control_audio().subidas_desborde.load(Ordering::Relaxed)
                    ),
                ));
                for c in &self.proyecto.escena().capas {
                    let info = m.info_fuente(&c.fuente);
                    extra.push((
                        format!("Fuente «{}»", c.nombre),
                        format!(
                            "{}{}",
                            c.fuente.tipo_texto(),
                            info.error
                                .map(|e| format!(" — error: {e}"))
                                .unwrap_or_default()
                        ),
                    ));
                }
                for d in &self.proyecto.destinos {
                    let estado = self
                        .estado_destino(d.id)
                        .map(|(e, b, err)| {
                            format!(
                                "{} ({} MB enviados){}",
                                e.texto(),
                                b / 1_000_000,
                                if err.is_empty() {
                                    String::new()
                                } else {
                                    format!(" — {err}")
                                }
                            )
                        })
                        .unwrap_or_else(|| "detenido".into());
                    let host = obs_core::rtmp::UrlRtmp::parse(&d.url)
                        .map(|u| u.host)
                        .unwrap_or_default();
                    extra.push((
                        format!("Destino «{}»", d.nombre),
                        format!("{} {} — {}", d.lienzo.texto(), host, estado),
                    ));
                }
                if let Some((r, bytes)) = m.grabacion_en_curso() {
                    extra.push((
                        "Grabación".into(),
                        format!("{} ({} MB)", r.display(), bytes / 1_000_000),
                    ));
                }
            }
            None => extra.push((
                "Motor".into(),
                format!(
                    "no arrancó: {}",
                    self.error_motor.clone().unwrap_or_default()
                ),
            )),
        }
        let texto = crate::diagnostico::generar(
            self.actualizador.version_actual(),
            &self.estado_upd.describir(),
            extra,
        );
        cx.write_to_clipboard(ClipboardItem::new_string(texto));
        log::info!("Diagnóstico copiado");
        self.avisar("Diagnóstico copiado: pégalo en el chat");
        self.refrescar(cx);
    }

    pub fn alternar_tema(&mut self, cx: &mut Context<Self>) {
        self.proyecto.ajustes.tema = match self.proyecto.ajustes.tema {
            Tema::Oscuro => Tema::Crema,
            Tema::Crema => Tema::Oscuro,
        };
        self.cambio(cx);
    }
}

/// Calidades que se pueden elegir (pensadas para el i7 + Radeon 5300M).
pub const CALIDADES: &[(&str, u32, u32, u32, u32)] = &[
    (
        "1080p · 30 fps · 6000 kbps (recomendada)",
        1920,
        1080,
        30,
        6000,
    ),
    ("1080p · 60 fps · 9000 kbps", 1920, 1080, 60, 9000),
    ("720p · 30 fps · 4500 kbps", 1280, 720, 30, 4500),
    ("720p · 60 fps · 6000 kbps", 1280, 720, 60, 6000),
    (
        "1440p · 30 fps · 12000 kbps (solo grabación)",
        2560,
        1440,
        30,
        12000,
    ),
];

/// Mide CPU y RAM del equipo y de esta app cada 2 s, en segundo plano (macOS y Windows).
fn medir_uso() -> Arc<std::sync::Mutex<Equipo>> {
    use sysinfo::{ProcessesToUpdate, System};
    let uso = Arc::new(std::sync::Mutex::new(Equipo::default()));
    let u = uso.clone();
    std::thread::Builder::new()
        .name("uso".into())
        .spawn(move || {
            let mut sys = System::new();
            let pid = sysinfo::get_current_pid().ok();
            // Núcleos: la CPU de la app viene en "100 % = un núcleo".
            loop {
                if Arc::strong_count(&u) == 1 {
                    break;
                }
                sys.refresh_cpu_usage();
                sys.refresh_memory();
                if let Some(p) = pid {
                    sys.refresh_processes(ProcessesToUpdate::Some(&[p]), true);
                }
                let proceso = pid.and_then(|p| sys.process(p));
                if let Ok(mut g) = u.lock() {
                    g.cpu_total = sys.global_cpu_usage();
                    g.ram_total_mb = sys.total_memory() / (1 << 20);
                    g.ram_libre_mb = sys.available_memory() / (1 << 20);
                    if let Some(p) = proceso {
                        g.cpu_app = p.cpu_usage();
                        g.ram_app_mb = p.memory() / (1 << 20);
                    }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        })
        .ok();
    uso
}

/// Arranca micrófono y audio del sistema en segundo plano (pueden tardar o pedir permiso).
fn iniciar_audio(m: Arc<Motor>, mic_id: Option<String>, con_pantalla: bool) {
    std::thread::spawn(move || {
        match Sis::permiso_microfono() {
            Permiso::Concedido => m.poner_microfono(true, mic_id.as_deref()),
            Permiso::SinPreguntar => {
                let m2 = m.clone();
                Sis::pedir_av(true, move |ok| {
                    if ok {
                        m2.poner_microfono(true, mic_id.as_deref());
                    }
                });
            }
            Permiso::Denegado => log::warn!("Sin permiso de micrófono"),
        }
        if con_pantalla {
            m.poner_audio_sistema(true);
        }
    });
}

pub fn aspecto(p: &Proyecto, l: Lienzo) -> f32 {
    let a = &p.ajustes;
    match l {
        Lienzo::Horizontal => a.ancho as f32 / a.alto.max(1) as f32,
        Lienzo::Vertical => {
            let (w, h) = obs_core::escenario::vertical(a);
            w as f32 / h.max(1) as f32
        }
    }
}

/// Rect de un video con aspecto `aspecto` encajado (contain) dentro de `b`.
pub fn encajar(b: Bounds<Pixels>, aspecto: f32) -> Bounds<Pixels> {
    let (bw, bh) = (f32::from(b.size.width), f32::from(b.size.height));
    let (w, h) = if bw / bh.max(1.0) > aspecto {
        (bh * aspecto, bh)
    } else {
        (bw, bw / aspecto.max(0.01))
    };
    Bounds {
        origin: gpui::point(
            b.origin.x + gpui::px((bw - w) / 2.0),
            b.origin.y + gpui::px((bh - h) / 2.0),
        ),
        size: gpui::size(gpui::px(w), gpui::px(h)),
    }
}

fn normalizar(area: Bounds<Pixels>, pos: Point<Pixels>) -> (f32, f32) {
    (
        (f32::from(pos.x) - f32::from(area.origin.x)) / f32::from(area.size.width).max(1.0),
        (f32::from(pos.y) - f32::from(area.origin.y)) / f32::from(area.size.height).max(1.0),
    )
}

fn parse_color(s: &str) -> Option<u32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    u32::from_str_radix(s, 16).ok().map(|c| (c << 8) | 0xFF)
}

fn resumen(t: &str) -> String {
    let l = t.lines().next().unwrap_or("Texto").trim();
    let mut s: String = l.chars().take(24).collect();
    if l.chars().count() > 24 {
        s.push('…');
    }
    if s.is_empty() {
        "Texto".into()
    } else {
        s
    }
}

pub fn duracion(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

/// Convierte PowerPoint o Keynote a PDF (junto al archivo original) con Keynote, o PowerPoint
/// si Keynote no está. Si ya existe un PDF más nuevo que el original, se usa ese.
fn convertir_a_pdf(entrada: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let salida = entrada.with_extension("pdf");
    let fecha = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if let (Some(a), Some(b)) = (fecha(entrada), fecha(&salida)) {
        if b >= a {
            return Ok(salida);
        }
    }
    let (e, s) = (entrada.to_string_lossy(), salida.to_string_lossy());
    let keynote = [
        "on run argv",
        "set entrada to POSIX file (item 1 of argv)",
        "set salida to POSIX file (item 2 of argv)",
        "tell application \"Keynote\"",
        "set d to open entrada",
        "export d to salida as PDF",
        "close d saving no",
        "end tell",
        "end run",
    ];
    let powerpoint = [
        "on run argv",
        "set entrada to POSIX file (item 1 of argv)",
        "set salida to (item 2 of argv)",
        "tell application \"Microsoft PowerPoint\"",
        "open entrada",
        "save active presentation in salida as save as PDF",
        "close active presentation saving no",
        "end tell",
        "end run",
    ];
    let correr = |lineas: &[&str]| -> Result<(), String> {
        let mut c = std::process::Command::new("osascript");
        for l in lineas {
            c.arg("-e").arg(l);
        }
        let out = c.arg(&*e).arg(&*s).output().map_err(|x| x.to_string())?;
        if out.status.success() && salida.exists() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    };
    let hay = |app: &str| std::path::Path::new(&format!("/Applications/{app}.app")).exists();
    let mut errores = Vec::new();
    if hay("Keynote") {
        match correr(&keynote) {
            Ok(()) => return Ok(salida),
            Err(x) => errores.push(format!("Keynote: {x}")),
        }
    }
    if hay("Microsoft PowerPoint") {
        match correr(&powerpoint) {
            Ok(()) => return Ok(salida),
            Err(x) => errores.push(format!("PowerPoint: {x}")),
        }
    }
    if errores.is_empty() {
        Err("Para PowerPoint instala Keynote (gratis en la App Store) o exporta la presentación como PDF".into())
    } else {
        log::warn!("Conversión a PDF: {}", errores.join(" | "));
        Err("No se pudo convertir. Exporta la presentación como PDF y agrégala de nuevo".into())
    }
}

/// Id para el reloj de un temporizador o de una cuenta regresiva.
fn id_reloj_nuevo() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}

/// "2", "2:30" o "90s" → segundos.
fn leer_tiempo(s: &str) -> Option<u32> {
    let s = s.trim().to_lowercase();
    if let Some(x) = s.strip_suffix('s') {
        return x.trim().parse().ok();
    }
    match s.split_once(':') {
        Some((m, x)) => Some(m.trim().parse::<u32>().ok()? * 60 + x.trim().parse::<u32>().ok()?),
        None => s
            .replace(',', ".")
            .parse::<f32>()
            .ok()
            .map(|m| (m * 60.0).round() as u32),
    }
}
