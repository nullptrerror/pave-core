# Written by scripts/install-files.mjs.
class Pave < Formula
  desc "Checks the accessibility of PDFs with PDF/UA and WCAG 2.2"
  homepage "https://pave.nxf.ai"
  version "0.4.0"
  license "MPL-2.0"

  on_macos do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.4.0/pave-v0.4.0-aarch64-apple-darwin.tar.gz"
      sha256 "9211c7bdbdbe0b43aa551f1277381b832d9128c5688350b605015eb5ac1ef205"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.4.0/pave-v0.4.0-x86_64-apple-darwin.tar.gz"
      sha256 "c3e2780e2fc48af7fc15c109b15f2b7c68ea04533252c61cf4c42691747ad7b2"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.4.0/pave-v0.4.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "d307bce260178861fd833066c6f0f7f589289d1b15e53c09fbd9c399a81584e0"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.4.0/pave-v0.4.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "36d838e4b81f638cc1a0658620fb2627cf8ea13496b115c6755c1a13219791c5"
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
