# herdr-tilish

[![CI](https://github.com/aleksandara/herdr-tilish/actions/workflows/ci.yml/badge.svg)](https://github.com/aleksandara/herdr-tilish/actions/workflows/ci.yml)

i3 / `tmux-tilish` style automatic tiling and layout switching for [Herdr](https://herdr.dev), written in Rust.

## Features

- **Auto-tiling** on `pane.created`, `pane.closed`, and `pane.exited` (defaults to `main-vertical`).
- **In-place live reshaping** via `layout.export` + `pane.move` — shells, running coding agents, and scrollback are preserved.
- **All 5 `tmux-tilish` layouts**: `main-vertical`, `main-horizontal`, `even-horizontal`, `even-vertical`, `tiled`, plus `cycle` and `refresh`.
- **`new-pane` action** (`alt+enter`) that creates a new pane and immediately tiles the tab.
- **Skip list** (`skip_commands`) so utility/sidebar panes are left untouched.

## Build & Install (local link)

Requires Rust 1.89+ (Linux or macOS).

```sh
git clone https://github.com/aleksandara/herdr-tilish.git
cd herdr-tilish
cargo build --release
herdr plugin link .
```

## Keybindings (`~/.config/herdr/config.toml`)

Herdr plugins do not register global keybindings themselves; add these to `~/.config/herdr/config.toml` and run `herdr server reload-config`:

```toml
[keys]
focus_pane_left = ["prefix+h", "alt+h", "alt+left"]
focus_pane_down = ["prefix+j", "alt+j", "alt+down"]
focus_pane_up = ["prefix+k", "alt+k", "alt+up"]
focus_pane_right = ["prefix+l", "alt+l", "alt+right"]
close_pane = ["prefix+x", "alt+shift+q"]
zoom = ["prefix+z", "alt+z"]
switch_tab = ["prefix+1..9", "alt+1..9"]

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

[[keys.command]]
key = "prefix+space"
type = "plugin_action"
command = "herdr-tilish.cycle"
description = "tilish: cycle layout"
```

## Plugin Configuration

Optional config file at `$(herdr plugin config-dir herdr-tilish)/config.toml`:

```toml
default_layout = "main-vertical"
main_ratio = 0.5
auto_tile = true
skip_commands = []
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Licensed under the [MIT License](LICENSE).
