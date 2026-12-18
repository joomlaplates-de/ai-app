//! Provider: Cloud (OpenAI-kompatibel), whisper.cpp, faster-whisper, eigener Befehl.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use tokio::process::Command;

use crate::{AudioClip, Availability, BoxFuture, Result, SpeechToTextProvider, SttError};

/// Zeitlimit für lokale Engines (das erste Laden eines Modells kann dauern).
const LOCAL_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const CLOUD_TIMEOUT: Duration = Duration::from_secs(5 * 60);

// ---------------------------------------------------------------------------
// Hilfen
// ---------------------------------------------------------------------------

/// Sucht ein Programm wie `which`: Pfade mit `/` direkt, sonst in `$PATH`.
pub fn which(program: &str) -> Option<PathBuf> {
    let program = program.trim();
    if program.is_empty() {
        return None;
    }
    let candidate = expand_home(program);
    if program.contains('/') {
        return is_executable(&candidate).then_some(candidate);
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(program))
            .find(|p| is_executable(p))
    })
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Ersetzt ein führendes `~/` durch das Home-Verzeichnis.
pub fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}

/// Schreibt den Clip in eine temporäre WAV-Datei (wird beim Drop gelöscht).
fn temp_wav(clip: &AudioClip) -> Result<tempfile::NamedTempFile> {
    use std::io::Write;
    let mut file = tempfile::Builder::new()
        .prefix("ai-app-stt-")
        .suffix(".wav")
        .tempfile()
        .map_err(|e| SttError::Io(format!("Temporäre Datei: {e}")))?;
    file.write_all(&clip.to_wav())
        .and_then(|()| file.flush())
        .map_err(|e| SttError::Io(format!("Temporäre Datei: {e}")))?;
    Ok(file)
}

/// Startet ein Programm ohne Shell und liefert stdout (getrimmt).
async fn run(program: &Path, args: &[String], timeout: Duration) -> Result<String> {
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| SttError::Engine(format!("{} startet nicht: {e}", program.display())))?;
    let output = tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| {
            SttError::Engine(format!(
                "Zeitlimit von {} s überschritten",
                timeout.as_secs()
            ))
        })?
        .map_err(|e| SttError::Engine(e.to_string()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = stderr.lines().rev().take(6).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        return Err(SttError::Engine(format!(
            "{} beendet mit {}: {}",
            program.display(),
            output.status,
            tail.join(" | ")
        )));
    }
    Ok(clean_text(&String::from_utf8_lossy(&output.stdout)))
}

/// Fasst Zeilen zusammen und entfernt Leerraum.
fn clean_text(raw: &str) -> String {
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn lang_arg(language: Option<&str>) -> String {
    language
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .unwrap_or("auto")
        .to_owned()
}

// ---------------------------------------------------------------------------
// Cloud
// ---------------------------------------------------------------------------

/// OpenAI-kompatibler Endpunkt `POST {base_url}/audio/transcriptions`
/// (OpenAI, Groq, lokale Server wie speaches …).
pub struct CloudProvider {
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
}

impl std::fmt::Debug for CloudProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudProvider")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("has_key", &self.api_key.is_some())
            .finish()
    }
}

impl CloudProvider {
    fn url(&self) -> String {
        format!(
            "{}/audio/transcriptions",
            self.base_url.trim().trim_end_matches('/')
        )
    }
}

impl SpeechToTextProvider for CloudProvider {
    fn name(&self) -> &str {
        "Cloud (OpenAI-kompatibel)"
    }

    fn check(&self) -> BoxFuture<'_, Availability> {
        Box::pin(async move {
            let url = self.base_url.trim();
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Availability::Missing("Ungültige Basis-URL des Anbieters".into());
            }
            if self.model.trim().is_empty() {
                return Availability::Missing("Kein Transkriptionsmodell angegeben".into());
            }
            Availability::Ready
        })
    }

    fn transcribe<'a>(
        &'a self,
        clip: &'a AudioClip,
        language: Option<&'a str>,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let client = reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .timeout(CLOUD_TIMEOUT)
                .user_agent(concat!("ai-app/", env!("CARGO_PKG_VERSION")))
                .build()
                .map_err(|e| SttError::Network(e.to_string()))?;
            let file = reqwest::multipart::Part::bytes(clip.to_wav())
                .file_name("aufnahme.wav")
                .mime_str("audio/wav")
                .map_err(|e| SttError::Network(e.to_string()))?;
            let mut form = reqwest::multipart::Form::new()
                .part("file", file)
                .text("model", self.model.trim().to_owned())
                .text("response_format", "json");
            let lang = lang_arg(language);
            if lang != "auto" {
                form = form.text("language", lang);
            }
            let mut request = client.post(self.url()).multipart(form);
            if let Some(key) = self.api_key.as_deref().filter(|k| !k.trim().is_empty()) {
                request = request.bearer_auth(key);
            }
            let response = request
                .send()
                .await
                .map_err(|e| SttError::Network(e.without_url().to_string()))?;
            let status = response.status();
            let body = response
                .text()
                .await
                .map_err(|e| SttError::Network(e.without_url().to_string()))?;
            if !status.is_success() {
                return Err(SttError::Http {
                    status: status.as_u16(),
                    message: error_message(&body),
                });
            }
            #[derive(Deserialize)]
            struct Reply {
                text: String,
            }
            let reply: Reply = serde_json::from_str(&body)
                .map_err(|e| SttError::Engine(format!("Antwort nicht lesbar: {e}")))?;
            Ok(clean_text(&reply.text))
        })
    }
}

fn error_message(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| body.trim().chars().take(300).collect())
}

// ---------------------------------------------------------------------------
// whisper.cpp
// ---------------------------------------------------------------------------

/// [whisper.cpp](https://github.com/ggml-org/whisper.cpp) über `whisper-cli`.
pub struct WhisperCppProvider {
    /// Programmname oder Pfad, z. B. `whisper-cli`.
    pub binary: String,
    /// Pfad zum ggml-Modell, z. B. `~/models/ggml-base.bin`.
    pub model: String,
}

impl SpeechToTextProvider for WhisperCppProvider {
    fn name(&self) -> &str {
        "whisper.cpp"
    }

    fn check(&self) -> BoxFuture<'_, Availability> {
        Box::pin(async move {
            if which(&self.binary).is_none() {
                return Availability::Missing(format!(
                    "„{}“ nicht gefunden. whisper.cpp bauen (github.com/ggml-org/whisper.cpp) \
                     und den Pfad zu whisper-cli eintragen.",
                    self.binary
                ));
            }
            if self.model.trim().is_empty() || !expand_home(self.model.trim()).is_file() {
                return Availability::Missing(
                    "Modelldatei fehlt – z. B. ggml-base.bin oder ggml-large-v3-turbo.bin \
                     herunterladen und den Pfad eintragen."
                        .into(),
                );
            }
            Availability::Ready
        })
    }

    fn transcribe<'a>(
        &'a self,
        clip: &'a AudioClip,
        language: Option<&'a str>,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let program = which(&self.binary)
                .ok_or_else(|| SttError::Unavailable(format!("{} nicht gefunden", self.binary)))?;
            let wav = temp_wav(clip)?;
            let args = vec![
                "-m".into(),
                expand_home(self.model.trim()).display().to_string(),
                "-f".into(),
                wav.path().display().to_string(),
                "-l".into(),
                lang_arg(language),
                "-nt".into(),
                "-np".into(),
            ];
            run(&program, &args, LOCAL_TIMEOUT).await
        })
    }
}

// ---------------------------------------------------------------------------
// faster-whisper
// ---------------------------------------------------------------------------

const FASTER_WHISPER_SCRIPT: &str = r#"
import sys
from faster_whisper import WhisperModel
path, model, lang = sys.argv[1], sys.argv[2], sys.argv[3]
m = WhisperModel(model, device="auto", compute_type="default")
segments, _ = m.transcribe(path, language=None if lang == "auto" else lang, vad_filter=True)
print(" ".join(s.text.strip() for s in segments))
"#;

/// [faster-whisper](https://github.com/SYSTRAN/faster-whisper) über Python.
pub struct FasterWhisperProvider {
    /// Python-Interpreter, z. B. `python3` oder der aus einem venv.
    pub python: String,
    /// Modellname (`small`, `medium`, `large-v3` …) oder lokaler Pfad.
    pub model: String,
}

impl SpeechToTextProvider for FasterWhisperProvider {
    fn name(&self) -> &str {
        "faster-whisper"
    }

    fn check(&self) -> BoxFuture<'_, Availability> {
        Box::pin(async move {
            let Some(python) = which(&self.python) else {
                return Availability::Missing(format!("Python „{}“ nicht gefunden", self.python));
            };
            let args = vec!["-c".to_owned(), "import faster_whisper".to_owned()];
            match run(&python, &args, Duration::from_secs(30)).await {
                Ok(_) => Availability::Ready,
                Err(_) => Availability::Missing(
                    "Python-Paket faster-whisper fehlt – z. B. `pip install faster-whisper` \
                     in einem venv und dessen python eintragen."
                        .into(),
                ),
            }
        })
    }

    fn transcribe<'a>(
        &'a self,
        clip: &'a AudioClip,
        language: Option<&'a str>,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let python = which(&self.python)
                .ok_or_else(|| SttError::Unavailable(format!("{} nicht gefunden", self.python)))?;
            let wav = temp_wav(clip)?;
            let model = if self.model.trim().is_empty() {
                "small".to_owned()
            } else {
                self.model.trim().to_owned()
            };
            let args = vec![
                "-c".into(),
                FASTER_WHISPER_SCRIPT.into(),
                wav.path().display().to_string(),
                model,
                lang_arg(language),
            ];
            run(&python, &args, LOCAL_TIMEOUT).await
        })
    }
}

// ---------------------------------------------------------------------------
// Eigener Befehl (z. B. Blitztext)
// ---------------------------------------------------------------------------

/// Beliebiges Programm, das eine WAV-Datei transkribiert und den Text auf
/// stdout ausgibt. Platzhalter: `{file}` (WAV-Pfad) und `{lang}`.
/// Fehlt `{file}`, wird der Pfad angehängt. Es wird keine Shell verwendet.
pub struct CommandProvider {
    pub template: String,
}

impl CommandProvider {
    fn args(&self, file: &Path, language: Option<&str>) -> Option<(String, Vec<String>)> {
        let mut words = self.template.split_whitespace();
        let program = words.next()?.to_owned();
        let file = file.display().to_string();
        let lang = lang_arg(language);
        let mut args: Vec<String> = words
            .map(|w| w.replace("{file}", &file).replace("{lang}", &lang))
            .collect();
        if !self.template.contains("{file}") {
            args.push(file);
        }
        Some((program, args))
    }
}

impl SpeechToTextProvider for CommandProvider {
    fn name(&self) -> &str {
        "Eigener Befehl"
    }

    fn check(&self) -> BoxFuture<'_, Availability> {
        Box::pin(async move {
            match self.template.split_whitespace().next() {
                None => Availability::Missing("Kein Befehl eingetragen".into()),
                Some(program) if which(program).is_none() => {
                    Availability::Missing(format!("Programm „{program}“ nicht gefunden"))
                }
                Some(_) => Availability::Ready,
            }
        })
    }

    fn transcribe<'a>(
        &'a self,
        clip: &'a AudioClip,
        language: Option<&'a str>,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let wav = temp_wav(clip)?;
            let (program, args) = self
                .args(wav.path(), language)
                .ok_or_else(|| SttError::Unavailable("Kein Befehl eingetragen".into()))?;
            let program = which(&program)
                .ok_or_else(|| SttError::Unavailable(format!("{program} nicht gefunden")))?;
            run(&program, &args, LOCAL_TIMEOUT).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> AudioClip {
        AudioClip {
            samples: vec![0; 1600],
            sample_rate: 16_000,
        }
    }

    #[test]
    fn finds_programs() {
        assert!(which("sh").is_some());
        assert!(which("/bin/sh").is_some());
        assert!(which("gibt-es-sicher-nicht-xyz").is_none());
        assert!(which("").is_none());
    }

    #[test]
    fn builds_command_args_without_shell() {
        let p = CommandProvider {
            template: "tool --in {file} --lang={lang}".into(),
        };
        let (prog, args) = p.args(Path::new("/tmp/a b.wav"), Some("de")).unwrap();
        assert_eq!(prog, "tool");
        assert_eq!(args, vec!["--in", "/tmp/a b.wav", "--lang=de"]);
        let p = CommandProvider {
            template: "tool -q".into(),
        };
        let (_, args) = p.args(Path::new("/x.wav"), None).unwrap();
        assert_eq!(args, vec!["-q", "/x.wav"]);
    }

    #[tokio::test]
    async fn command_provider_runs_and_reports_errors() {
        // `cat` gibt die WAV-Datei aus – hier nur, um den Ablauf zu prüfen:
        // `echo` liefert den Text, Fehler liefern stderr.
        let ok = CommandProvider {
            template: "echo Hallo   Welt".into(),
        };
        assert_eq!(ok.check().await, Availability::Ready);
        let text = ok.transcribe(&clip(), Some("de")).await.unwrap();
        assert!(text.starts_with("Hallo Welt /"), "{text}");

        let fail = CommandProvider {
            template: "sh -c {lang}".into(),
        };
        let err = fail.transcribe(&clip(), Some("exit 3")).await;
        assert!(err.is_err());

        let missing = CommandProvider {
            template: "gibt-es-nicht-xyz {file}".into(),
        };
        assert!(matches!(missing.check().await, Availability::Missing(_)));
    }

    #[tokio::test]
    async fn local_engines_report_missing_setup() {
        let cpp = WhisperCppProvider {
            binary: "gibt-es-nicht-whisper".into(),
            model: String::new(),
        };
        assert!(
            matches!(cpp.check().await, Availability::Missing(m) if m.contains("nicht gefunden"))
        );
        let cpp = WhisperCppProvider {
            binary: "sh".into(),
            model: "/gibt/es/nicht.bin".into(),
        };
        assert!(matches!(cpp.check().await, Availability::Missing(m) if m.contains("Modelldatei")));
        let fw = FasterWhisperProvider {
            python: "gibt-es-nicht-python".into(),
            model: "small".into(),
        };
        assert!(matches!(fw.check().await, Availability::Missing(_)));
    }

    #[test]
    fn cleans_text_and_errors() {
        assert_eq!(clean_text("  Hallo\n\n  Welt \n"), "Hallo Welt");
        assert_eq!(
            error_message(r#"{"error":{"message":"bad key"}}"#),
            "bad key"
        );
        assert_eq!(lang_arg(Some(" ")), "auto");
    }

    /// Minimaler HTTP-Server für genau eine Anfrage.
    fn serve_once(status: &str, body: &str) -> (String, std::thread::JoinHandle<Vec<u8>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}"
        );
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 8192];
            loop {
                let n = stream.read(&mut buf).unwrap();
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request).into_owned();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len: usize = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + len {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            stream.write_all(response.as_bytes()).unwrap();
            request
        });
        (url, handle)
    }

    #[tokio::test]
    async fn cloud_provider_uploads_wav_multipart() {
        let (url, server) = serve_once("200 OK", r#"{"text":" Hallo aus der Cloud. "}"#);
        let p = CloudProvider {
            base_url: url,
            api_key: Some("sk-test".into()),
            model: "whisper-1".into(),
        };
        assert_eq!(p.check().await, Availability::Ready);
        let text = p.transcribe(&clip(), Some("de")).await.unwrap();
        assert_eq!(text, "Hallo aus der Cloud.");
        let raw = String::from_utf8_lossy(&server.join().unwrap()).into_owned();
        assert!(raw.starts_with("POST /v1/audio/transcriptions"));
        assert!(
            raw.to_ascii_lowercase()
                .contains("authorization: bearer sk-test")
        );
        assert!(raw.contains("multipart/form-data"));
        assert!(raw.contains("name=\"model\"\r\n\r\nwhisper-1"));
        assert!(raw.contains("name=\"language\"\r\n\r\nde"));
        assert!(raw.contains("RIFF"));
        assert!(!format!("{p:?}").contains("sk-test"));

        let (url, server) = serve_once(
            "401 Unauthorized",
            r#"{"error":{"message":"Incorrect API key"}}"#,
        );
        let p = CloudProvider {
            base_url: url,
            api_key: None,
            model: "whisper-1".into(),
        };
        let err = p.transcribe(&clip(), None).await.unwrap_err();
        assert!(
            matches!(err, SttError::Http { status: 401, ref message } if message == "Incorrect API key")
        );
        server.join().unwrap();
    }
}
