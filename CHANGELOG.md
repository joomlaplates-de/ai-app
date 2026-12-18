# Changelog

## [Unreleased]

### Meilenstein 1 – MVP-UI

- Cargo-Workspace mit den Crates `core`, `theme`, `storage`, `fs_tools`, `api`, `stt`, `browser`, `ui`
- 3-Spalten-Oberfläche (egui/eframe 0.38, glow-Backend)
- Chat-Ansicht mit eigenem Markdown-Renderer, Syntax-Highlighting (syntect) in Theme-Farben, Diff- und Terminal-Darstellung
- Composer mit Modellauswahl (Mock), Platzhalter-Buttons für Bild, Datei und Mikrofon, Senden mit Strg+Enter
- Lesender Dateibaum mit Lazy-Loading, beachtet `.gitignore`
- Theme-System: JSON-Schema v1 mit Validierung, 4 Presets, Farbeditor mit Live-Vorschau, Speichern/Export/Import
- Getrennte Schriftgrößen für UI, Chat, Code und Terminal
- 24 Unit-Tests
