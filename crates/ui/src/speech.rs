//! Spracheingabe: Aufnahme → Transkription → Text im Composer.
//!
//! Die Transkription läuft auf der Agent-Runtime im Hintergrund. Der Text
//! wird nur in das Eingabefeld eingefügt, nie automatisch gesendet.

use std::collections::HashMap;
use std::time::Duration;

use aiapp_core::{ProviderKind, SttEngine};
use aiapp_stt::{
    AudioClip, Availability, CloudProvider, CommandProvider, FasterWhisperProvider, Recorder,
    SpeechToTextProvider, WhisperCppProvider,
};

use crate::agent::AgentEvent;
use crate::app::{AiApp, StatusKind};

const MIN_CLIP: Duration = Duration::from_millis(400);

pub enum SpeechEvent {
    Transcribed {
        result: Result<String, String>,
        /// Name der Engine, die tatsächlich transkribiert hat.
        engine: String,
        fallback_note: Option<String>,
    },
    Checked {
        engine: SttEngine,
        availability: Availability,
    },
}

pub enum CheckState {
    Running,
    Done(Availability),
}

#[derive(Default)]
pub struct Speech {
    recorder: Option<Recorder>,
    pub transcribing: bool,
    pub checks: HashMap<SttEngine, CheckState>,
}

impl Speech {
    /// Pegel 0…1 und Dauer der laufenden Aufnahme.
    pub fn recording_state(&self) -> Option<(f32, Duration, bool)> {
        self.recorder
            .as_ref()
            .map(|r| (r.level(), r.elapsed(), r.is_full()))
    }
}

impl AiApp {
    /// Baut den Provider für eine Engine aus den Einstellungen.
    fn stt_provider(&mut self, engine: SttEngine) -> Result<Box<dyn SpeechToTextProvider>, String> {
        let s = self.settings.speech.clone();
        Ok(match engine {
            SttEngine::Cloud => {
                let provider = self
                    .provider(&s.cloud_provider_id)
                    .cloned()
                    .ok_or_else(|| {
                        "Für die Cloud-Transkription ist kein API-Anbieter gewählt \
                         (Einstellungen → Sprache)"
                            .to_owned()
                    })?;
                if provider.kind == ProviderKind::OpenRouter {
                    return Err("OpenRouter bietet keine Audio-Transkription – bitte einen \
                         OpenAI-kompatiblen Anbieter wählen"
                        .into());
                }
                let api_key = self
                    .secrets()
                    .and_then(|store| store.get(&provider.id).ok().flatten());
                Box::new(CloudProvider {
                    base_url: provider.base_url,
                    api_key,
                    model: s.cloud_model,
                })
            }
            SttEngine::WhisperCpp => Box::new(WhisperCppProvider {
                binary: s.whisper_cpp_binary,
                model: s.whisper_cpp_model,
            }),
            SttEngine::FasterWhisper => Box::new(FasterWhisperProvider {
                python: s.faster_whisper_python,
                model: s.faster_whisper_model,
            }),
            SttEngine::Command => Box::new(CommandProvider {
                template: s.command_template,
            }),
        })
    }

    /// Mikrofon-Knopf: Aufnahme starten bzw. beenden und transkribieren.
    pub fn toggle_recording(&mut self) {
        if self.speech.recorder.is_some() {
            self.stop_recording();
            return;
        }
        if self.speech.transcribing {
            return;
        }
        match Recorder::start() {
            Ok(recorder) => {
                let text = format!(
                    "Aufnahme läuft ({}) – erneut klicken zum Beenden",
                    recorder.device_name
                );
                self.speech.recorder = Some(recorder);
                self.set_status(StatusKind::Info, text);
            }
            Err(e) => self.set_status(StatusKind::Error, format!("Mikrofon: {e}")),
        }
    }

    /// Verwirft die laufende Aufnahme.
    pub fn cancel_recording(&mut self) {
        if self.speech.recorder.take().is_some() {
            self.set_status(StatusKind::Info, "Aufnahme verworfen");
        }
    }

    fn stop_recording(&mut self) {
        let Some(recorder) = self.speech.recorder.take() else {
            return;
        };
        let clip = recorder.stop();
        if clip.duration() < MIN_CLIP {
            self.set_status(StatusKind::Info, "Aufnahme zu kurz");
            return;
        }
        if clip.is_silent() {
            self.set_status(
                StatusKind::Error,
                "Nur Stille aufgenommen – Mikrofon stummgeschaltet oder falsches Eingabegerät?",
            );
            return;
        }
        self.transcribe(clip);
    }

    fn transcribe(&mut self, clip: AudioClip) {
        let settings = self.settings.speech.clone();
        let primary = match self.stt_provider(settings.engine) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(StatusKind::Error, e);
                return;
            }
        };
        let fallback = if settings.engine.is_local() && settings.fallback_to_cloud {
            self.stt_provider(SttEngine::Cloud).ok()
        } else {
            None
        };
        let language = settings.language.trim().to_owned();
        self.speech.transcribing = true;
        self.set_status(
            StatusKind::Info,
            format!(
                "Transkribiere {:.0} s Audio …",
                clip.duration().as_secs_f32()
            ),
        );

        let spawned = self.agent.spawn(async move {
            let lang = Some(language.as_str());
            let event = match primary.check().await {
                Availability::Ready => SpeechEvent::Transcribed {
                    result: primary
                        .transcribe(&clip, lang)
                        .await
                        .map_err(|e| e.to_string()),
                    engine: primary.name().to_owned(),
                    fallback_note: None,
                },
                Availability::Missing(hint) => match fallback {
                    Some(cloud) => SpeechEvent::Transcribed {
                        result: cloud
                            .transcribe(&clip, lang)
                            .await
                            .map_err(|e| e.to_string()),
                        engine: cloud.name().to_owned(),
                        fallback_note: Some(format!("{} nicht verfügbar: {hint}", primary.name())),
                    },
                    None => SpeechEvent::Transcribed {
                        result: Err(format!(
                            "{} ist nicht eingerichtet: {hint} (Einstellungen → Sprache)",
                            primary.name()
                        )),
                        engine: primary.name().to_owned(),
                        fallback_note: None,
                    },
                },
            };
            AgentEvent::Speech(event)
        });
        if spawned.is_none() {
            self.speech.transcribing = false;
            self.set_status(StatusKind::Error, "Hintergrund-Runtime nicht verfügbar");
        }
    }

    /// Prüft alle Engines (Einstellungen → Sprache → „Prüfen“).
    pub fn check_stt_engines(&mut self) {
        for engine in SttEngine::ALL {
            let availability = match self.stt_provider(engine) {
                Ok(provider) => {
                    self.speech.checks.insert(engine, CheckState::Running);
                    self.agent.spawn(async move {
                        AgentEvent::Speech(SpeechEvent::Checked {
                            engine,
                            availability: provider.check().await,
                        })
                    });
                    continue;
                }
                Err(e) => Availability::Missing(e),
            };
            self.speech
                .checks
                .insert(engine, CheckState::Done(availability));
        }
    }

    pub(crate) fn handle_speech_event(&mut self, event: SpeechEvent) {
        match event {
            SpeechEvent::Checked {
                engine,
                availability,
            } => {
                self.speech
                    .checks
                    .insert(engine, CheckState::Done(availability));
            }
            SpeechEvent::Transcribed {
                result,
                engine,
                fallback_note,
            } => {
                self.speech.transcribing = false;
                match result {
                    Ok(text) if text.trim().is_empty() => {
                        self.set_status(StatusKind::Info, "Keine Sprache erkannt");
                    }
                    Ok(text) => {
                        let composer = &mut self.composer.text;
                        if !composer.is_empty() && !composer.ends_with(char::is_whitespace) {
                            composer.push(' ');
                        }
                        composer.push_str(text.trim());
                        let mut status = format!("Transkribiert mit {engine}");
                        if let Some(note) = fallback_note {
                            status.push_str(&format!(" · {note}"));
                        }
                        self.set_status(StatusKind::Success, status);
                    }
                    Err(e) => self.set_status(StatusKind::Error, format!("Speech-to-Text: {e}")),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use aiapp_core::{ProviderConfig, ProviderKind};
    use aiapp_storage::{AppPaths, SecretStore};
    use eframe::egui;

    use super::*;

    fn app(dir: &std::path::Path) -> AiApp {
        AiApp::with_paths(
            &egui::Context::default(),
            Some(AppPaths::under(dir)),
            Some(SecretStore::file_only(dir.join("secrets.json"))),
        )
    }

    fn clip() -> AudioClip {
        AudioClip {
            samples: (0..16_000).map(|i| ((i % 100) as i16 - 50) * 300).collect(),
            sample_rate: 16_000,
        }
    }

    fn wait(app: &mut AiApp) {
        let start = Instant::now();
        while app.speech.transcribing {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "Zeitüberschreitung"
            );
            app.poll_agent();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn command_engine_appends_text_to_composer() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.settings.speech.engine = SttEngine::Command;
        app.settings.speech.command_template = "echo Hallo Welt".into();
        app.composer.text = "Vorher".into();
        app.transcribe(clip());
        assert!(app.speech.transcribing);
        wait(&mut app);
        assert!(
            app.composer.text.starts_with("Vorher Hallo Welt /"),
            "{}",
            app.composer.text
        );
    }

    #[test]
    fn missing_local_engine_shows_hint_without_cloud_upload() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.settings.speech.engine = SttEngine::WhisperCpp;
        app.settings.speech.whisper_cpp_binary = "gibt-es-nicht-whisper".into();
        app.settings.speech.fallback_to_cloud = false;
        app.transcribe(clip());
        wait(&mut app);
        assert!(app.composer.text.is_empty());
        let status = app.status.as_ref().unwrap();
        assert!(status.kind == StatusKind::Error);
        assert!(
            status.text.contains("nicht eingerichtet"),
            "{}",
            status.text
        );
    }

    #[test]
    fn falls_back_to_cloud_when_enabled() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 65536];
            // Header + kompletten Body lesen (WAV ~32 KiB).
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
            let body = r#"{"text":"aus der Cloud"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}"
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.settings.providers.push(ProviderConfig {
            id: "lokal".into(),
            name: "Lokaler Server".into(),
            kind: ProviderKind::OpenAiCompatible,
            base_url: url,
            enabled: true,
        });
        app.settings.speech.cloud_provider_id = "lokal".into();
        app.settings.speech.engine = SttEngine::FasterWhisper;
        app.settings.speech.faster_whisper_python = "gibt-es-nicht-python".into();
        app.settings.speech.fallback_to_cloud = true;
        app.transcribe(clip());
        wait(&mut app);
        server.join().unwrap();
        assert_eq!(app.composer.text, "aus der Cloud");
        assert!(
            app.status
                .as_ref()
                .unwrap()
                .text
                .contains("nicht verfügbar")
        );
    }

    #[test]
    fn openrouter_is_rejected_for_transcription() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.settings.speech.engine = SttEngine::Cloud;
        app.settings.speech.cloud_provider_id = "openrouter".into();
        app.transcribe(clip());
        assert!(!app.speech.transcribing);
        assert!(app.status.as_ref().unwrap().text.contains("OpenRouter"));
    }
}
