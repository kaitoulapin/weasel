from datetime import datetime, timezone
import base64
import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET

SPEC = importlib.util.spec_from_file_location("appcast", Path(__file__).with_name("generate-appcast.py"))
appcast = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(appcast)
OPENSSL = os.getenv("OPENSSL", "openssl")
ARTIFACT = "0.18.0.372.91e5be06"


class AppcastTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.key = self.root / "key.pem"
        subprocess.run([OPENSSL, "genpkey", "-algorithm", "ED25519", "-out", self.key], check=True)
        public = subprocess.check_output([OPENSSL, "pkey", "-in", self.key, "-pubout", "-outform", "DER"])
        self.public = base64.b64encode(public[len(appcast.SPKI_PREFIX):]).decode()
        self.signer = appcast.Signer(OPENSSL, self.key, self.root, self.public)

    def packages(self, tag):
        directory = self.root / "packages"
        directory.mkdir(exist_ok=True)
        paths = []
        for bundle in appcast.expected_bundles(tag):
            for suffix in ("installer.exe", "portable.7z"):
                path = directory / f"{appcast.stem(ARTIFACT, *bundle)}-{suffix}"
                path.write_bytes(path.name.encode())
                paths.append(path)
        return paths

    def verify_installer(self, enclosure, path):
        signature = self.root / "verify.sig"
        signature.write_bytes(base64.b64decode(enclosure.attrib[appcast.sparkle("edSignature")]))
        command = [OPENSSL, "pkeyutl", "-verify", "-rawin", "-pubin", "-inkey",
                   self.signer.public, "-in", path, "-sigfile", signature]
        self.assertEqual(subprocess.run(command, capture_output=True).returncode, 0)
        original = path.read_bytes()
        path.write_bytes(original + b"tampered")
        self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
        path.write_bytes(original)

    def verify_channel(self, tag):
        files = self.packages(tag)
        output = self.root / "feeds"
        now = datetime(2026, 12, 28, tzinfo=timezone.utc)
        feeds = appcast.generate(tag, ARTIFACT, files, output, self.signer, now)
        self.assertEqual(len(feeds), 12 if tag == "latest" else 8)
        expected = set()
        for arch, variant, flavor in appcast.expected_bundles(tag):
            for kind, suffix in (("installer", "installer.exe"), ("portable", "portable.7z")):
                name = f"appcast-{arch}-{variant}-{flavor}-{kind}.xml"
                expected.add(name)
                root = ET.parse(output / name).getroot()
                item = root.find("channel/item")
                self.assertEqual(item.findtext(appcast.sparkle("version")), "0.18.0.372")
                self.assertEqual(item.findtext(appcast.sparkle("shortVersionString")), "0.18.0.372 Nightly" if tag == "latest" else tag)
                self.assertEqual(item.findtext(appcast.sparkle("minimumSystemVersion")), "10.0.26100" if arch == "arm64" else "10.0.18362")
                asset = f"{appcast.stem(ARTIFACT, arch, variant, flavor)}-{suffix}"
                url = f"{appcast.REPOSITORY}/releases/download/{tag}/{asset}"
                enclosure = item.find("enclosure")
                if kind == "installer":
                    self.assertEqual(enclosure.attrib["url"], url)
                    path = next(f for f in files if f.name == asset)
                    self.assertEqual(enclosure.attrib["length"], str(path.stat().st_size))
                    self.assertEqual(enclosure.attrib[appcast.sparkle("os")], f"windows-{arch}")
                    self.verify_installer(enclosure, path)
                else:
                    self.assertIsNone(enclosure)
                    self.assertEqual(item.findtext("link"), url)
        self.assertEqual({f.name for f in feeds}, expected)

    def test_stable(self):
        self.verify_channel("0.18.0-rabbit.7")

    def test_nightly(self):
        self.verify_channel("latest")

    def test_rejects_missing_duplicate_cross_channel_and_wrong_key(self):
        paths = self.packages("latest")
        with self.assertRaises(ValueError):
            appcast.find_assets("latest", ARTIFACT, paths[:-1])
        with self.assertRaises(ValueError):
            appcast.find_assets("latest", ARTIFACT, paths + paths[:1])
        with self.assertRaises(ValueError):
            appcast.find_assets("0.18.0-rabbit.7", ARTIFACT, paths)
        with self.assertRaises(ValueError):
            appcast.versions("0.19.0-rabbit.7", ARTIFACT)
        with self.assertRaises(ValueError):
            appcast.versions("latest", "0.18.0.65536.abcdef0")
        with self.assertRaises(ValueError):
            appcast.Signer(OPENSSL, self.key, self.root, base64.b64encode(bytes(32)).decode())


if __name__ == "__main__":
    unittest.main()
