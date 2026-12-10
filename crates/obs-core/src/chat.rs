//! Chat de YouTube y Twitch como capa: a partir del link del directo arma la página del chat
//! emergente, tal cual se ve la ventana (fondo oscuro, fotos, encabezado), sin la caja de escribir
//! y con letra un poco más grande para que se lea en el directo.

/// Plataforma de chat reconocida en lo que pegó el usuario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chat {
    YouTube { video: String },
    Twitch { canal: String },
}

fn limpio(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

/// Reconoce un link de YouTube (watch?v=, youtu.be/, /live/, Studio) o de Twitch (twitch.tv/canal).
/// Un nombre suelto se toma como canal de Twitch.
pub fn reconocer(entrada: &str) -> Option<Chat> {
    let e = entrada.trim();
    let sin_esquema = e.split("://").nth(1).unwrap_or(e);
    let (host, resto) = sin_esquema.split_once('/').unwrap_or((sin_esquema, ""));
    let host = host.to_lowercase();
    if host.ends_with("youtu.be") {
        let id = limpio(resto.split(['?', '/', '#']).next().unwrap_or(""));
        return (id.len() == 11).then_some(Chat::YouTube { video: id });
    }
    if host.ends_with("youtube.com") {
        // watch?v=ID … o live_chat?v=ID
        if let Some(q) = resto.split_once('?').map(|x| x.1) {
            for par in q.split('&') {
                if let Some(v) = par.strip_prefix("v=") {
                    let id = limpio(v);
                    if id.len() == 11 {
                        return Some(Chat::YouTube { video: id });
                    }
                }
            }
        }
        // /live/ID, /shorts/ID, studio.youtube.com/video/ID/livestreaming
        let partes: Vec<&str> = resto.split(['/', '?', '#']).collect();
        for w in partes.windows(2) {
            if ["live", "video", "shorts", "embed"].contains(&w[0]) {
                let id = limpio(w[1]);
                if id.len() == 11 {
                    return Some(Chat::YouTube { video: id });
                }
            }
        }
        return None;
    }
    if host.ends_with("twitch.tv") {
        let partes: Vec<&str> = resto
            .split(['/', '?', '#'])
            .filter(|p| !p.is_empty())
            .collect();
        let canal = match partes.as_slice() {
            ["popout", c, ..] => c,
            [c, ..] => c,
            [] => return None,
        };
        let canal = limpio(canal).to_lowercase();
        return (!canal.is_empty()).then_some(Chat::Twitch { canal });
    }
    if !e.contains(['/', '.', ' ']) && !e.is_empty() {
        let canal = limpio(e).to_lowercase();
        return (!canal.is_empty()).then_some(Chat::Twitch { canal });
    }
    None
}

impl Chat {
    pub fn url(&self) -> String {
        match self {
            Chat::YouTube { video } => {
                format!("https://www.youtube.com/live_chat?v={video}&is_popout=1&dark_theme=1")
            }
            Chat::Twitch { canal } => format!("https://www.twitch.tv/popout/{canal}/chat?popout="),
        }
    }

    pub fn nombre(&self) -> String {
        match self {
            Chat::YouTube { .. } => "Chat de YouTube".into(),
            Chat::Twitch { canal } => format!("Chat de Twitch ({canal})"),
        }
    }

    pub fn css(&self) -> &'static str {
        match self {
            Chat::YouTube { .. } => CSS_YOUTUBE,
            Chat::Twitch { .. } => CSS_TWITCH,
        }
    }
}

const CSS_YOUTUBE: &str = r#"
#input-panel, yt-live-chat-message-input-renderer { display: none !important; }
yt-live-chat-text-message-renderer #message, yt-live-chat-text-message-renderer #author-name {
  font-size: 18px !important; line-height: 1.4 !important;
}
#author-photo, #author-photo img { width: 28px !important; height: 28px !important; }
"#;

const CSS_TWITCH: &str = r#"
.chat-input, .chat-input-tray__open, .chat-paused-footer { display: none !important; }
.chat-line__message, .chat-line__message * { font-size: 18px !important; line-height: 1.4 !important; }
"#;

/// Nombre del canal de mensajes entre la página del chat y la app.
pub const CANAL_MENSAJES: &str = "poderosoChat";

/// Mensaje leído del chat (lo manda el script que se inyecta en la página).
#[derive(Debug, Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct MensajeChat {
    pub id: String,
    pub autor: String,
    pub texto: String,
    /// Monto del Superchat («$5.00»), si lo es.
    #[serde(default)]
    pub monto: Option<String>,
}

impl MensajeChat {
    /// Lee el JSON que manda la página. Recorta textos muy largos.
    pub fn de_json(s: &str) -> Option<MensajeChat> {
        let mut m: MensajeChat = serde_json::from_str(s).ok()?;
        let recortar = |t: &mut String, max: usize| {
            *t = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.chars().count() > max {
                *t = t.chars().take(max).collect::<String>() + "…";
            }
        };
        recortar(&mut m.autor, 60);
        recortar(&mut m.texto, 400);
        m.monto = m.monto.filter(|x| !x.trim().is_empty());
        (!m.autor.is_empty() && (!m.texto.is_empty() || m.monto.is_some())).then_some(m)
    }
}

/// Script que lee los mensajes nuevos del chat (YouTube o Twitch) y los manda a la app.
pub const SCRIPT_LECTOR: &str = r#"(function(){
if (window.__poderoso) return; window.__poderoso = true;
var canal = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.poderosoChat;
if (!canal) return;
var n = 0;
function texto(el){
  if (!el) return '';
  var s = '';
  el.childNodes.forEach(function(c){
    if (c.nodeType === 3) s += c.textContent;
    else if (c.tagName === 'IMG') s += (c.getAttribute('alt') || '');
    else s += texto(c);
  });
  return s;
}
function enviar(id, autor, msg, monto){
  autor = (autor || '').trim(); msg = (msg || '').trim();
  if (!autor || (!msg && !monto)) return;
  canal.postMessage(JSON.stringify({id: id || ('m' + Date.now() + '-' + (++n)), autor: autor, texto: msg, monto: monto || null}));
}
function revisar(el){
  if (!(el instanceof Element) || el.__poderoso) return;
  var t = el.tagName.toLowerCase();
  if (t === 'yt-live-chat-text-message-renderer' || t === 'yt-live-chat-paid-message-renderer') {
    el.__poderoso = true;
    var monto = el.querySelector('#purchase-amount');
    enviar(el.id, texto(el.querySelector('#author-name')), texto(el.querySelector('#message')), monto ? monto.textContent.trim() : null);
    return;
  }
  if (el.classList && el.classList.contains('chat-line__message')) {
    el.__poderoso = true;
    var cuerpo = el.querySelector('[data-a-target="chat-line-message-body"]') || el.querySelector('.message');
    enviar(null, texto(el.querySelector('.chat-author__display-name')), texto(cuerpo), null);
    return;
  }
  if (el.querySelectorAll) {
    el.querySelectorAll('yt-live-chat-text-message-renderer, yt-live-chat-paid-message-renderer, .chat-line__message').forEach(revisar);
  }
}
new MutationObserver(function(ms){ ms.forEach(function(m){ m.addedNodes.forEach(revisar); }); })
  .observe(document.documentElement, {childList: true, subtree: true});
revisar(document.documentElement);
})();"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn yt(id: &str) -> Option<Chat> {
        Some(Chat::YouTube { video: id.into() })
    }

    #[test]
    fn reconoce_youtube() {
        let id = "dQw4w9WgXcQ";
        assert_eq!(
            reconocer(&format!("https://www.youtube.com/watch?v={id}&t=3")),
            yt(id)
        );
        assert_eq!(reconocer(&format!("https://youtu.be/{id}?si=x")), yt(id));
        assert_eq!(
            reconocer(&format!("https://www.youtube.com/live/{id}")),
            yt(id)
        );
        assert_eq!(
            reconocer(&format!(
                "https://studio.youtube.com/video/{id}/livestreaming"
            )),
            yt(id)
        );
        assert_eq!(reconocer("https://www.youtube.com/@canal"), None);
    }

    #[test]
    fn mensaje_desde_json() {
        let m = MensajeChat::de_json(
            r#"{"id":"a1","autor":"  Ana  ","texto":"Hola   desde\nCali","monto":null}"#,
        )
        .unwrap();
        assert_eq!(m.autor, "Ana");
        assert_eq!(m.texto, "Hola desde Cali");
        assert_eq!(m.monto, None);
        let s = MensajeChat::de_json(r#"{"id":"b","autor":"Luis","texto":"","monto":"$5.00"}"#)
            .unwrap();
        assert_eq!(s.monto.as_deref(), Some("$5.00"));
        assert!(MensajeChat::de_json(r#"{"id":"c","autor":"","texto":"x"}"#).is_none());
        assert!(MensajeChat::de_json("no es json").is_none());
        let largo = format!(r#"{{"id":"d","autor":"x","texto":"{}"}}"#, "a".repeat(500));
        assert_eq!(
            MensajeChat::de_json(&largo).unwrap().texto.chars().count(),
            401
        );
    }

    #[test]
    fn reconoce_twitch() {
        let t = |c: &str| Some(Chat::Twitch { canal: c.into() });
        assert_eq!(reconocer("https://www.twitch.tv/Ibai"), t("ibai"));
        assert_eq!(reconocer("twitch.tv/popout/ibai/chat"), t("ibai"));
        assert_eq!(reconocer("ibai"), t("ibai"));
        assert_eq!(reconocer(""), None);
    }

    #[test]
    fn urls() {
        assert!(yt("dQw4w9WgXcQ")
            .unwrap()
            .url()
            .contains("live_chat?v=dQw4w9WgXcQ"));
        assert_eq!(
            Chat::Twitch { canal: "x".into() }.url(),
            "https://www.twitch.tv/popout/x/chat?popout="
        );
    }
}
