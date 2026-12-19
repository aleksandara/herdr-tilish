#!/usr/bin/env bash
set -euo pipefail

export HOME=/tmp/demo-home
export XDG_CONFIG_HOME="$HOME/.config"
export XDG_STATE_HOME="$HOME/.local/state"
export COLORFGBG="15;0"
export TERM=xterm-256color

rm -rf "$HOME" /demo-repo
mkdir -p "$HOME/.config/herdr" "$HOME/.local/state" /demo-repo

cat > "$HOME/.config/herdr/config.toml" <<'EOF'
[theme]
name = "catppuccin"

[[keys.command]]
key = "alt+enter"
type = "plugin_action"
command = "herdr-tilish.new-pane"
description = "tilish: new pane"

[[keys.command]]
key = "alt+v"
type = "plugin_action"
command = "herdr-tilish.main-vertical"
description = "tilish: main-vertical"

[[keys.command]]
key = "alt+s"
type = "plugin_action"
command = "herdr-tilish.main-horizontal"
description = "tilish: main-horizontal"

[[keys.command]]
key = "alt+shift+v"
type = "plugin_action"
command = "herdr-tilish.even-horizontal"
description = "tilish: even-horizontal"

[[keys.command]]
key = "alt+shift+s"
type = "plugin_action"
command = "herdr-tilish.even-vertical"
description = "tilish: even-vertical"

[[keys.command]]
key = "alt+t"
type = "plugin_action"
command = "herdr-tilish.tiled"
description = "tilish: tiled"

[[keys.command]]
key = "alt+r"
type = "plugin_action"
command = "herdr-tilish.refresh"
description = "tilish: refresh layout"
EOF

cat > /demo-repo/README.md <<'EOF'
# acme-api
Lightweight authentication service.
EOF

# Link herdr-tilish and launch an isolated Herdr server session.
cd /demo-repo
herdr --session demo plugin link /demo-plugin
herdr --session demo server >/tmp/herdr-server.log 2>&1 &
SERVER_PID=$!
trap 'herdr --session demo server stop >/dev/null 2>&1 || true; kill "$SERVER_PID" 2>/dev/null || true' EXIT
sleep 1.2
herdr --session demo server reload-config >/dev/null 2>&1 || true

# Drive real herdr-tilish actions once VHS attaches and dismisses the welcome modal.
(
  sleep 6.0
  # Open 3 more panes (auto-tiled main-vertical)
  herdr --session demo plugin action invoke herdr-tilish.new-pane >/dev/null 2>&1 || true
  sleep 1.5
  herdr --session demo plugin action invoke herdr-tilish.new-pane >/dev/null 2>&1 || true
  sleep 1.5
  herdr --session demo plugin action invoke herdr-tilish.new-pane >/dev/null 2>&1 || true
  sleep 1.8
  # Cycle through every tilish layout live
  herdr --session demo plugin action invoke herdr-tilish.main-horizontal >/dev/null 2>&1 || true
  sleep 1.8
  herdr --session demo plugin action invoke herdr-tilish.tiled >/dev/null 2>&1 || true
  sleep 1.8
  herdr --session demo plugin action invoke herdr-tilish.even-horizontal >/dev/null 2>&1 || true
  sleep 1.8
  herdr --session demo plugin action invoke herdr-tilish.even-vertical >/dev/null 2>&1 || true
  sleep 1.8
  herdr --session demo plugin action invoke herdr-tilish.main-vertical >/dev/null 2>&1 || true
) &
DRIVER_PID=$!

mkdir -p /out
vhs /demo/demo.tape
wait "$DRIVER_PID" || true
ls -lh /out/demo.gif
