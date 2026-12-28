# Written by scripts/install-files.mjs.
class Pave < Formula
  desc "Checks the accessibility of PDFs with PDF/UA and WCAG 2.2"
  homepage "https://pave.nxf.ai"
  version "0.5.0"
  license "MPL-2.0"

  on_macos do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.5.0/pave-v0.5.0-aarch64-apple-darwin.tar.gz"
      sha256 "dd4f8f20c55763b19ed6a3cb8fa119365b54767bb5fc8e2513223ae69dd07765"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.5.0/pave-v0.5.0-x86_64-apple-darwin.tar.gz"
      sha256 "ad4e1a8bf4f3e66a3ca95cfdd2fe4b02d033f319d2ee9491867f088c798b92a7"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.5.0/pave-v0.5.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "a4a05fc7d973ae5c36fdb76ea0da5802b443f82ccc1e050d1de4b88b2793a79a"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.5.0/pave-v0.5.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "a14a3256ed28af3226451c2bde4ba2eca5424a630a097ecab1b7e89464e1f153"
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
