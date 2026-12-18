//! Browser-Use über das Chrome DevTools Protocol (CDP).
//!
//! - [`cdp`] – minimale CDP-Verbindung (WebSocket, Anfrage/Antwort, Timeouts)
//! - [`page`] – Chrome mit eigenem Profil starten, Seite steuern
//! - [`BrowserHandle`] – teilbarer Zugriff: startet Chrome bei Bedarf,
//!   führt Aktionen nacheinander aus, mit Gesamt-Timeout; Abbruch durch
//!   Verwerfen des Futures
//!
//! Die App nutzt nie das normale Chrome-Profil des Nutzers, sondern einen
//! eigenen Profilordner. Erlaubt sind nur http(s)-Adressen.

pub mod cdp;
pub mod page;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use thiserror::Error;

pub use page::{
    Browser, BrowserConfig, Element, PageContent, PageInfo, find_executable, validate_url,
};

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("{0}")]
    NotFound(String),
    #[error("Chrome-Start fehlgeschlagen: {0}")]
    Launch(String),
    #[error("CDP: {0}")]
    Cdp(String),
    #[error("Zeitlimit überschritten: {0}")]
    Timeout(String),
    #[error("Verbindung zu Chrome geschlossen")]
    Closed,
    #[error("Ungültige Adresse: {0}")]
    InvalidUrl(String),
    #[error("{0}")]
    Element(String),
}

pub type Result<T> = std::result::Result<T, BrowserError>;

/// Gesamt-Timeout einer Aktion (inklusive Laden der Seite).
pub const ACTION_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Open(String),
    Read,
    Click(usize),
    /// Klick an Viewport-Koordinaten (aus der Vorschau).
    ClickAt(f64, f64),
    Type {
        element: usize,
        text: String,
        submit: bool,
    },
    Scroll {
        down: bool,
    },
    Back,
    Reload,
    /// Nur Screenshot/Info aktualisieren.
    Refresh,
}

impl Action {
    pub fn describe(&self) -> String {
        match self {
            Action::Open(url) => format!("Öffnen {url}"),
            Action::Read => "Seite lesen".into(),
            Action::Click(i) => format!("Klick auf [{i}]"),
            Action::ClickAt(x, y) => format!("Klick bei {x:.0},{y:.0}"),
            Action::Type {
                element,
                text,
                submit,
            } => {
                let n = text.chars().count();
                format!(
                    "Eingabe in [{element}] ({n} Zeichen){}",
                    if *submit { " + Enter" } else { "" }
                )
            }
            Action::Scroll { down: true } => "Nach unten scrollen".into(),
            Action::Scroll { down: false } => "Nach oben scrollen".into(),
            Action::Back => "Zurück".into(),
            Action::Reload => "Neu laden".into(),
            Action::Refresh => "Vorschau aktualisieren".into(),
        }
    }
}

/// Ergebnis einer Aktion.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub info: PageInfo,
    /// Textergebnis für das Modell.
    pub text: String,
    /// PNG des sichtbaren Bereichs (falls verfügbar).
    pub screenshot: Option<Vec<u8>>,
    /// Chrome wurde für diese Aktion neu gestartet.
    pub launched: bool,
    /// Bedienelemente (nur bei [`Action::Read`]).
    pub elements: Option<Vec<Element>>,
}

/// Teilbarer Zugriff auf einen (bei Bedarf gestarteten) Browser.
#[derive(Clone)]
pub struct BrowserHandle {
    browser: Arc<tokio::sync::Mutex<Option<Browser>>>,
    config: Arc<Mutex<BrowserConfig>>,
}

impl BrowserHandle {
    pub fn new(config: BrowserConfig) -> Self {
        Self {
            browser: Arc::new(tokio::sync::Mutex::new(None)),
            config: Arc::new(Mutex::new(config)),
        }
    }

    /// Neue Einstellungen gelten ab dem nächsten Start von Chrome.
    pub fn set_config(&self, config: BrowserConfig) {
        if let Ok(mut c) = self.config.lock() {
            *c = config;
        }
    }

    /// `Some(true)` = läuft, `Some(false)` = nicht gestartet, `None` = gerade beschäftigt.
    pub fn running(&self) -> Option<bool> {
        self.browser.try_lock().ok().map(|b| b.is_some())
    }

    /// Führt eine Aktion aus; startet Chrome bei Bedarf.
    pub async fn run(&self, action: Action) -> Result<Outcome> {
        let mut guard = self.browser.lock().await;
        let mut launched = false;
        if !guard.as_mut().is_some_and(Browser::is_alive) {
            let config = self
                .config
                .lock()
                .map(|c| c.clone())
                .map_err(|_| BrowserError::Launch("Konfiguration gesperrt".into()))?;
            *guard = Some(Browser::launch(&config).await?);
            launched = true;
        }
        let Some(browser) = guard.as_ref() else {
            return Err(BrowserError::Closed);
        };
        let result = tokio::time::timeout(ACTION_TIMEOUT, perform(browser, &action)).await;
        let result = match result {
            Ok(r) => r,
            Err(_) => Err(BrowserError::Timeout(action.describe())),
        };
        let outcome = match result {
            Ok((info, text, elements)) => Ok(Outcome {
                info,
                text,
                screenshot: browser.screenshot().await.ok(),
                launched,
                elements,
            }),
            Err(e) => Err(e),
        };
        if matches!(outcome, Err(BrowserError::Closed)) {
            *guard = None;
        }
        outcome
    }

    /// Beendet Chrome (wartet auf eine laufende Aktion).
    pub async fn close(&self) -> bool {
        let mut guard = self.browser.lock().await;
        match guard.take() {
            Some(browser) => {
                browser.close().await;
                true
            }
            None => false,
        }
    }
}

type Performed = (PageInfo, String, Option<Vec<Element>>);

async fn perform(browser: &Browser, action: &Action) -> Result<Performed> {
    let done = |info: PageInfo, verb: &str| {
        let text = format!("{verb}. Now at: {} – {}", info.url, info.title);
        (info, text, None)
    };
    Ok(match action {
        Action::Open(url) => done(browser.navigate(url).await?, "Opened"),
        Action::Read => {
            let content = browser.read().await?;
            let text = content.render();
            (content.info, text, Some(content.elements))
        }
        Action::Click(i) => done(browser.click(*i).await?, &format!("Clicked [{i}]")),
        Action::ClickAt(x, y) => {
            browser.click_at(*x, *y).await?;
            tokio::time::sleep(Duration::from_millis(400)).await;
            done(browser.info().await?, "Clicked")
        }
        Action::Type {
            element,
            text,
            submit,
        } => done(
            browser.type_text(*element, text, *submit).await?,
            &format!(
                "Typed into [{element}]{}",
                if *submit { " and pressed Enter" } else { "" }
            ),
        ),
        Action::Scroll { down } => done(
            browser.scroll(*down).await?,
            if *down {
                "Scrolled down"
            } else {
                "Scrolled up"
            },
        ),
        Action::Back => done(browser.back().await?, "Went back"),
        Action::Reload => done(browser.reload().await?, "Reloaded"),
        Action::Refresh => done(browser.info().await?, "Current page"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Liefert eine Testseite über HTTP (beliebig viele Anfragen).
    fn serve_page() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let body = r##"<!doctype html><html><head><title>Testseite</title></head><body>
                    <h1>Willkommen</h1><p>Geheimer Text 42</p>
                    <input id="q" placeholder="Suchbegriff">
                    <button onclick="document.title = 'Gesucht: ' + document.getElementById('q').value">Suchen</button>
                    <a href="#unten">Link</a></body></html>"##;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        url
    }

    /// Ende-zu-Ende mit echtem Chrome (headless, temporäres Profil).
    /// Wird übersprungen, wenn kein Chrome installiert ist.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn drives_real_chrome() {
        if find_executable("").is_none() {
            eprintln!("kein Chrome gefunden – Test übersprungen");
            return;
        }
        let profile = tempfile::tempdir().unwrap();
        let handle = BrowserHandle::new(BrowserConfig {
            executable: String::new(),
            profile_dir: profile.path().join("profil"),
            headless: true,
            width: 1024,
            height: 700,
        });
        assert_eq!(handle.running(), Some(false));
        let url = serve_page();

        let opened = handle.run(Action::Open(url.clone())).await.unwrap();
        assert!(opened.launched);
        assert_eq!(opened.info.title, "Testseite");
        let png = opened.screenshot.unwrap();
        assert_eq!(&png[1..4], b"PNG");

        let read = handle.run(Action::Read).await.unwrap();
        assert!(read.text.contains("Geheimer Text 42"), "{}", read.text);
        assert!(
            read.text.contains("[1] input:text \"Suchbegriff\""),
            "{}",
            read.text
        );
        assert!(read.text.contains("[2] button \"Suchen\""), "{}", read.text);

        handle
            .run(Action::Type {
                element: 1,
                text: "Rust".into(),
                submit: false,
            })
            .await
            .unwrap();
        let clicked = handle.run(Action::Click(2)).await.unwrap();
        assert!(!clicked.launched);
        assert_eq!(clicked.info.title, "Gesucht: Rust");

        assert!(matches!(
            handle.run(Action::Click(99)).await,
            Err(BrowserError::Element(_))
        ));
        assert!(matches!(
            handle.run(Action::Open("file:///etc/passwd".into())).await,
            Err(BrowserError::InvalidUrl(_))
        ));
        assert!(handle.close().await);
        assert_eq!(handle.running(), Some(false));
    }
}
