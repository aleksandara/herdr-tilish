# herdr-tilish

[![CI](https://github.com/aleksandara/herdr-tilish/actions/workflows/ci.yml/badge.svg)](https://github.com/aleksandara/herdr-tilish/actions/workflows/ci.yml)

i3 / `tmux-tilish` style automatic tiling and layout switching for [Herdr](https://herdr.dev), written in Rust.

![herdr-tilish demo](assets/demo.gif)

## Features

- **Auto-tiling** on `pane.created`, `pane.closed`, and `pane.exited` (defaults to `main-vertical`).
- **In-place live reshaping** via `layout.export` + `pane.move` — shells, running coding agents, and scrollback are preserved.
- **Staging-tab safety & recovery** during rapid burst events and move failures.
- **MRU focus restoration** when closing the active pane (tracked via `pane.focused`).
- **All 5 `tmux-tilish` layouts**: `main-vertical`, `main-horizontal`, `even-horizontal`, `even-vertical`, `tiled`, plus `cycle`, `refresh`, `toggle-auto`, `swap-prev`, and `swap-next`.
- **`new-pane` action** (`alt+enter`) that creates a new pane and immediately tiles the tab.
- **Skip list** (`skip_commands`) so tabs containing utility/sidebar panes are left untouched.

Requires Herdr **0.8.0+** (Linux, macOS, or Windows).

## Install

### Herdr Plugin Manager (recommended)

Once the repo is public, install directly through Herdr (requires Rust 1.89+ to build locally):

```sh
herdr plugin install aleksandara/herdr-tilish
```

Update later with:

```sh
herdr plugin update herdr-tilish
```

### Homebrew (prebuilt, no Rust required)

```sh
brew tap aleksandara/tap
brew install herdr-tilish
herdr plugin link "$(brew --prefix)/share/herdr-tilish"
```

### Prebuilt Release Archive (verify SHA256)

Download the archive for your platform along with `SHA256SUMS` from the [Releases](https://github.com/aleksandara/herdr-tilish/releases) page, then verify the checksum before extracting:

```sh
# macOS
shasum -a 256 -c SHA256SUMS --ignore-missing

# Linux
sha256sum -c SHA256SUMS --ignore-missing

# Optional: verify GitHub build provenance attestation (requires gh CLI)
gh attestation verify herdr-tilish-<version>-<target>.tar.gz --repo aleksandara/herdr-tilish
```

Extract the archive and link the folder into Herdr:

```sh
tar -xzf herdr-tilish-<version>-<target>.tar.gz
herdr plugin link ./herdr-tilish-<version>-<target>
```

### Build & Install from Source (local link)

Requires Rust 1.89+ (Linux, macOS, or Windows).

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
default_layout = "main-vertical" # main-vertical | main-horizontal | even-horizontal | even-vertical | tiled
main_ratio = 0.5                 # clamped to 0.15..=0.85
auto_tile = true
skip_commands = []               # case-insensitive substrings; skips the whole tab if any pane matches
```

## Security

See [SECURITY.md](SECURITY.md) for reporting vulnerabilities privately.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Licensed under the [MIT License](LICENSE).
