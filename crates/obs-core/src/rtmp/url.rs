//! rtmp://host[:puerto]/app[/instancia] y rtmps://…

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlRtmp {
    pub tls: bool,
    pub host: String,
    pub puerto: u16,
    /// "app" o "app/instancia".
    pub app: String,
    /// URL sin la clave (tcUrl).
    pub tc_url: String,
}

impl UrlRtmp {
    pub fn parse(url: &str) -> Result<Self, String> {
        let url = url.trim();
        let (tls, resto) = if let Some(r) = url.strip_prefix("rtmps://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("rtmp://") {
            (false, r)
        } else {
            return Err("la URL debe empezar con rtmp:// o rtmps://".into());
        };
        let (autoridad, ruta) = match resto.find('/') {
            Some(i) => (&resto[..i], resto[i + 1..].trim_end_matches('/')),
            None => (resto, ""),
        };
        if autoridad.is_empty() {
            return Err("falta el servidor en la URL".into());
        }
        let (host, puerto) = match autoridad.rsplit_once(':') {
            Some((h, p)) => (
                h.to_string(),
                p.parse::<u16>()
                    .map_err(|_| "puerto inválido".to_string())?,
            ),
            None => (autoridad.to_string(), if tls { 443 } else { 1935 }),
        };
        if host.is_empty() {
            return Err("falta el servidor en la URL".into());
        }
        if ruta.is_empty() {
            return Err("falta la aplicación en la URL (por ejemplo /app)".into());
        }
        let tc_url = format!(
            "{}://{}/{}",
            if tls { "rtmps" } else { "rtmp" },
            autoridad,
            ruta
        );
        Ok(UrlRtmp {
            tls,
            host,
            puerto,
            app: ruta.to_string(),
            tc_url,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twitch() {
        let u = UrlRtmp::parse("rtmp://live.twitch.tv/app").unwrap();
        assert!(!u.tls);
        assert_eq!(u.host, "live.twitch.tv");
        assert_eq!(u.puerto, 1935);
        assert_eq!(u.app, "app");
        assert_eq!(u.tc_url, "rtmp://live.twitch.tv/app");
    }

    #[test]
    fn rtmps_con_puerto_e_instancia() {
        let u = UrlRtmp::parse("rtmps://fa723fc1b171.global-contribute.live-video.net:443/app/")
            .unwrap();
        assert!(u.tls);
        assert_eq!(u.puerto, 443);
        assert_eq!(u.app, "app");
        let u = UrlRtmp::parse("rtmp://a.rtmp.youtube.com/live2/extra").unwrap();
        assert_eq!(u.app, "live2/extra");
    }

    #[test]
    fn errores() {
        assert!(UrlRtmp::parse("http://x/app").is_err());
        assert!(UrlRtmp::parse("rtmp://host").is_err());
        assert!(UrlRtmp::parse("rtmp:///app").is_err());
        assert!(UrlRtmp::parse("rtmp://h:xx/app").is_err());
    }
}
