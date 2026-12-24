# Written by scripts/install-files.mjs.
class Pave < Formula
  desc "Checks the accessibility of PDFs with PDF/UA and WCAG 2.2"
  homepage "https://pave.nxf.ai"
  version "0.3.0"
  license "MPL-2.0"

  on_macos do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.3.0/pave-v0.3.0-aarch64-apple-darwin.tar.gz"
      sha256 "c4543a9e0bbb94017b6b02d9901e1e7c822dadf23cc732a4e66a1c33beaf2fa1"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.3.0/pave-v0.3.0-x86_64-apple-darwin.tar.gz"
      sha256 "e9251182ebcb466df6fd3ae60cb7913612762d47a7ee361c55ec4b678bb200c3"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.3.0/pave-v0.3.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "d924f73a5a2a74835172100f054fa12c659182f352bb584c76f43b10cc2d1db9"
    end
    on_intel do
      url "https://github.com/nullptrerror/pave-core/releases/download/v0.3.0/pave-v0.3.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "05cacf06ceca1627e791d8d0b4d738022cf5d78aad98ae27d420dd0f482d98ae"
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
