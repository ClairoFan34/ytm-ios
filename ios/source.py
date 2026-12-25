#!/usr/bin/env python3
"""Adds a release to apps.json, the app source that LiveContainer, AltStore and SideStore read.

    ios/source.py ytm-ios-small.ipa v0.5.0-ios.3 "What changed"

Give it the file exactly as it's uploaded to the GitHub release with that tag, then commit
apps.json to main. The version, size and the rest are read from the file.
"""
import datetime
import json
import os
import plistlib
import sys
import zipfile

REPO = "ClairoFan34/ytm-ios"
RAW = f"https://raw.githubusercontent.com/{REPO}/main"
SOURCE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "apps.json")
SHOTS = ["now-playing", "artist", "underscores", "search", "queue", "album"]


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    ipa, tag, notes = sys.argv[1:]

    with zipfile.ZipFile(ipa) as z:
        names = z.namelist()
        app = next(n for n in names if n.count("/") == 2 and n.endswith(".app/Info.plist"))[:-len("Info.plist")]
        info = plistlib.loads(z.read(app + "Info.plist"))
        if any(n.startswith(app + "PlugIns/") for n in names):
            sys.exit("This one has app extensions, which LiveContainer can't run. List the small IPA.")
        home = os.path.expanduser("~").encode() + b"/"
        if home in z.read(app + info["CFBundleExecutable"]):
            sys.exit("The app still holds this computer's home folder path. Replace it before publishing.")

    version = info["CFBundleShortVersionString"]
    url = f"https://github.com/{REPO}/releases/download/{tag}/{os.path.basename(ipa)}"
    entry = {
        "version": version,
        "date": datetime.date.today().isoformat(),
        "localizedDescription": notes,
        "downloadURL": url,
        "size": os.path.getsize(ipa),
        "minOSVersion": info["MinimumOSVersion"],
    }

    try:
        with open(SOURCE, encoding="utf-8") as f:
            versions = json.load(f)["apps"][0]["versions"]
    except FileNotFoundError:
        versions = []
    if any(v["version"] == version and v["downloadURL"] != url for v in versions):
        sys.exit(f"{version} is already listed. Raise the number in ios/BUILD and build again.")
    # Newest first: LiveContainer installs whatever is at the top.
    versions = [entry] + [v for v in versions if v["downloadURL"] != url]

    icon = f"{RAW}/ios/icon-1024.png"
    shots = [f"{RAW}/docs/ios/{name}.jpg" for name in SHOTS]
    source = {
        "name": "ytm-ios",
        "identifier": "io.github.clairofan34.ytm-ios",
        "subtitle": "An unofficial YouTube Music app for iPhone",
        "iconURL": icon,
        "website": f"https://github.com/{REPO}",
        "apps": [{
            "name": "ytm-ios",
            "bundleIdentifier": info["CFBundleIdentifier"],
            "developerName": "ClairoFan34",
            "subtitle": "An unofficial YouTube Music app for iPhone",
            "localizedDescription": (
                "An unofficial YouTube Music app for iPhone, built from Aeri by grapedjuice and "
                "contributors (GPL-3.0). Not affiliated with Aeri, YouTube or Google.\n\n"
                "Synced lyrics, a queue with swipes, car mode, downloads and offline mode, and "
                "playlist folders. This download has no widgets."
            ),
            "iconURL": icon,
            "screenshotURLs": shots,  # LiveContainer
            "screenshots": shots,  # AltStore, SideStore
            "versions": versions,
            "appPermissions": {"entitlements": [], "privacy": {
                k: v for k, v in info.items() if k.endswith("UsageDescription")
            }},
        }],
        "news": [],
    }
    with open(SOURCE, "w", encoding="utf-8") as f:
        json.dump(source, f, indent=2, ensure_ascii=False)
        f.write("\n")
    print(f"apps.json now offers {version} from {url}")


if __name__ == "__main__":
    main()
