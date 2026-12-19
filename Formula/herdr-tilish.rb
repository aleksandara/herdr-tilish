# Placeholder until the first tagged release (e.g. v0.1.0) is published.
# .github/workflows/release.yml generates the updated formula with real SHA256s
# and attaches it to each GitHub Release.
class HerdrTilish < Formula
  desc "i3 / tmux-tilish style automatic tiling and layout switching for Herdr"
  homepage "https://github.com/aleksandara/herdr-tilish"
  version "0.1.0"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/aleksandara/herdr-tilish/releases/download/v0.1.0/herdr-tilish-0.1.0-aarch64-apple-darwin.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    else
      url "https://github.com/aleksandara/herdr-tilish/releases/download/v0.1.0/herdr-tilish-0.1.0-x86_64-apple-darwin.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "https://github.com/aleksandara/herdr-tilish/releases/download/v0.1.0/herdr-tilish-0.1.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    else
      url "https://github.com/aleksandara/herdr-tilish/releases/download/v0.1.0/herdr-tilish-0.1.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "0000000000000000000000000000000000000000000000000000000000000000"
    end
  end

  def install
    bin.install "herdr-tilish"
    pkgshare.install "LICENSE", "README.md"

    manifest = File.read("herdr-plugin.toml")
    manifest = manifest.sub(/\n\[\[build\]\]\ncommand = \[.*\]\n/, "\n")
    manifest = manifest.gsub("./target/release/herdr-tilish", "#{opt_bin}/herdr-tilish")
    manifest = manifest.gsub("./herdr-tilish", "#{opt_bin}/herdr-tilish")
    (pkgshare/"herdr-plugin.toml").write(manifest)
  end

  def caveats
    <<~EOS
      Link the plugin into Herdr:
        herdr plugin link "#{opt_pkgshare}"

      If upgrading from a previous version, reload Herdr plugins/config as needed.
      See #{opt_pkgshare}/README.md for recommended keybindings.
    EOS
  end

  test do
    assert_path_exists pkgshare/"herdr-plugin.toml"
    assert_match version.to_s, File.read(pkgshare/"herdr-plugin.toml")
  end
end
