"""Create Rabbit WinSparkle feeds from the exact files about to be published."""

import argparse
import base64
from datetime import datetime, timezone
from email.utils import format_datetime
import os
from pathlib import Path
import re
import subprocess
import tempfile
import xml.etree.ElementTree as ET

REPOSITORY = "https://github.com/kaitoulapin/weasel"
SPARKLE = "http://www.andymatuschak.org/xml-namespaces/sparkle"
PUBLIC_KEY_FILE = Path(__file__).with_name("eddsa-public-key.txt")
SPKI_PREFIX = bytes.fromhex("302a300506032b6570032100")
ET.register_namespace("sparkle", SPARKLE)


def sparkle(name):
    return f"{{{SPARKLE}}}{name}"


def versions(tag, artifact):
    match = re.fullmatch(r"((?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){3})\.([0-9a-f]{7,40})", artifact)
    if not match:
        raise ValueError(f"Invalid artifact version: {artifact}")
    version = match[1]
    if any(int(n) > 65535 for n in version.split(".")):
        raise ValueError("Build version exceeds Windows version range")
    base = version.rsplit(".", 1)[0]
    if tag != "latest" and not re.fullmatch(re.escape(base) + r"-rabbit\.[1-9]\d*", tag):
        raise ValueError("Release tag does not match artifact version")
    label = f"{version} Nightly" if tag == "latest" else tag
    return version, label


def expected_bundles(tag):
    variants = [("x64", "classic"), ("arm64", "classic")]
    if tag == "latest":
        variants.append(("x64", "independent-vello-gpu"))
    return [(arch, variant, flavor) for arch, variant in variants for flavor in ("origin", "ice")]


def stem(artifact, arch, variant, flavor):
    suffix = "" if variant == "classic" else f"-{variant}"
    return f"weasel-{arch}-{artifact}{suffix}-{flavor}"


def find_assets(tag, artifact, paths):
    expected = {
        f"{stem(artifact, *bundle)}-{suffix}"
        for bundle in expected_bundles(tag)
        for suffix in ("installer.exe", "portable.7z")
    }
    symbols = {
        f"{stem(artifact, arch, variant, 'origin').removesuffix('-origin')}-symbols.7z"
        for arch, variant, _ in expected_bundles(tag)
    }
    files = {}
    for path in paths:
        path = Path(path)
        if path.name in files or path.name not in expected | symbols:
            raise ValueError(f"Unexpected or duplicate asset: {path.name}")
        if not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"Missing or empty asset: {path.name}")
        files[path.name] = path
    if expected - files.keys():
        raise ValueError(f"Missing packages: {sorted(expected - files.keys())}")
    return files


class Signer:
    """Standard Ed25519 signatures over the exact Authenticode-signed bytes."""

    def __init__(self, openssl, key, scratch, expected_public):
        self.openssl = openssl
        self.key = key
        self.scratch = scratch
        self.public = scratch / "public.pem"
        self.run("pkey", "-in", key, "-pubout", "-out", self.public)
        public_der = self.run("pkey", "-pubin", "-in", self.public, "-outform", "DER")
        if public_der != SPKI_PREFIX + base64.b64decode(expected_public, validate=True):
            raise ValueError("CI signing key does not match the embedded Ed25519 public key")

    def run(self, *args):
        result = subprocess.run(
            [self.openssl, *map(str, args)], check=True, capture_output=True
        )
        return result.stdout

    def sign(self, path):
        signature = self.scratch / "signature.bin"
        self.run("pkeyutl", "-sign", "-rawin", "-inkey", self.key, "-in", path, "-out", signature)
        self.run(
            "pkeyutl", "-verify", "-rawin", "-pubin", "-inkey", self.public, "-in", path,
            "-sigfile", signature,
        )
        raw = signature.read_bytes()
        if len(raw) != 64:
            raise ValueError("Invalid Ed25519 signature length")
        return base64.b64encode(raw).decode("ascii")


def make_feed(tag, version, label, bundle, kind, path, signature, now):
    arch, variant, flavor = bundle
    name = f"appcast-{arch}-{variant}-{flavor}-{kind}.xml"
    feed_base = "releases/download/latest" if tag == "latest" else "releases/latest/download"
    release_url = f"{REPOSITORY}/releases/tag/{tag}"
    asset_url = f"{REPOSITORY}/releases/download/{tag}/{path.name}"
    rss = ET.Element("rss", {"version": "2.0"})
    channel = ET.SubElement(rss, "channel")
    ET.SubElement(channel, "title").text = f"Rabbit IME {arch} {variant} {flavor} {kind}"
    ET.SubElement(channel, "link").text = f"{REPOSITORY}/{feed_base}/{name}"
    ET.SubElement(channel, "description").text = "Rabbit IME update channel"
    item = ET.SubElement(channel, "item")
    ET.SubElement(item, "title").text = f"Rabbit IME {label}"
    ET.SubElement(item, "pubDate").text = format_datetime(now, usegmt=True)
    ET.SubElement(item, sparkle("version")).text = version
    ET.SubElement(item, sparkle("shortVersionString")).text = label
    ET.SubElement(item, sparkle("releaseNotesLink")).text = release_url
    ET.SubElement(item, sparkle("minimumSystemVersion")).text = (
        "10.0.26100" if arch == "arm64" else "10.0.18362"
    )
    if kind == "installer":
        if not signature:
            raise ValueError("Installer feed must have an Ed25519 signature")
        ET.SubElement(item, "enclosure", {
            "url": asset_url,
            "length": str(path.stat().st_size),
            "type": "application/octet-stream",
            sparkle("os"): f"windows-{arch}",
            sparkle("edSignature"): signature,
        })
    else:
        # Browser-only update: WinSparkle must never execute a portable archive
        # or convert it into an installed distribution.
        ET.SubElement(item, "link").text = asset_url
    ET.indent(rss, space="  ")
    return name, ET.tostring(rss, encoding="utf-8", xml_declaration=True) + b"\n"


def generate(tag, artifact, paths, output, signer, now=None):
    version, label = versions(tag, artifact)
    files = find_assets(tag, artifact, paths)
    now = now or datetime.now(timezone.utc)
    output.mkdir(parents=True, exist_ok=True)
    generated = []
    for bundle in expected_bundles(tag):
        prefix = stem(artifact, *bundle)
        for kind, suffix in (("installer", "installer.exe"), ("portable", "portable.7z")):
            path = files[f"{prefix}-{suffix}"]
            signature = signer.sign(path) if kind == "installer" else None
            name, body = make_feed(tag, version, label, bundle, kind, path, signature, now)
            target = output / name
            target.write_bytes(body)
            generated.append(target)
    return generated


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--artifact-version", required=True)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--openssl", default="openssl")
    parser.add_argument("assets", nargs="+", type=Path)
    args = parser.parse_args()
    private_key = os.environ.pop("RABBIT_UPDATE_ED25519_KEY", None)
    if not private_key:
        parser.error("RABBIT_UPDATE_ED25519_KEY is required")
    try:
        with tempfile.TemporaryDirectory(prefix="rabbit-appcast-") as tmp:
            scratch = Path(tmp)
            key = scratch / "private.pem"
            key.write_text(private_key, encoding="ascii")
            signer = Signer(args.openssl, key, scratch, PUBLIC_KEY_FILE.read_text().strip())
            for path in generate(args.tag, args.artifact_version, args.assets, args.output, signer):
                print(path)
    except subprocess.CalledProcessError as error:
        # Never print command input or the signing key.
        parser.exit(1, f"OpenSSL failed with exit status {error.returncode}\n")


if __name__ == "__main__":
    main()
