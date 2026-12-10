//! Fuente de navegador: una página web (alertas, chat, widgets) en un WKWebView fuera de pantalla.
//!
//! WebKit solo se usa desde el hilo principal. Un temporizador saca una foto de la página
//! unas 15 veces por segundo; cada foto se guarda como imagen BGRA y el compositor la sube a la GPU.
//! El fondo de la página es transparente, así las alertas quedan encima del video.

use super::texturas::{self, ImagenCpu};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::{msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBackingStoreType, NSImage, NSWindow, NSWindowStyleMask};
use objc2_foundation::{
    NSError, NSNumber, NSObjectNSKeyValueCoding, NSPoint, NSRect, NSSize, NSString, NSTimer,
    NSURLRequest, NSURL,
};
use objc2_web_kit::{WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Fotos por segundo de la página.
const FPS: f64 = 10.0;

struct Compartido {
    ultima: Mutex<Option<Arc<ImagenCpu>>>,
    /// false = cerrar la página y soltar el WKWebView.
    viva: AtomicBool,
    /// Hay una foto en curso (no pedir otra hasta que llegue).
    ocupada: AtomicBool,
}

pub struct Navegador {
    compartido: Arc<Compartido>,
    ancho: u32,
    alto: u32,
}

/// Solo el dominio, para los logs: las URLs de alertas y chat llevan tokens privados.
pub fn dominio(url: &str) -> String {
    let sin_esquema = url.split("://").nth(1).unwrap_or(url);
    sin_esquema
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .to_string()
}

impl Navegador {
    /// `css`: estilos que se agregan a la página al cargar (vacío = ninguno).
    pub fn abrir(url: &str, ancho: u32, alto: u32, css: &str) -> Result<Navegador, String> {
        let url = url.trim().to_string();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("la dirección debe empezar con https://".into());
        }
        let (ancho, alto) = (ancho.clamp(100, 3840), alto.clamp(100, 2160));
        let compartido = Arc::new(Compartido {
            ultima: Mutex::new(None),
            viva: AtomicBool::new(true),
            ocupada: AtomicBool::new(false),
        });
        let c = compartido.clone();
        let css = css.to_string();
        let sitio = dominio(&url);
        DispatchQueue::main().exec_async(move || {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            if let Err(e) = crear(mtm, &url, ancho, alto, &css, c) {
                log::warn!("Navegador ({}): {e}", dominio(&url));
            }
        });
        log::info!("Navegador iniciado: {sitio} {ancho}×{alto}");
        Ok(Navegador {
            compartido,
            ancho,
            alto,
        })
    }

    /// Última foto de la página (None hasta que cargue la primera).
    pub fn imagen(&self) -> Option<Arc<ImagenCpu>> {
        self.compartido.ultima.lock().ok().and_then(|g| g.clone())
    }

    pub fn aspecto(&self) -> f32 {
        self.ancho as f32 / self.alto.max(1) as f32
    }
}

impl Drop for Navegador {
    fn drop(&mut self) {
        // El temporizador lo ve en su siguiente vuelta y cierra todo en el hilo principal.
        self.compartido.viva.store(false, Ordering::Relaxed);
    }
}

fn crear(
    mtm: MainThreadMarker,
    url: &str,
    ancho: u32,
    alto: u32,
    css: &str,
    c: Arc<Compartido>,
) -> Result<(), String> {
    let marco = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(ancho as f64, alto as f64),
    );
    let nsurl = NSURL::URLWithString(&NSString::from_str(url)).ok_or("dirección no válida")?;

    // Ventana sin bordes fuera de la pantalla: WebKit necesita una ventana para dibujar.
    let ventana = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            marco,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { ventana.setReleasedWhenClosed(false) };
    ventana.setIgnoresMouseEvents(true);
    ventana.setExcludedFromWindowsMenu(true);
    ventana.setOpaque(false);
    ventana.setHasShadow(false);
    ventana.setFrameOrigin(NSPoint::new(-30000.0, -30000.0));

    let config = unsafe { WKWebViewConfiguration::new(mtm) };
    if !css.trim().is_empty() {
        // Se agrega una hoja de estilos al terminar de cargar (y se vuelve a poner si la página la quita).
        let js = format!(
            "(function(){{var css={};function poner(){{if(document.getElementById('poderoso-css'))return;var s=document.createElement('style');s.id='poderoso-css';s.textContent=css;(document.head||document.documentElement).appendChild(s);}}poner();new MutationObserver(poner).observe(document.documentElement,{{childList:true,subtree:true}});}})();",
            texto_js(css)
        );
        let script = unsafe {
            WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm),
                &NSString::from_str(&js),
                WKUserScriptInjectionTime::AtDocumentEnd,
                false,
            )
        };
        unsafe { config.userContentController().addUserScript(&script) };
    }
    let web =
        unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), marco, &config) };
    // Fondo transparente (las páginas de alertas lo esperan).
    unsafe {
        let no = NSNumber::new_bool(false);
        web.setValue_forKey(Some(&no), &NSString::from_str("drawsBackground"));
    }
    // Que WebKit no frene la página por estar la ventana fuera de la vista.
    let sel_oclusion = sel!(_setWindowOcclusionDetectionEnabled:);
    let responde: bool = unsafe { msg_send![&*web, respondsToSelector: sel_oclusion] };
    if responde {
        let _: () = unsafe { msg_send![&*web, _setWindowOcclusionDetectionEnabled: false] };
    }
    ventana.setContentView(Some(&web));
    ventana.orderBack(None);
    unsafe { web.loadRequest(&NSURLRequest::requestWithURL(&nsurl)) };

    // Fotos periódicas. El bloque guarda la ventana y la vista vivas hasta que se cierre la fuente.
    let ventana_t = ventana.clone();
    let web_t = web.clone();
    let tick = RcBlock::new(move |timer: NonNull<NSTimer>| {
        if !c.viva.load(Ordering::Relaxed) {
            unsafe { timer.as_ref().invalidate() };
            ventana_t.orderOut(None);
            ventana_t.setContentView(None);
            ventana_t.close();
            return;
        }
        if c.ocupada.swap(true, Ordering::AcqRel) {
            return;
        }
        let c2 = c.clone();
        let listo = RcBlock::new(move |img: *mut NSImage, _err: *mut NSError| {
            if let Some(img) = unsafe { img.as_ref() } {
                if let Some(i) = foto(img) {
                    if let Ok(mut g) = c2.ultima.lock() {
                        *g = Some(Arc::new(i));
                    }
                }
            }
            c2.ocupada.store(false, Ordering::Release);
        });
        unsafe { web_t.takeSnapshotWithConfiguration_completionHandler(None, &listo) };
    });
    let _timer: Retained<NSTimer> =
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / FPS, true, &tick) };
    // El temporizador queda en el run loop principal (que lo retiene) hasta invalidate().
    Ok(())
}

/// Texto como literal de JavaScript (entre comillas, escapado).
fn texto_js(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            '<' => o.push_str("\\u003c"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn foto(img: &NSImage) -> Option<ImagenCpu> {
    let cg = unsafe { img.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    texturas::de_cgimage(&cg, 1920)
}
