//! Presentaciones en PDF: cada página se dibuja en un hilo aparte (CoreGraphics) y se guarda.
//!
//! Al pasar de página se muestra la anterior hasta que la nueva esté lista (sin parpadeo) y
//! se prepara la siguiente por adelantado, para que pasar de lámina sea instantáneo.

use super::texturas::{contexto_bgra, ImagenCpu};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize, CFURL};
use objc2_core_graphics::{CGContext, CGPDFBox, CGPDFDocument, CGPDFPage};
use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

/// Lado largo de cada página dibujada, en píxeles.
const LADO: f64 = 1920.0;
/// Páginas guardadas alrededor de la actual.
const ATRAS: usize = 3;
const ADELANTE: usize = 4;

struct Estado {
    paginas: HashMap<usize, Arc<ImagenCpu>>,
    /// Última página entregada (se sigue mostrando mientras llega la pedida).
    ultima: Option<Arc<ImagenCpu>>,
    /// Página que se pidió por última vez.
    pedida: usize,
}

pub struct Presentacion {
    total: usize,
    aspecto: f32,
    estado: Arc<Mutex<Estado>>,
    pedidos: mpsc::Sender<usize>,
}

fn abrir_pdf(ruta: &str) -> Result<CFRetained<CGPDFDocument>, String> {
    let url = CFURL::from_file_path(ruta).ok_or("ruta no válida")?;
    CGPDFDocument::with_url(Some(&url)).ok_or_else(|| "no se pudo abrir el PDF".to_string())
}

fn caja(p: &CGPDFPage) -> CGRect {
    CGPDFPage::box_rect(Some(p), CGPDFBox::CropBox)
}

/// Dibuja una página (1 = la primera) con fondo blanco.
fn dibujar(doc: &CGPDFDocument, n: usize) -> Option<ImagenCpu> {
    let p = CGPDFDocument::page(Some(doc), n)?;
    let r = caja(&p);
    if r.size.width <= 0.0 || r.size.height <= 0.0 {
        return None;
    }
    let escala = LADO / r.size.width.max(r.size.height);
    let w = (r.size.width * escala).round().max(1.0) as usize;
    let h = (r.size.height * escala).round().max(1.0) as usize;
    let mut datos = vec![0u8; w * h * 4];
    let ctx = contexto_bgra(w, h, &mut datos)?;
    CGContext::set_rgb_fill_color(Some(&ctx), 1.0, 1.0, 1.0, 1.0);
    CGContext::fill_rect(
        Some(&ctx),
        CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: w as f64,
                height: h as f64,
            },
        },
    );
    CGContext::scale_ctm(Some(&ctx), escala, escala);
    CGContext::translate_ctm(Some(&ctx), -r.origin.x, -r.origin.y);
    CGContext::draw_pdf_page(Some(&ctx), Some(&p));
    drop(ctx);
    Some(ImagenCpu {
        ancho: w,
        alto: h,
        bgra: datos,
    })
}

impl Presentacion {
    pub fn abrir(ruta: &str) -> Result<Presentacion, String> {
        let doc = abrir_pdf(ruta)?;
        let total = CGPDFDocument::number_of_pages(Some(&doc));
        if total == 0 {
            return Err("el PDF no tiene páginas".into());
        }
        let primera = CGPDFDocument::page(Some(&doc), 1).ok_or("el PDF no tiene páginas")?;
        let r = caja(&primera);
        let aspecto = (r.size.width / r.size.height.max(1.0)) as f32;
        drop(primera);
        drop(doc);

        let estado = Arc::new(Mutex::new(Estado {
            paginas: HashMap::new(),
            ultima: None,
            pedida: 1,
        }));
        let (tx, rx) = mpsc::channel::<usize>();
        let e = estado.clone();
        let ruta_hilo = ruta.to_string();
        std::thread::Builder::new()
            .name("presentacion".into())
            .spawn(move || {
                // El documento vive solo en este hilo.
                let Ok(doc) = abrir_pdf(&ruta_hilo) else {
                    return;
                };
                while let Ok(mut n) = rx.recv() {
                    // Si se pidieron varias seguidas, ir directo a la última.
                    while let Ok(m) = rx.try_recv() {
                        n = m;
                    }
                    for k in [n, n + 1, n.saturating_sub(1), n + 2] {
                        if k == 0 || k > total {
                            continue;
                        }
                        let ya = e.lock().map(|g| g.paginas.contains_key(&k)).unwrap_or(true);
                        if ya {
                            continue;
                        }
                        if let Some(img) = dibujar(&doc, k) {
                            if let Ok(mut g) = e.lock() {
                                g.paginas.insert(k, Arc::new(img));
                                let actual = g.pedida;
                                g.paginas
                                    .retain(|p, _| *p + ATRAS >= actual && *p <= actual + ADELANTE);
                            }
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let _ = tx.send(1);
        log::info!("Presentación abierta: {total} páginas");
        Ok(Presentacion {
            total,
            aspecto,
            estado,
            pedidos: tx,
        })
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn aspecto(&self) -> f32 {
        self.aspecto
    }

    /// Imagen de la página `n` (1 = la primera). Si aún no está lista, la anterior.
    pub fn imagen(&self, n: usize) -> Option<Arc<ImagenCpu>> {
        let n = n.clamp(1, self.total);
        let mut g = self.estado.lock().ok()?;
        if g.pedida != n {
            g.pedida = n;
            let _ = self.pedidos.send(n);
        }
        if let Some(img) = g.paginas.get(&n).cloned() {
            g.ultima = Some(img.clone());
            return Some(img);
        }
        g.ultima.clone()
    }
}
