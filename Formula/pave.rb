# Written by scripts/install-files.mjs.
class Pave < Formula
  desc "Checks the accessibility of PDFs with PDF/UA and WCAG 2.2"
  homepage "https://pave.nxf.ai"
  version "0.2.1"
  license "MPL-2.0"

  on_macos do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.2.1/pave-v0.2.1-aarch64-apple-darwin.tar.gz"
      sha256 "0ae709f92971bc20188ec7ebf2c0b38d539da611bd4186aa2369e3cceb1b56a0"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.2.1/pave-v0.2.1-x86_64-apple-darwin.tar.gz"
      sha256 "573a768f0aff65a095bb57959afa162ccbb20a576a07a710075f36ccf9b109d6"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.2.1/pave-v0.2.1-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "7299cf877e1a4e5e04934c4a78bc3eb8559e04b8391a6755ebb7ebcde8b2052e"
    end
  end

  def install
    bin.install "pave"
    prefix.install "THIRD-PARTY-LICENSES.txt"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/pave --version")
  end
end
