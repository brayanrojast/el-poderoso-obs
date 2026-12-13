//! El poderoso OBS — punto de entrada.
// En Windows, sin ventana de consola detrás de la app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod almacen;
mod diagnostico;
mod entrada;
mod formularios;
mod iconos;
mod logs;
mod menu;
mod plataforma;
mod tema;
mod ui;
mod updater;
mod vista;

use gpui::{px, size, App, AppContext, Application, Bounds, WindowBounds, WindowOptions};
use std::sync::Arc;

fn main() {
    // Debe ser lo primero: Velopack lo usa durante la instalación y las actualizaciones.
    // Si hay una actualización descargada y no aplicada, se aplica aquí.
    velopack::VelopackApp::build().run();

    logs::iniciar();
    let actualizador = Arc::new(updater::Actualizador::iniciar());
    log::info!(
        "{} {} arrancó ({} / {})",
        obs_core::NOMBRE_APP,
        actualizador.version_actual(),
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    Application::new()
        .with_assets(iconos::Recursos)
        .run(move |cx: &mut App| {
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
            let act = actualizador.clone();
            let ventana = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        window_min_size: Some(size(px(1100.), px(700.))),
                        titlebar: Some(gpui::TitlebarOptions {
                            title: Some(obs_core::NOMBRE_APP.into()),
                            // macOS: barra de título propia, con los semáforos integrados.
                            // Windows: la barra del sistema (con minimizar, maximizar y cerrar).
                            appears_transparent: cfg!(target_os = "macos"),
                            traffic_light_position: Some(gpui::point(px(16.), px(17.))),
                        }),
                        ..Default::default()
                    },
                    move |window, cx| cx.new(|cx| ui::Estudio::new(act, window, cx)),
                )
                .expect("no se pudo abrir la ventana");

            menu::instalar(cx, ventana);
            entrada::atajos(cx);
            formularios::atajos(cx);

            // Al cerrar: detener salidas (la grabación queda cerrada bien) y aplicar la actualización descargada.
            let al_salir = actualizador.clone();
            cx.on_app_quit(move |cx| {
                let _ = ventana.update(cx, |estudio, _, _| estudio.cerrar());
                al_salir.aplicar_al_salir();
                async {}
            })
            .detach();
            cx.activate(true);
        });
}
