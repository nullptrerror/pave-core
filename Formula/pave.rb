# Written by scripts/install-files.mjs.
class Pave < Formula
  desc "Checks the accessibility of PDFs with PDF/UA and WCAG 2.2"
  homepage "https://pave.nxf.ai"
  version "0.4.1"
  license "MPL-2.0"

  on_macos do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.4.1/pave-v0.4.1-aarch64-apple-darwin.tar.gz"
      sha256 "977f47cffe8f1050b1b9953ff675ece44f10dc518d0368d2d4e261b156525b64"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.4.1/pave-v0.4.1-x86_64-apple-darwin.tar.gz"
      sha256 "0079e6c3a4f3f6520e46110e5107b709efbf22a73057140d36551529bf8d63d2"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.4.1/pave-v0.4.1-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "b0586fca433bd5b79f7ccac2a29ed1fa5e16b99261b661bf1e39c8547f7fa2c3"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.4.1/pave-v0.4.1-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "ebed5019b393a3514ec824830a4db4d2a9843f0473c35aeb450022316813f594"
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
