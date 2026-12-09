//! Auto-actualización con Velopack desde las releases de el-poderoso-obs-descargas.

use std::sync::{Arc, Mutex};
use velopack::{sources::GithubSource, UpdateCheck, UpdateInfo, UpdateManager};

const REPO_DESCARGAS: &str = "https://github.com/brayanrojast/el-poderoso-obs-descargas";

#[derive(Clone, Debug)]
pub enum Estado {
    /// No instalada con Velopack (por ejemplo, ejecutada con cargo run).
    SinInstalar,
    Buscando,
    AlDia,
    Descargando(String),
    /// Versión descargada, lista para aplicar.
    Lista(String),
    Error(String),
}

impl Estado {
    pub fn describir(&self) -> String {
        match self {
            Estado::SinInstalar => "no instalada (sin actualizaciones)".into(),
            Estado::Buscando => "buscando versión nueva…".into(),
            Estado::AlDia => "al día".into(),
            Estado::Descargando(v) => format!("descargando {v}…"),
            Estado::Lista(v) => format!("versión {v} lista"),
            Estado::Error(e) => format!("error: {e}"),
        }
    }
}

pub struct Actualizador {
    manager: Option<UpdateManager>,
    version: String,
    estado: Arc<Mutex<Estado>>,
    pendiente: Arc<Mutex<Option<UpdateInfo>>>,
}

impl Actualizador {
    /// Crea el actualizador y empieza a buscar en segundo plano.
    pub fn iniciar() -> Self {
        let fuente = GithubSource::new(REPO_DESCARGAS, None, false);
        let manager = match UpdateManager::new(fuente, None, None) {
            Ok(m) => Some(m),
            Err(e) => {
                log::warn!("Velopack no disponible: {e}");
                None
            }
        };
        let version = manager
            .as_ref()
            .map(|m| m.get_current_version_as_string())
            .unwrap_or_else(|| format!("{} (dev)", env!("CARGO_PKG_VERSION")));
        let estado = Arc::new(Mutex::new(if manager.is_some() {
            Estado::Buscando
        } else {
            Estado::SinInstalar
        }));
        let pendiente = Arc::new(Mutex::new(None));

        if let Some(m) = manager.clone() {
            let estado = estado.clone();
            let pendiente = pendiente.clone();
            std::thread::Builder::new()
                .name("actualizador".into())
                .spawn(move || {
                    let nuevo = match buscar_y_descargar(&m, &estado, &pendiente) {
                        Ok(e) => e,
                        Err(e) => {
                            log::error!("Actualizador: {e}");
                            Estado::Error(e.to_string())
                        }
                    };
                    log::info!("Actualizador: {}", nuevo.describir());
                    *estado.lock().unwrap() = nuevo;
                })
                .expect("hilo del actualizador");
        }

        Actualizador {
            manager,
            version,
            estado,
            pendiente,
        }
    }

    pub fn version_actual(&self) -> &str {
        &self.version
    }

    pub fn estado(&self) -> Estado {
        self.estado.lock().unwrap().clone()
    }

    /// Botón "Reiniciar": aplica y vuelve a abrir la app.
    pub fn reiniciar_y_aplicar(&self) {
        let (Some(m), Some(info)) = (&self.manager, self.pendiente.lock().unwrap().clone()) else {
            return;
        };
        log::info!("Aplicando {} y reiniciando", info.TargetFullRelease.Version);
        if let Err(e) = m.apply_updates_and_restart(&info) {
            log::error!("No se pudo aplicar: {e}");
            *self.estado.lock().unwrap() = Estado::Error(e.to_string());
        }
    }

    /// Al cerrar la app: aplica la versión descargada sin reabrir.
    pub fn aplicar_al_salir(&self) {
        let (Some(m), Some(info)) = (&self.manager, self.pendiente.lock().unwrap().clone()) else {
            return;
        };
        log::info!("Aplicando {} al salir", info.TargetFullRelease.Version);
        if let Err(e) = m.wait_exit_then_apply_updates(&info, true, false, Vec::<String>::new()) {
            log::error!("No se pudo programar la actualización: {e}");
        }
    }
}

fn buscar_y_descargar(
    m: &UpdateManager,
    estado: &Mutex<Estado>,
    pendiente: &Mutex<Option<UpdateInfo>>,
) -> Result<Estado, velopack::Error> {
    log::info!("Buscando actualizaciones en {REPO_DESCARGAS}");
    let info = match m.check_for_updates()? {
        UpdateCheck::UpdateAvailable(info) => *info,
        UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty => return Ok(Estado::AlDia),
    };
    let v = info.TargetFullRelease.Version.clone();
    log::info!("Versión nueva {v}: descargando");
    *estado.lock().unwrap() = Estado::Descargando(v.clone());
    m.download_updates(&info, None)?;
    *pendiente.lock().unwrap() = Some(info);
    Ok(Estado::Lista(v))
}
