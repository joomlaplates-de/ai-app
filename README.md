# ai-app

Native, schlanke Linux-Desktop-App in Rust – eine lokale Alternative zu Claude Code.
UI mit [egui/eframe](https://github.com/emilk/egui), kein Node.js.

> **Status: Meilenstein 2 (Persistenz & Dateien).** Chat-Antworten und Modelle sind noch Mock-Daten (echte API ab Meilenstein 3).

## Funktionen

- 3-Spalten-Layout mit verstellbaren Seitenleisten
  - **Links:** Projekte und Sessions
  - **Mitte:** Chat mit Markdown, Syntax-Highlighting, Diff-Farben, Terminal-Ausgaben; Composer mit Modellauswahl (Mock) und Platzhaltern für Bild/Datei/Mikrofon
  - **Rechts:** Dateibaum des Projekts (beachtet `.gitignore`) und Platzhalter für Browser-Use
- Theme-System mit JSON-Dateien: Presets *Dark*, *Light*, *Nord*, *Gruvbox*, Farbeditor mit Live-Vorschau, Speichern, Export und Import
- Getrennte Schriftgrößen: `ui_font_size`, `chat_font_size`, `code_font_size`, `terminal_font_size`
- Persistenz: Projekte, Sessions und Nachrichten in SQLite; Einstellungen in `settings.json` (automatisch gespeichert)
- Projekte/Sessions anlegen, umbenennen, löschen (mit Bestätigung), Ordner zuordnen – per Rechtsklick
- JSON-Export/-Import von Projekten und Sessions (`schema_version`, Validierung, neue IDs beim Import)
- API-Anbieter (OpenRouter, OpenAI-kompatibel, eigene) mit Keys im System-Keyring
- Dateien öffnen, bearbeiten, neu anlegen – Änderungen erscheinen als **Diff im Chat** und werden erst nach Freigabe geschrieben
- Pfad-Sandbox: kein Zugriff außerhalb des Projektordners (auch nicht über `..` oder Symlinks), `.git/` ist schreibgeschützt

## Bauen & Starten

Voraussetzungen (Ubuntu/Debian):

```bash
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev
```

```bash
cargo run            # Debug
cargo run --release  # optimiert, gestrippt
cargo test --workspace
```

## Workspace

| Crate | Paket | Aufgabe |
|---|---|---|
| `crates/core` | `aiapp-core` | Domänentypen (Projekt, Session, Nachricht), Einstellungen |
| `crates/theme` | `aiapp-theme` | Theme-Schema, Validierung, Presets, Laden/Speichern |
| `crates/storage` | `aiapp-storage` | XDG-Pfade, settings.json, SQLite, Secret-Store, Export/Import |
| `crates/fs_tools` | `aiapp-fs-tools` | Dateibaum, Sandbox, Lesen/Schreiben, Edits, Diff; CLI (M3) |
| `crates/api` | `aiapp-api` | OpenRouter / OpenAI-kompatibel, SSE (M3) |
| `crates/stt` | `aiapp-stt` | `SpeechToTextProvider`, Cloud + lokal (M4) |
| `crates/browser` | `aiapp-browser` | Browser-Use über CDP (M5) |
| `crates/ui` | `aiapp-ui` | Desktop-Oberfläche, Binary `ai-app` |

Die Pakete heißen `aiapp-*`, weil ein Crate namens `core` mit Rusts eingebautem `core` kollidieren würde.

## Daten & Sicherheit

Alle lokalen Daten liegen **außerhalb** des Repositories:

| Was | Wo |
|---|---|
| Einstellungen | `~/.config/ai-app/settings.json` (enthält **keine** API-Keys) |
| Eigene Themes | `~/.config/ai-app/themes/*.json` |
| API-Keys | System-Keyring (Secret Service); Fallback `~/.config/ai-app/secrets.json` mit Rechten 0600 |
| Projekte, Sessions, Nachrichten | `~/.local/share/ai-app/ai-app.db` (SQLite) |

Die `.gitignore` schließt zusätzlich `.env*`, Schlüssel, Datenbanken und lokale Konfigurationen aus.

## Theme-Format

```json
{
  "schema_version": 1,
  "id": "nord",
  "name": "Nord",
  "author": "ai-app",
  "mode": "dark",
  "typography": { "ui_font": "default", "code_font": "default" },
  "colors": {
    "background": { "app": "#2E3440", "panel": "#3B4252", "input": "#434C5E", "code": "#292E39" },
    "text":       { "primary": "#ECEFF4", "secondary": "#D8DEE9", "muted": "#8C96AA", "on_accent": "#2E3440" },
    "border":     { "default": "#4C566A", "focus": "#88C0D0" },
    "accent":     { "primary": "#88C0D0", "hover": "#8FBCBB", "selection": "#5E81AC" },
    "status":     { "success": "#A3BE8C", "warning": "#EBCB8B", "error": "#BF616A", "info": "#81A1C1" },
    "syntax": {
      "keyword": "#81A1C1", "string": "#A3BE8C", "comment": "#7B88A1", "function": "#88C0D0",
      "type": "#8FBCBB", "number": "#B48EAD",
      "diff_add": "#A3BE8C", "diff_add_bg": "#34403A",
      "diff_remove": "#BF616A", "diff_remove_bg": "#45333A"
    }
  }
}
```

Regeln: Farben streng `#RRGGBB`; `id` 1–64 Zeichen aus `a–z 0–9 - _`; unbekannte Felder werden abgelehnt;
IDs der Presets (`dark`, `light`, `nord`, `gruvbox`) sind reserviert.

## Export-Format

```json
{
  "schema_version": 1,
  "format": "ai-app",
  "kind": "project",
  "app_version": "0.1.0",
  "exported_at": 1734550000000,
  "project": { "name": "…", "path": "…", "created_at": 0, "updated_at": 0, "sessions": [ … ] },
  "session": null
}
```

Beim Import werden alle IDs neu vergeben, offene Dateiänderungen deaktiviert (ein Import löst nie Schreibzugriffe aus)
und ein Projektordner nur übernommen, wenn er auf diesem Rechner existiert. API-Keys sind nie Teil eines Exports.

## Fahrplan

1. **MVP-UI** ✅
2. **Persistenz & Dateien** ✅
3. API & Agent-Loop (OpenRouter/OpenAI-kompatibel, SSE, Anhänge, Tool-Calls, CLI mit Freigabe)
4. Speech-to-Text (Cloud + lokal: Blitztext / faster-whisper / whisper.cpp)
5. Browser-Use (CDP, Screenshot-Vorschau, Log, Agent-Tools)
