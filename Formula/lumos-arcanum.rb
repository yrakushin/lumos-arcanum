class LumosArcanum < Formula
  desc "Local MCP vault that collects secrets in chat without showing them to the model"
  homepage "https://github.com/yrakushin/lumos-arcanum"
  url "https://github.com/yrakushin/lumos-arcanum/releases/download/v0.1.0/lumos-arcanum-macos-arm64"
  version "0.1.0"
  sha256 "1669546d3a96d5cdeaad76dec30fdc44a7c07653de8543b8e211efa9a61f26d5"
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
