//! Barra de menús de macOS y atajos de teclado.

use crate::ui::{Emergente, Estudio};
use gpui::{actions, App, KeyBinding, Menu, MenuItem, SystemMenuType, WindowHandle};

actions!(
    poderoso,
    [
        AcercaDe,
        Ocultar,
        OcultarOtras,
        MostrarTodas,
        Salir,
        NuevaEscena,
        DuplicarEscena,
        AgregarFuente,
        AbrirGrabaciones,
        Transmitir,
        Grabar,
        Ajustes,
        Deshacer,
        Rehacer,
        YaVuelvo,
        Marcador,
        Estadisticas,
        PruebaConexion,
        PaginaSiguiente,
        AgregarPresentacion,
        AgregarChat,
        AgregarZocalo,
        AgregarCintillo,
        AgregarTemporizador,
        AgregarTeams,
        AgregarCuenta,
        AgregarVideo,
        AgregarEncuesta,
        AgregarSubtitulos,
        AgregarResultados,
        AgregarReloj,
        AgregarTiempoEnVivo,
        Tapar,
        AlternarVideo,
        AlternarTemporizador,
        Proyector,
        PaginaAnterior,
        LienzoVertical,
        CambiarTema,
        Escena1,
        Escena2,
        Escena3,
        Escena4,
        Escena5,
        Escena6,
        Escena7,
        Escena8,
        Escena9,
        Minimizar,
        Zoom,
        CopiarDiagnostico,
        AbrirRegistros,
    ]
);

pub fn instalar(cx: &mut App, ventana: WindowHandle<Estudio>) {
    // Acciones que no necesitan el estudio.
    cx.on_action(|_: &Ocultar, cx| cx.hide());
    cx.on_action(|_: &OcultarOtras, cx| cx.hide_other_apps());
    cx.on_action(|_: &MostrarTodas, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Salir, cx| cx.quit());
    cx.on_action(|_: &AbrirRegistros, cx| {
        cx.open_url(&format!("file://{}", crate::logs::carpeta().display()))
    });
    cx.on_action(move |_: &Minimizar, cx| {
        let _ = ventana.update(cx, |_, w, _| w.minimize_window());
    });
    cx.on_action(move |_: &Zoom, cx| {
        let _ = ventana.update(cx, |_, w, _| w.zoom_window());
    });

    // Acciones del estudio.
    macro_rules! en_estudio {
        ($accion:ty, |$e:ident, $cx:ident| $cuerpo:expr) => {
            cx.on_action(move |_: &$accion, app: &mut App| {
                let _ = ventana.update(app, |$e, _, $cx| {
                    $cuerpo;
                });
            });
        };
    }
    en_estudio!(AcercaDe, |e, cx| e.abrir_emergente(Emergente::AcercaDe, cx));
    en_estudio!(NuevaEscena, |e, cx| {
        e.proyecto.agregar_escena();
        e.seleccion = None;
        e.cambio(cx)
    });
    en_estudio!(DuplicarEscena, |e, cx| {
        e.proyecto.duplicar_escena(e.proyecto.escena_activa);
        e.seleccion = None;
        e.cambio(cx)
    });
    en_estudio!(AgregarFuente, |e, cx| e.abrir_emergente(
        Emergente::Fuentes(gpui::point(gpui::px(360.), gpui::px(380.))),
        cx
    ));
    en_estudio!(AbrirGrabaciones, |e, cx| e.abrir_grabaciones(cx));
    en_estudio!(Transmitir, |e, cx| e.alternar_transmision(cx));
    en_estudio!(Grabar, |e, cx| e.alternar_grabacion(cx));
    en_estudio!(Ajustes, |e, cx| e.abrir_emergente(Emergente::Ajustes, cx));
    en_estudio!(Deshacer, |e, cx| e.deshacer(cx));
    en_estudio!(Rehacer, |e, cx| e.rehacer(cx));
    en_estudio!(YaVuelvo, |e, cx| e.alternar_pausa(cx));
    en_estudio!(Marcador, |e, cx| e.marcador(cx));
    en_estudio!(AgregarPresentacion, |e, cx| e.agregar_tipo(6, cx));
    en_estudio!(AgregarChat, |e, cx| e.agregar_tipo(7, cx));
    en_estudio!(AgregarZocalo, |e, cx| e.agregar_tipo(8, cx));
    en_estudio!(AgregarCintillo, |e, cx| e.agregar_tipo(9, cx));
    en_estudio!(AgregarTemporizador, |e, cx| e.agregar_tipo(10, cx));
    en_estudio!(AgregarTeams, |e, cx| e.agregar_tipo(11, cx));
    en_estudio!(AgregarCuenta, |e, cx| e.agregar_tipo(12, cx));
    en_estudio!(AgregarVideo, |e, cx| e.agregar_tipo(13, cx));
    en_estudio!(AgregarEncuesta, |e, cx| e.agregar_tipo(14, cx));
    en_estudio!(AgregarSubtitulos, |e, cx| e.agregar_tipo(15, cx));
    en_estudio!(AgregarResultados, |e, cx| e.agregar_tipo(16, cx));
    en_estudio!(AgregarReloj, |e, cx| e.agregar_tipo(17, cx));
    en_estudio!(AgregarTiempoEnVivo, |e, cx| e.agregar_tipo(18, cx));
    en_estudio!(Tapar, |e, cx| e.tapar(cx));
    en_estudio!(AlternarVideo, |e, cx| e.alternar_video(cx));
    en_estudio!(Proyector, |e, cx| e.alternar_proyector(cx));
    en_estudio!(AlternarTemporizador, |e, cx| e.alternar_temporizador(cx));
    en_estudio!(PaginaSiguiente, |e, cx| e.pagina(1, cx));
    en_estudio!(PaginaAnterior, |e, cx| e.pagina(-1, cx));
    en_estudio!(Estadisticas, |e, cx| e
        .abrir_emergente(Emergente::Estadisticas, cx));
    en_estudio!(PruebaConexion, |e, cx| e
        .abrir_emergente(Emergente::Prueba, cx));
    en_estudio!(LienzoVertical, |e, cx| e.alternar_vertical(cx));
    en_estudio!(CambiarTema, |e, cx| e.alternar_tema(cx));
    en_estudio!(CopiarDiagnostico, |e, cx| e.copiar_diagnostico(cx));
    en_estudio!(Escena1, |e, cx| e.ir_a_escena(0, cx));
    en_estudio!(Escena2, |e, cx| e.ir_a_escena(1, cx));
    en_estudio!(Escena3, |e, cx| e.ir_a_escena(2, cx));
    en_estudio!(Escena4, |e, cx| e.ir_a_escena(3, cx));
    en_estudio!(Escena5, |e, cx| e.ir_a_escena(4, cx));
    en_estudio!(Escena6, |e, cx| e.ir_a_escena(5, cx));
    en_estudio!(Escena7, |e, cx| e.ir_a_escena(6, cx));
    en_estudio!(Escena8, |e, cx| e.ir_a_escena(7, cx));
    en_estudio!(Escena9, |e, cx| e.ir_a_escena(8, cx));

    cx.bind_keys([
        KeyBinding::new("secondary-h", Ocultar, None),
        KeyBinding::new("alt-secondary-h", OcultarOtras, None),
        KeyBinding::new("secondary-q", Salir, None),
        KeyBinding::new("secondary-n", NuevaEscena, None),
        KeyBinding::new("secondary-d", DuplicarEscena, None),
        KeyBinding::new("secondary-shift-a", AgregarFuente, None),
        KeyBinding::new("secondary-shift-o", AbrirGrabaciones, None),
        KeyBinding::new("secondary-shift-s", Transmitir, None),
        KeyBinding::new("secondary-shift-r", Grabar, None),
        KeyBinding::new("secondary-,", Ajustes, None),
        KeyBinding::new("secondary-z", Deshacer, None),
        KeyBinding::new("secondary-t", AlternarTemporizador, None),
        KeyBinding::new("secondary-shift-v", AlternarVideo, None),
        KeyBinding::new("secondary-shift-t", Tapar, None),
        KeyBinding::new("secondary-shift-f", Proyector, None),
        KeyBinding::new("secondary-shift-p", AgregarPresentacion, None),
        // Presentaciones: flechas y los controles de diapositivas (envían Re Pág / Av Pág).
        KeyBinding::new("right", PaginaSiguiente, None),
        KeyBinding::new("left", PaginaAnterior, None),
        KeyBinding::new("pagedown", PaginaSiguiente, None),
        KeyBinding::new("pageup", PaginaAnterior, None),
        KeyBinding::new("secondary-shift-z", Rehacer, None),
        KeyBinding::new("secondary-b", YaVuelvo, None),
        KeyBinding::new("secondary-shift-m", Marcador, None),
        KeyBinding::new("secondary-shift-i", Estadisticas, None),
        KeyBinding::new("secondary-shift-v", LienzoVertical, None),
        KeyBinding::new("secondary-shift-l", CambiarTema, None),
        KeyBinding::new("secondary-1", Escena1, None),
        KeyBinding::new("secondary-2", Escena2, None),
        KeyBinding::new("secondary-3", Escena3, None),
        KeyBinding::new("secondary-4", Escena4, None),
        KeyBinding::new("secondary-5", Escena5, None),
        KeyBinding::new("secondary-6", Escena6, None),
        KeyBinding::new("secondary-7", Escena7, None),
        KeyBinding::new("secondary-8", Escena8, None),
        KeyBinding::new("secondary-9", Escena9, None),
        KeyBinding::new("secondary-m", Minimizar, None),
    ]);

    cx.set_menus(vec![
        Menu {
            name: obs_core::NOMBRE_APP.into(),
            items: vec![
                MenuItem::action("Acerca de El poderoso OBS", AcercaDe),
                MenuItem::separator(),
                MenuItem::action("Ajustes…", Ajustes),
                MenuItem::separator(),
                MenuItem::os_submenu("Servicios", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Ocultar El poderoso OBS", Ocultar),
                MenuItem::action("Ocultar otras", OcultarOtras),
                MenuItem::action("Mostrar todas", MostrarTodas),
                MenuItem::separator(),
                MenuItem::action("Salir de El poderoso OBS", Salir),
            ],
        },
        Menu {
            name: "Editar".into(),
            items: vec![
                MenuItem::action("Deshacer", Deshacer),
                MenuItem::action("Rehacer", Rehacer),
            ],
        },
        Menu {
            name: "Escena".into(),
            items: vec![
                MenuItem::action("Ya vuelvo / Volver", YaVuelvo),
                MenuItem::separator(),
                MenuItem::action("Nueva escena", NuevaEscena),
                MenuItem::action("Duplicar escena", DuplicarEscena),
                MenuItem::separator(),
                MenuItem::action("Agregar fuente…", AgregarFuente),
                MenuItem::separator(),
                MenuItem::action("Escena 1", Escena1),
                MenuItem::action("Escena 2", Escena2),
                MenuItem::action("Escena 3", Escena3),
                MenuItem::action("Escena 4", Escena4),
                MenuItem::action("Escena 5", Escena5),
            ],
        },
        Menu {
            name: "Agregar".into(),
            items: vec![
                MenuItem::action(
                    "Presentación (PDF, PowerPoint, Keynote)…",
                    AgregarPresentacion,
                ),
                MenuItem::action("Video (MP4, MOV)…", AgregarVideo),
                MenuItem::action("Chat de YouTube o Twitch…", AgregarChat),
                MenuItem::action("Encuesta del chat…", AgregarEncuesta),
                MenuItem::action("Subtítulos en vivo", AgregarSubtitulos),
                MenuItem::action("Invitado de Microsoft Teams…", AgregarTeams),
                MenuItem::separator(),
                MenuItem::action("Zócalo (nombre y cargo)…", AgregarZocalo),
                MenuItem::action("Cintillo de noticias…", AgregarCintillo),
                MenuItem::action("Temporizador de debate…", AgregarTemporizador),
                MenuItem::action("Pantalla de espera (cuenta regresiva)…", AgregarCuenta),
                MenuItem::action("Tablero de resultados…", AgregarResultados),
                MenuItem::action("Reloj", AgregarReloj),
                MenuItem::action("Tiempo en vivo", AgregarTiempoEnVivo),
                MenuItem::separator(),
                MenuItem::action("Otra fuente…", AgregarFuente),
            ],
        },
        Menu {
            name: "Transmisión".into(),
            items: vec![
                MenuItem::action("Transmitir / Detener", Transmitir),
                MenuItem::action("Grabar / Detener", Grabar),
                MenuItem::action("Poner marcador", Marcador),
                MenuItem::separator(),
                MenuItem::action("Página siguiente", PaginaSiguiente),
                MenuItem::action("Página anterior", PaginaAnterior),
                MenuItem::action("Iniciar / pausar temporizador", AlternarTemporizador),
                MenuItem::action("Reproducir / pausar video", AlternarVideo),
                MenuItem::action("Tapar (retraso de seguridad)", Tapar),
                MenuItem::separator(),
                MenuItem::action("Abrir carpeta de grabaciones", AbrirGrabaciones),
            ],
        },
        Menu {
            name: "Ver".into(),
            items: vec![
                MenuItem::action("Proyector (para compartir en Teams o Zoom)", Proyector),
                MenuItem::action("Lienzo vertical 9:16", LienzoVertical),
                MenuItem::action("Tema claro / oscuro", CambiarTema),
                MenuItem::separator(),
                MenuItem::action("Estadísticas", Estadisticas),
                MenuItem::action("Prueba de conexión y equipo…", PruebaConexion),
            ],
        },
        Menu {
            name: "Ventana".into(),
            items: vec![
                MenuItem::action("Minimizar", Minimizar),
                MenuItem::action("Zoom", Zoom),
            ],
        },
        Menu {
            name: "Ayuda".into(),
            items: vec![
                MenuItem::action("Copiar diagnóstico", CopiarDiagnostico),
                MenuItem::action("Abrir carpeta de registros", AbrirRegistros),
            ],
        },
    ]);
}
