#!/usr/bin/env bash
set -euo pipefail

export HOME=/tmp/demo-home
export SHELL=/bin/bash
export XDG_CONFIG_HOME="$HOME/.config"
export XDG_STATE_HOME="$HOME/.local/state"
export COLORFGBG="15;0"
export TERM=xterm-256color

rm -rf "$HOME" /demo-repo /tmp/demo-pane-idx
mkdir -p "$HOME/.config/herdr" "$HOME/.local/state" /demo-repo
echo 0 > /tmp/demo-pane-idx

cat > "$HOME/.bashrc" <<'EOF'
# Clean non-root prompt for the demo recording
export PS1='\[\e[38;2;137;180;250m\]acme-api\[\e[0m\] \[\e[38;2;166;227;161m\]❯\[\e[0m\] '

if [ -f /tmp/demo-pane-idx ] && [ -z "${DEMO_PANE_INIT:-}" ]; then
  export DEMO_PANE_INIT=1
  idx=$(( $(cat /tmp/demo-pane-idx) + 1 ))
  echo "$idx" > /tmp/demo-pane-idx
  clear
  case "$idx" in
    1)
      printf '\n  \e[1;38;2;203;166;247m● 1 · editor\e[0m   \e[38;2;108;112;134msrc/main.rs\e[0m\n\n'
      printf '  \e[38;2;203;166;247mfn\e[0m \e[38;2;137;180;250mmain\e[0m() {\n'
      printf '      \e[38;2;137;220;235mlet\e[0m addr = \e[38;2;166;227;161m"127.0.0.1:8080"\e[0m;\n'
      printf '      println!(\e[38;2;166;227;161m"listening on {addr}"\e[0m);\n'
      printf '  }\n\n'
      ;;
    2)
      printf '\n  \e[1;38;2;148;226;213m● 2 · agent\e[0m    \e[38;2;108;112;134mcode review\e[0m\n\n'
      printf '  \e[38;2;166;227;161m✓\e[0m layout logic verified\n'
      printf '  \e[38;2;166;227;161m✓\e[0m zero unsafe blocks\n'
      printf '  \e[38;2;249;226;175m●\e[0m ready to ship\n\n'
      ;;
    3)
      printf '\n  \e[1;38;2;166;227;161m● 3 · tests\e[0m    \e[38;2;108;112;134mcargo test\e[0m\n\n'
      printf '  test layout ... \e[38;2;166;227;161mok\e[0m\n'
      printf '  test config ... \e[38;2;166;227;161mok\e[0m\n'
      printf '  test result: \e[38;2;166;227;161mok\e[0m. 32 passed\n\n'
      ;;
    4)
      printf '\n  \e[1;38;2;249;226;175m● 4 · server\e[0m   \e[38;2;108;112;134m127.0.0.1:8080\e[0m\n\n'
      printf '  \e[38;2;166;227;161m200\e[0m GET /healthz   0.4ms\n'
      printf '  \e[38;2;166;227;161m200\e[0m POST /verify   1.1ms\n\n'
      ;;
    *)
      printf '\n  \e[1;38;2;137;180;250m● %s · shell\e[0m\n\n' "$idx"
      ;;
  esac
fi
EOF
ln -sf "$HOME/.bashrc" "$HOME/.bash_profile"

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
