//! Mitgelieferte Themes (als JSON ins Binary eingebettet).

use crate::Theme;

const PRESETS: &[(&str, &str)] = &[
    ("dark", include_str!("../presets/dark.json")),
    ("light", include_str!("../presets/light.json")),
    ("nord", include_str!("../presets/nord.json")),
    ("gruvbox", include_str!("../presets/gruvbox.json")),
];

/// Alle eingebauten Themes. Die JSON-Dateien werden per Unit-Test geprüft,
/// ein Fehler hier ist also ein Programmierfehler.
pub fn builtin_themes() -> Vec<Theme> {
    PRESETS
        .iter()
        .map(|(id, json)| {
            Theme::from_json(json)
                .unwrap_or_else(|e| panic!("Preset-Theme {id:?} ist ungültig: {e}"))
        })
        .collect()
}

pub fn is_builtin_id(id: &str) -> bool {
    PRESETS.iter().any(|(preset_id, _)| *preset_id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_presets_are_valid_and_ids_match() {
        let themes = builtin_themes();
        assert_eq!(themes.len(), PRESETS.len());
        for (theme, (id, _)) in themes.iter().zip(PRESETS) {
            assert_eq!(&theme.id, id, "Datei-ID und JSON-ID müssen übereinstimmen");
        }
    }
}
