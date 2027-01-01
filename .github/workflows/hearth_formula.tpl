class Hearth < Formula
  desc "Console-style launcher for Niello Handheld"
  homepage "https://github.com/Akinus21/Hearth"
  version "{{VERSION}}"
  url "{{URL}}"
  sha256 "{{SHA256}}"
  license "MIT"

  depends_on "gtk4"

  def install
    # Homebrew strips the tarball's single root directory
    # (hearth-v<version>/) when unpacking, so the payload
    # sits at the top of the build dir.
    bin.install "hearth" => "hearth"
    (share/"applications").install "share/applications/org.blueak.hearth.desktop"
    (share/"icons/hicolor/scalable/apps").install "share/icons/hicolor/scalable/apps/hearth.svg"
  end

  test do
    assert_predicate bin/"hearth", :exist?
    assert_predicate bin/"hearth", :executable?
  end
end
