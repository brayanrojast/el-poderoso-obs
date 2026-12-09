//! El poderoso OBS — punto de entrada.

mod diagnostico;
mod logs;
mod ui;
mod updater;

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

    Application::new().run(move |cx: &mut App| {
        // Cerrar la ventana cierra la app.
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        // Al cerrar: si hay una versión descargada, aplicarla sin reiniciar.
        let al_salir = actualizador.clone();
        cx.on_app_quit(move |_| {
            al_salir.aplicar_al_salir();
            async {}
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(560.), px(360.)), cx);
        let ventana = actualizador.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(obs_core::NOMBRE_APP.into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |_, cx| cx.new(|cx| ui::VentanaPrincipal::new(ventana, cx)),
        )
        .expect("no se pudo abrir la ventana");
        cx.activate(true);
    });
}
