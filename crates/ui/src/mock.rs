//! Mock-Daten für Meilenstein 1 (werden ab Meilenstein 2 durch echte,
//! gespeicherte Projekte und Sessions ersetzt).

use aiapp_core::{Message, Project, Role, Session};

/// Platzhalter-Modelle; ab Meilenstein 3 kommt die Liste von den APIs.
pub const MOCK_MODELS: &[&str] = &[
    "mock/standard-modell",
    "mock/schnelles-modell",
    "mock/vision-modell",
];

pub fn sample_projects() -> Vec<Project> {
    let mut app_project = Project::new("ai-app", std::env::current_dir().ok());
    app_project.sessions.push(welcome_session());
    app_project.sessions.push(Session::new("Theme-Ideen"));

    let mut joomla = Project::new("Joomla-Modul (Demo)", None);
    joomla.sessions.push(joomla_session());

    vec![app_project, joomla]
}

pub fn mock_reply(model: &str) -> String {
    format!(
        "*(Mock-Antwort)* Die echte API-Anbindung mit Streaming \
         (OpenRouter / OpenAI-kompatibel) folgt in **Meilenstein 3**.\n\n\
         Gewähltes Modell: `{model}`"
    )
}

fn welcome_session() -> Session {
    let mut s = Session::new("Willkommen");
    s.messages = vec![
        Message::new(Role::User, "Was kann die App in **Meilenstein 1** schon?"),
        Message::new(
            Role::Assistant,
            r#"# Meilenstein 1 – MVP-UI

Die Oberfläche ist komplett **nativ in Rust** (egui) gebaut. Aktuell funktionieren:

1. Das **3-Spalten-Layout** mit verstellbaren Seitenleisten
2. Das **Theme-System** – Presets *Dark*, *Light*, *Nord* und *Gruvbox*
3. Ein **Farbeditor** für eigene Themes (Speichern, Export, Import als JSON)
4. Getrennte Schriftgrößen für UI, Chat, Code und Terminal
5. Ein echter, lesender **Dateibaum** rechts (beachtet `.gitignore`)

> Hinweis: Chat-Antworten sind in diesem Meilenstein noch Mock-Daten.

Aufgaben für später:

- [x] Theme-JSON mit `schema_version`
- [ ] Persistenz & sichere API-Keys
- [ ] Streaming über OpenRouter

Ein Rust-Beispiel mit Syntax-Highlighting in den Farben des Themes:

```rust
use aiapp_theme::Theme;

/// Lädt ein Theme und meldet ungültige Farben.
fn load(json: &str) -> Result<Theme, String> {
    let theme = Theme::from_json(json).map_err(|e| e.to_string())?;
    println!("Theme geladen: {} ({} Farben)", theme.name, 27);
    Ok(theme)
}
```

---

Und so wird später eine ~~manuelle~~ automatische Diff-Vorschau aussehen:

```diff
@@ -1,4 +1,4 @@
 fn main() {
-    println!("Hallo Welt");
+    println!("Hallo ai-app");
 }
```
"#,
        ),
        Message::new(
            Role::Tool,
            "$ cargo check --workspace\n    Checking aiapp-theme v0.1.0\n    Checking aiapp-ui v0.1.0\nwarning: (Beispiel) unbenutzte Variable `x`\n    Finished `dev` profile in 2.41s",
        ),
        Message::new(
            Role::Assistant,
            "Der Build ist durchgelaufen. Terminal-Ausgaben wie oben nutzen die **Terminal-Schriftgröße**, Code-Blöcke die **Code-Schriftgröße** – beides ist unter *Einstellungen* getrennt einstellbar.",
        ),
    ];
    s
}

fn joomla_session() -> Session {
    let mut s = Session::new("Modul-Dispatcher");
    s.messages = vec![
        Message::new(
            Role::User,
            "Zeig mir das Grundgerüst eines Joomla-5-Modul-Dispatchers.",
        ),
        Message::new(
            Role::Assistant,
            r#"Hier ein minimaler Dispatcher mit Namespace (Joomla 5):

```php
<?php

namespace Joomlaplates\Module\Demo\Site\Dispatcher;

\defined('_JEXEC') or die;

use Joomla\CMS\Dispatcher\AbstractModuleDispatcher;
use Joomla\CMS\Helper\HelperFactoryAwareInterface;
use Joomla\CMS\Helper\HelperFactoryAwareTrait;

class Dispatcher extends AbstractModuleDispatcher implements HelperFactoryAwareInterface
{
    use HelperFactoryAwareTrait;

    protected function getLayoutData(): array
    {
        $data = parent::getLayoutData();
        $data['items'] = $this->getHelperFactory()
            ->getHelper('DemoHelper')
            ->getItems($data['params'], $this->getApplication());

        return $data;
    }
}
```

Diesem Projekt ist noch **kein Ordner** zugeordnet – wähle rechts unter *Dateien* einen aus."#,
        ),
    ];
    s
}
