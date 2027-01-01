class LumosArcanum < Formula
  desc "Local MCP vault that collects secrets in chat without showing them to the model"
  homepage "https://github.com/yrakushin/lumos-arcanum"
  url "https://github.com/yrakushin/lumos-arcanum/releases/download/v0.2.0/lumos-arcanum-macos-arm64"
  version "0.2.0"
  sha256 "99d35140dc379bf0d2027bbfac51208d087753ec86054b289a94149297444f0b"
  license "LicenseRef-SUL-1.0"

  depends_on arch: :arm64
  depends_on :macos

  def install
    bin.install "lumos-arcanum-macos-arm64" => "lumos-arcanum"
  end

  def caveats
    <<~EOS
      Finish setup, then reload Claude, Cursor, or the other chat app:
        lumos-arcanum install
    EOS
  end

  test do
    assert_predicate bin/"lumos-arcanum", :exist?
  end
end
