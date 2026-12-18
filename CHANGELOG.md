# Changelog

## [Unreleased]

### Spracheingabe

- Klarere Fehlermeldungen: nennen die Engine, ein Ausweichen auf die Cloud (inkl. der eigentlich gewählten lokalen Engine) und typische Ursachen (HTTP 401/403 → API-Key, HTTP 429 → Guthaben bzw. zu viele Anfragen)

### Modell-Favoriten

- Neuer Tab „⭐ Modelle“ (Einstellungen, auch per Knopf oben in der Leiste): Suche über alle aktiven Anbieter mit Wortsuche, Filter „nur Bildeingabe“/„nur mit Werkzeugen“, Kontextlänge, Listen neu laden
- Favoriten: per Stern hinzufügen/entfernen, Reihenfolge ändern, als aktives Modell verwenden, Modell-IDs manuell ergänzen; gespeichert in `settings.json` (`favorite_models`)
- Modellauswahl im Composer: Favoriten oben, „Alle Modelle“ eingeklappt (bei Suche aufgeklappt), Stern direkt in der Liste, Link „Modelle & Favoriten verwalten“

### Installation

- `packaging/install-desktop.sh`: Release-Build nach `~/.cargo/bin`, Startmenü-Eintrag (`ai-app.desktop`) und SVG-Icon für den aktuellen Nutzer; `--uninstall` entfernt alles außer den Daten

### Meilenstein 5 – Browser-Use

- `browser`: Chrome/Chromium-Start mit eigenem Profil (Port über `DevToolsActivePort`), schlanker CDP-Client über WebSocket (tokio-tungstenite) mit Zeitlimit pro Befehl
- Aktionen: Öffnen (nur http/https), Seite lesen (Text und nummerierte Bedienelemente), Klicken (echte Mausereignisse), Tippen (optional mit Enter), Scrollen, Zurück, Neu laden, PNG-Screenshot
- `BrowserHandle`: startet Chrome bei Bedarf, führt Aktionen nacheinander aus, Gesamt-Timeout 60 s, Abbruch jederzeit
- Browser-Panel: Adressleiste, Status, Screenshot-Vorschau (Klick wird an die Seite weitergegeben), Scrollen, Stopp, Beenden, Log mit Unterscheidung Du/Agent
- Agent-Werkzeuge `browser_open`, `browser_read`, `browser_click`, `browser_type`, `browser_scroll`, `browser_back`; Klicken/Tippen immer mit Freigabe (Karte zeigt das Element), Öffnen standardmäßig mit Freigabe; System-Prompt warnt vor Anweisungen aus Webseiten
- Einstellungen → Browser: Programm (Erkennung angezeigt), headless, Werkzeuge für den Agenten, Seiten ohne Rückfrage öffnen
- Chrome wird beim Beenden der App geschlossen
- 107 Tests, darunter Ende-zu-Ende-Tests mit echtem headless Chrome (werden ohne Chrome übersprungen)

### Meilenstein 4 – Speech-to-Text

- `stt`: Mikrofon-Aufnahme mit cpal (eigener Thread, Pegel, Obergrenze 10 Minuten), Downmix auf Mono, Resampling auf 16 kHz, WAV-Kodierung
- `SpeechToTextProvider`-Trait mit Verfügbarkeitsprüfung und Einrichtungshinweisen
- Provider: Cloud (OpenAI-kompatibel, Multipart-Upload), whisper.cpp, faster-whisper, eigener Befehl (z. B. Blitztext, ohne Shell)
- Mikrofon-Knopf im Composer mit Laufzeit, Pegelanzeige und Verwerfen; Text landet im Eingabefeld
- Einstellungen → Sprache: Engine, Sprache, Cloud-Anbieter und -Modell, lokale Pfade, „Verfügbarkeit prüfen“, optionaler Cloud-Fallback (standardmäßig aus)
- 101 Tests

### Meilenstein 3 – API & Agent

- `api`: OpenAI-kompatibler Client (reqwest + rustls) mit Modellliste, SSE-Parser (UTF-8-sicher über Chunk-Grenzen), Tool-Call-Akkumulation und Fehlermeldungen der Anbieter; API-Keys erscheinen nie in Logs oder Debug-Ausgaben
- Modellauswahl im Composer: alle aktiven Anbieter, live geladen, mit Filter und Hinweisen auf Vision/Werkzeuge
- Streaming-Antworten mit Live-Anzeige, Stopp-Knopf und Schrittzähler
- Bild- (Base64, Vision) und Textdatei-Anhänge
- Agent-Loop mit Werkzeugen `list_files`, `search`, `read_file`, `write_file`, `edit_file`, `run_command`; Freigabe-Karten im Chat, Ergebnisse gehen an das Modell zurück
- `fs_tools`: rekursive Liste und Textsuche (beachten `.gitignore`), Shell-Ausführung mit Risiko-Einstufung, Zeitlimit, Ausgabelimit und Beenden der ganzen Prozessgruppe
- Einstellungen → Agent: lesende Befehle automatisch ausführen, Zeitlimit, Schrittlimit, eigene Anweisungen
- Datenbank-Schema v2 (Spalte `meta`), Export-Schema v2 (v1 bleibt importierbar); beim Start werden unterbrochene Befehle als abgebrochen markiert
- Mock-Antworten und Mock-Modelle entfernt
- 89 Tests, darunter Ende-zu-Ende-Tests des Agenten gegen einen lokalen Skript-Server

### Meilenstein 2 – Persistenz & Dateien

- SQLite-Datenbank (rusqlite, gebündelt) mit Migration über `user_version`; Nachrichten werden pro Session lazy geladen
- `settings.json` mit Schema-Version, verzögertem Autospeichern und Sicherung einer defekten Datei
- Secret-Store für API-Keys: System-Keyring (keyring 4, Secret Service), Fallback-Datei mit Rechten 0600
- API-Anbieter-Verwaltung (OpenRouter, OpenAI-kompatibel, eigene Endpunkte) im Einstellungsfenster
- JSON-Export/-Import von Projekten und Sessions mit `schema_version`, `format`, strikter Validierung und neuen IDs
- Projekte/Sessions umbenennen und löschen (Bestätigungsdialog), Ordner zuordnen, Kontextmenüs
- `fs_tools`: Pfad-Sandbox (Traversal, Symlinks, `.git` geschützt), Text lesen/atomar schreiben, Suchen-/Ersetzen-Edits, Unified Diff, Änderungsvorschläge mit Konflikterkennung
- Datei-Fenster (Ansicht mit Highlighting, Bearbeiten, neue Datei) und Diff-Karten im Chat mit „Anwenden“/„Verwerfen“
- 56 Unit-Tests

### Meilenstein 1 – MVP-UI

- Cargo-Workspace mit den Crates `core`, `theme`, `storage`, `fs_tools`, `api`, `stt`, `browser`, `ui`
- 3-Spalten-Oberfläche (egui/eframe 0.38, glow-Backend)
- Chat-Ansicht mit eigenem Markdown-Renderer, Syntax-Highlighting (syntect) in Theme-Farben, Diff- und Terminal-Darstellung
- Composer mit Modellauswahl (Mock), Platzhalter-Buttons für Bild, Datei und Mikrofon, Senden mit Strg+Enter
- Lesender Dateibaum mit Lazy-Loading, beachtet `.gitignore`
- Theme-System: JSON-Schema v1 mit Validierung, 4 Presets, Farbeditor mit Live-Vorschau, Speichern/Export/Import
- Getrennte Schriftgrößen für UI, Chat, Code und Terminal
- 24 Unit-Tests
