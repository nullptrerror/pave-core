# Written by scripts/install-files.mjs.
class Pave < Formula
  desc "Checks the accessibility of PDFs with PDF/UA and WCAG 2.2"
  homepage "https://pave.nxf.ai"
  version "0.3.1"
  license "MPL-2.0"

  on_macos do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.3.1/pave-v0.3.1-aarch64-apple-darwin.tar.gz"
      sha256 "bfd6a6b09bdcc763a357732fb677e43f76d62879eaad9eb8cf686d7d92127fc8"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.3.1/pave-v0.3.1-x86_64-apple-darwin.tar.gz"
      sha256 "ed00b309c3070996c6cf94c3d835abb79e0e3f2fae6a0cedfdb264880d715212"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.3.1/pave-v0.3.1-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "8e2b2444bd6c82a9753031325632dd6c5ee29afcf937b2860a9eb168d0c0ddb8"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.3.1/pave-v0.3.1-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "b8dea17943b592bf8c46885f18566008c3ce7b98592f97a57a8b3310dcad0ba7"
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
