#!/usr/bin/env python3
"""Adds a release to the two app sources: sidestore.json (the full app, with its widgets, also
right for AltStore) and livecontainer.json (the small one, as LiveContainer runs no extensions).

    ios/source.py <folder> v0.5.0-ios.5 "What changed"

The folder holds ytm-ios-full.ipa and ytm-ios-small.ipa exactly as they're uploaded to the GitHub
release with that tag. The version, size and permissions are read from them; commit both .json
files to main. Needs a Mac, for codesign.
"""
import datetime
import json
import os
import plistlib
import re
import subprocess
import sys
import tempfile
import zipfile

REPO = "ClairoFan34/ytm-ios"
RAW = f"https://raw.githubusercontent.com/{REPO}/main"
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
SHOTS = ["now-playing", "artist", "underscores", "search", "queue", "album"]
# File, the .ipa it lists, and what's said of that download.
SOURCES = [
    ("sidestore.json", "ytm-ios-full.ipa", "Includes the Home Screen and Lock Screen widgets."),
    ("livecontainer.json", "ytm-ios-small.ipa", "This download has no widgets."),
]


def read(ipa):
    """The app's Info.plist, and the permissions of the app and its extensions."""
    home = os.path.expanduser("~").encode() + b"/"
    entitlements, privacy, extensions = set(), {}, False
    with tempfile.TemporaryDirectory() as tmp, zipfile.ZipFile(ipa) as z:
        plists = sorted(
            (n for n in z.namelist() if re.fullmatch(r"Payload/[^/]+\.app/(PlugIns/[^/]+\.appex/)?Info\.plist", n)),
            key=len,
        )
        info = plistlib.loads(z.read(plists[0]))
        for name in plists:
            bundle = plistlib.loads(z.read(name))
            extensions |= "/PlugIns/" in name
            privacy.update({k: v for k, v in bundle.items() if re.fullmatch(r"NS.+UsageDescription", k)})
            binary = name[: -len("Info.plist")] + bundle["CFBundleExecutable"]
            if home in z.read(binary):
                sys.exit(f"{binary} still holds this computer's home folder path. Replace it before publishing.")
            signed = subprocess.run(
                ["codesign", "-d", "--entitlements", "-", "--xml", z.extract(binary, tmp)],
                capture_output=True, check=True,
            ).stdout
            if signed.strip():
                entitlements.update(plistlib.loads(signed))
    return info, {"entitlements": sorted(entitlements), "privacy": privacy}, extensions


def source(file, ipa, about, tag, notes):
    info, permissions, extensions = read(ipa)
    if extensions != (file == "sidestore.json"):
        sys.exit(f"{ipa} {'has' if extensions else 'lacks'} the widgets: the two files are mixed up.")
    version = info["CFBundleShortVersionString"]
    url = f"https://github.com/{REPO}/releases/download/{tag}/{os.path.basename(ipa)}"
    # No build number: SideStore would hold it against the one in the app, and the version
    # already differs from build to build (ios/BUILD).
    entry = {
        "version": version,
        "date": datetime.date.today().isoformat(),
        "localizedDescription": notes,
        "downloadURL": url,
        "size": os.path.getsize(ipa),
        "minOSVersion": info["MinimumOSVersion"],
    }
    path = os.path.join(ROOT, file)
    try:
        with open(path, encoding="utf-8") as f:
            versions = json.load(f)["apps"][0]["versions"]
    except FileNotFoundError:
        versions = []
    if any(v["version"] == version and v["downloadURL"] != url for v in versions):
        sys.exit(f"{version} is already listed. Raise the number in ios/BUILD and build again.")
    # Newest first: LiveContainer installs whatever is at the top.
    versions = [entry] + [v for v in versions if v["downloadURL"] != url]

    icon = f"{RAW}/ios/icon-1024.png"
    shots = [f"{RAW}/docs/ios/{name}.jpg" for name in SHOTS]
    subtitle = "An unofficial YouTube Music app for iPhone"
    return path, {
        "name": "ytm-ios",
        "identifier": f"io.github.clairofan34.ytm-ios.{file[:-len('.json')]}",
        "subtitle": subtitle,
        "iconURL": icon,
        "website": f"https://github.com/{REPO}",
        "apps": [{
            "name": "ytm-ios",
            "bundleIdentifier": info["CFBundleIdentifier"],
            "developerName": "ClairoFan34",
            "subtitle": subtitle,
            "localizedDescription": (
                "An unofficial YouTube Music app for iPhone, built from Aeri by grapedjuice and "
                "contributors (GPL-3.0). Not affiliated with Aeri, YouTube or Google.\n\n"
                "Synced lyrics, a queue with swipes, car mode, downloads and offline mode, and "
                f"playlist folders. {about}"
            ),
            "iconURL": icon,
            "screenshotURLs": shots,  # LiveContainer
            "screenshots": shots,  # SideStore, AltStore
            "appPermissions": permissions,
            "versions": versions,
        }],
        "news": [],
    }


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    folder, tag, notes = sys.argv[1:]
    # Both are made before either is written, so a refusal leaves them as they were.
    made = [source(file, os.path.join(folder, ipa), about, tag, notes) for file, ipa, about in SOURCES]
    for path, content in made:
        with open(path, "w", encoding="utf-8") as f:
            json.dump(content, f, indent=2, ensure_ascii=False)
            f.write("\n")
        entry = content["apps"][0]["versions"][0]
        print(f"{os.path.basename(path)} now offers {entry['version']} from {entry['downloadURL']}")


if __name__ == "__main__":
    main()
