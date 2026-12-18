# Changelog

## [Unreleased]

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
