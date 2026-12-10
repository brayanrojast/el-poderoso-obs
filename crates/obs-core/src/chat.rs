//! Chat de YouTube y Twitch como capa: a partir del link del directo arma la página del chat
//! emergente y el CSS que la deja transparente, con letra grande y legible sobre el video.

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
html, body, yt-live-chat-app, yt-live-chat-renderer, yt-live-chat-item-list-renderer,
#item-scroller, #item-offset, #items, #contents, #chat, #chat-messages {
  background: transparent !important; overflow: hidden !important;
}
yt-live-chat-header-renderer, #input-panel, yt-live-chat-message-input-renderer,
#ticker, yt-live-chat-ticker-renderer, #panel-pages, #show-more,
yt-live-chat-banner-manager, #author-photo, yt-live-chat-viewer-engagement-message-renderer {
  display: none !important;
}
yt-live-chat-text-message-renderer, yt-live-chat-paid-message-renderer {
  font-size: 22px !important; padding: 6px 10px !important;
}
#message, #author-name {
  color: #fff !important; font-size: 22px !important; line-height: 1.35 !important;
  text-shadow: 0 2px 4px #000, 0 0 2px #000 !important;
}
#author-name { font-weight: 800 !important; color: #ffd84a !important; }
"#;

const CSS_TWITCH: &str = r#"
html, body, .tw-root--theme-dark, .tw-root--theme-light, .chat-shell, .chat-room,
.stream-chat, .chat-list, .chat-list--default, .chat-scrollable-area__message-container,
[data-a-target="chat-scroller"], .simplebar-scroll-content, .scrollable-area {
  background: transparent !important;
}
.stream-chat-header, .chat-input, .chat-input__textarea, .chat-input-tray__open,
.community-highlight-stack__card, .chat-room__content > div:last-child,
.chat-paused-footer, .chat-line__message-highlight { display: none !important; }
.chat-line__message, .chat-line__message * {
  font-size: 22px !important; line-height: 1.35 !important; color: #fff !important;
  text-shadow: 0 2px 4px #000, 0 0 2px #000 !important;
}
.chat-author__display-name { font-weight: 800 !important; }
"#;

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
