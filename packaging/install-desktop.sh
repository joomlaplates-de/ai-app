#!/usr/bin/env bash
# Installiert ai-app für den aktuellen Nutzer:
#   - Binary nach ~/.cargo/bin (cargo install)
#   - Icon nach ~/.local/share/icons/hicolor/
#   - Startmenü-Eintrag nach ~/.local/share/applications/ai-app.desktop
# Erneut ausführen, um nach Code-Änderungen zu aktualisieren.
# Entfernen: packaging/install-desktop.sh --uninstall
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APPS="$DATA/applications"
ICONS="$DATA/icons/hicolor"
BIN="${CARGO_HOME:-$HOME/.cargo}/bin/ai-app"

refresh() {
    gtk-update-icon-cache -q -t "$ICONS" 2>/dev/null || true
    update-desktop-database -q "$APPS" 2>/dev/null || true
    if command -v kbuildsycoca6 >/dev/null; then kbuildsycoca6 --noincremental >/dev/null 2>&1 || true; fi
}

if [[ "${1:-}" == "--uninstall" ]]; then
    rm -f "$APPS/ai-app.desktop" "$ICONS/scalable/apps/ai-app.svg"
    cargo uninstall aiapp-ui 2>/dev/null || true
    refresh
    echo "ai-app entfernt (Einstellungen und Daten in ~/.config/ai-app und ~/.local/share/ai-app bleiben erhalten)."
    exit 0
fi

command -v cargo >/dev/null || { echo "cargo nicht gefunden – PATH um ~/.cargo/bin ergänzen" >&2; exit 1; }

echo "Baue und installiere ai-app (Release) …"
cargo install --locked --path "$ROOT/crates/ui"

mkdir -p "$APPS" "$ICONS/scalable/apps"
install -m 644 "$ROOT/packaging/ai-app.svg" "$ICONS/scalable/apps/ai-app.svg"

sed "s|@BIN@|$BIN|" "$ROOT/packaging/ai-app.desktop.in" > "$APPS/ai-app.desktop"
chmod 644 "$APPS/ai-app.desktop"
refresh
echo "Fertig: Startmenü → „ai-app“ (Rechtsklick → Zu Favoriten hinzufügen)."
