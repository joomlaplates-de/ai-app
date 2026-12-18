# ai-app

Native, schlanke Linux-Desktop-App in Rust – eine lokale Alternative zu Claude Code.
UI mit [egui/eframe](https://github.com/emilk/egui), kein Node.js.

> **Status: Meilenstein 5 (Browser-Use).** Alle fünf geplanten Meilensteine sind umgesetzt.

## Funktionen

- 3-Spalten-Layout mit verstellbaren Seitenleisten
  - **Links:** Projekte und Sessions
  - **Mitte:** Chat mit Markdown, Syntax-Highlighting und Live-Streaming; Composer mit Modellauswahl, Bild- und Datei-Anhängen und Spracheingabe
  - **Rechts:** Dateibaum des Projekts (beachtet `.gitignore`) und Browser mit Adressleiste, Screenshot-Vorschau und Log
- Theme-System mit JSON-Dateien: Presets *Dark*, *Light*, *Nord*, *Gruvbox*, Farbeditor mit Live-Vorschau, Speichern, Export und Import
- Getrennte Schriftgrößen: `ui_font_size`, `chat_font_size`, `code_font_size`, `terminal_font_size`
- Persistenz: Projekte, Sessions und Nachrichten in SQLite; Einstellungen in `settings.json` (automatisch gespeichert)
- Projekte/Sessions anlegen, umbenennen, löschen (mit Bestätigung), Ordner zuordnen – per Rechtsklick
- JSON-Export/-Import von Projekten und Sessions (`schema_version`, Validierung, neue IDs beim Import)
- API-Anbieter (OpenRouter, OpenAI-kompatibel, eigene) mit Keys im System-Keyring
- Dateien öffnen, bearbeiten, neu anlegen – Änderungen erscheinen als **Diff im Chat** und werden erst nach Freigabe geschrieben
- Pfad-Sandbox: kein Zugriff außerhalb des Projektordners (auch nicht über `..` oder Symlinks), `.git/` ist schreibgeschützt
- Chat mit OpenRouter und OpenAI-kompatiblen Endpunkten (OpenAI, Ollama, LM Studio …): Modellliste live, SSE-Streaming, Stopp-Knopf
- **⭐ Modelle** (oben in der Leiste bzw. Einstellungen → Modelle): Modelle aller Anbieter durchsuchen (mehrere Wörter, nur Vision, nur mit Werkzeugen), Favoriten festlegen, sortieren und eigene Modell-IDs ergänzen. Favoriten stehen in der Modellauswahl unter dem Eingabefeld ganz oben; der Stern ☆/★ funktioniert auch direkt dort
- Agent mit Werkzeugen – siehe unten
- Spracheingabe über das Mikrofon (Cloud oder lokal) – siehe unten
- Browser-Use: Chrome/Chromium über CDP, für dich und für den Agenten – siehe unten

## Bauen & Starten

Voraussetzungen (Ubuntu/Debian):

```bash
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev libasound2-dev
```

Für Browser-Use zur Laufzeit: Google Chrome, Chromium, Edge oder Brave.

### Ins Startmenü installieren

```bash
packaging/install-desktop.sh              # baut Release, installiert nach ~/.cargo/bin + Startmenü-Eintrag
packaging/install-desktop.sh --uninstall  # entfernt Programm, Eintrag und Icon (Daten bleiben)
```

Danach erscheint **ai-app** im Startmenü unter *Entwicklung*; per Rechtsklick → *Zu Favoriten hinzufügen*
landet es in den Favoriten. Nach Code-Änderungen das Skript erneut ausführen.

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
| `crates/fs_tools` | `aiapp-fs-tools` | Dateibaum, Sandbox, Lesen/Schreiben, Edits, Diff, Suche, Shell-Befehle |
| `crates/api` | `aiapp-api` | OpenRouter / OpenAI-kompatibel: Modellliste, SSE-Streaming, Tool-Calls |
| `crates/stt` | `aiapp-stt` | Mikrofon-Aufnahme, `SpeechToTextProvider`: Cloud, whisper.cpp, faster-whisper, eigener Befehl |
| `crates/browser` | `aiapp-browser` | Chrome starten (eigenes Profil), CDP über WebSocket, Seiten-Aktionen, Screenshots |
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
| Browser-Profil (Cookies, Cache der App) | `~/.local/share/ai-app/browser-profile/` (Rechte 0700) |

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

## Agent & Freigaben

Das Modell kann im Projektordner diese Werkzeuge aufrufen:

| Werkzeug | Freigabe |
|---|---|
| `list_files`, `search`, `read_file` | keine – außer bei sensiblen Dateien (`.env`, Schlüssel …) |
| `write_file`, `edit_file` | immer – als Diff-Karte im Chat (*Anwenden* / *Verwerfen*) |
| `run_command` | immer; optional nicht für rein lesende Befehle wie `ls`, `git status` |
| `browser_read`, `browser_scroll`, `browser_back` | keine |
| `browser_open` | ja – außer „Seiten ohne Rückfrage öffnen“ ist aktiv |
| `browser_click`, `browser_type` | immer; die Karte zeigt das Element aus dem letzten Lesen |

Befehle laufen mit `sh -c` im Projektordner, ohne Standardeingabe, mit Zeitlimit und gekürzter Ausgabe.
Bei Timeout oder *Stopp* wird die ganze Prozessgruppe beendet. Pro Nutzer-Nachricht gibt es ein
Schrittlimit (Einstellungen → Agent). Abgelehnte Aktionen meldet die App dem Modell zurück.

## Browser-Use

Die App startet bei der ersten Aktion einen **eigenen** Chrome mit separatem Profil
(`--user-data-dir`, Port frei gewählt über `--remote-debugging-port=0`) und steuert ihn über das
Chrome DevTools Protocol. Dein normales Chrome-Profil wird nie verwendet. Standard ist *headless*;
in Einstellungen → Browser lässt sich ein sichtbares Fenster einschalten.

- **Panel (rechts → 🌐 Browser):** Adresse öffnen, Zurück, Neu laden, Scrollen; ein Klick in die
  Vorschau klickt an dieser Stelle in der Seite. Jede Aktion hat ein Zeitlimit von 60 s und lässt
  sich mit *Stopp* abbrechen. Das Log zeigt, ob du oder der Agent gehandelt hat.
- **Agent:** `browser_read` liefert den sichtbaren Text (max. 20 000 Zeichen) und nummerierte
  Bedienelemente; Klicken und Tippen beziehen sich auf diese Nummern. Seiteninhalt wird dem
  Modell ausdrücklich als nicht vertrauenswürdig markiert.
- Erlaubt sind nur `http://` und `https://` (kein `file:`, `chrome:`, `javascript:`).
- Beim Beenden der App wird Chrome geschlossen.

## Spracheingabe

🎤 im Composer startet die Aufnahme (Standard-Mikrofon, auch über PipeWire), ein zweiter Klick beendet sie.
Der erkannte Text wird ins Eingabefeld eingefügt und **nicht** automatisch gesendet. Engines
(Einstellungen → Sprache):

| Engine | Voraussetzung |
|---|---|
| Cloud | OpenAI-kompatibler Anbieter mit `/audio/transcriptions` (z. B. OpenAI `whisper-1`, Groq, lokale Server). OpenRouter bietet das nicht. |
| whisper.cpp | `whisper-cli` und ein ggml-Modell (z. B. `ggml-base.bin`) |
| faster-whisper | Python mit `pip install faster-whisper` (Modell wird beim ersten Mal geladen) |
| Eigener Befehl | beliebiges Programm, z. B. Blitztext: bekommt `{file}` (16-kHz-WAV) und `{lang}`, gibt Text auf stdout aus |

Ist eine lokale Engine nicht eingerichtet, zeigt die App einen Hinweis. Ein Ausweichen auf die Cloud
passiert nur, wenn es ausdrücklich aktiviert ist. Aufnahmen werden nicht gespeichert; für lokale
Engines entsteht kurzzeitig eine temporäre WAV-Datei.

## Export-Format

```json
{
  "schema_version": 2,
  "format": "ai-app",
  "kind": "project",
  "app_version": "0.1.0",
  "exported_at": 1734550000000,
  "project": { "name": "…", "path": "…", "created_at": 0, "updated_at": 0, "sessions": [ … ] },
  "session": null
}
```

Exporte mit `schema_version` 1 (Meilenstein 2) werden weiterhin gelesen.
Beim Import werden alle IDs neu vergeben, offene Dateiänderungen und Werkzeugaufrufe deaktiviert (ein Import löst nie Schreibzugriffe oder Befehle aus)
und ein Projektordner nur übernommen, wenn er auf diesem Rechner existiert. API-Keys sind nie Teil eines Exports.

## Fahrplan

1. **MVP-UI** ✅
2. **Persistenz & Dateien** ✅
3. **API & Agent-Loop** ✅
4. **Speech-to-Text** ✅
5. **Browser-Use** ✅
