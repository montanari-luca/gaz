#!/usr/bin/env python3
"""Reads Gaz's update feed for scripts/gaz/release.

  feed.py newest-version <feed>                                     print the version people see of the highest build
  feed.py check <feed> <version> <build> <download folder> <files>  fail unless the feed is signed and offers that build
  feed.py manifest <version> <mac download> <windows download>      print gaz.json
"""
import json
import os
import sys
import xml.etree.ElementTree as ET

SPARKLE = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"


def fail(message):
    sys.exit(f"feed: {message}")


def items(path):
    found = {}
    for item in ET.parse(path).getroot().iter("item"):
        build = item.findtext(f"{SPARKLE}version")
        if build is None or not build.isdigit() or int(build) in found:
            fail(f"{path} has an item without its own build number")
        found[int(build)] = item
    return found


def newest_version(path):
    found = items(path)
    print(found[max(found)].findtext(f"{SPARKLE}shortVersionString") if found else "")


def check(path, version, build, downloads, files):
    found = items(path)
    if not found or max(found) != int(build):
        fail(f"{path} doesn't offer build {build} as the newest")
    item = found[int(build)]
    if item.findtext(f"{SPARKLE}shortVersionString") != version:
        fail(f"build {build} isn't called {version}")
    with open(path, encoding="utf-8") as handle:
        if "sparkle-signatures:" not in handle.read():
            fail(f"{path} isn't signed")
    enclosures = [item.find("enclosure"), *item.iterfind(f"{SPARKLE}deltas/enclosure")]
    for enclosure in enclosures:
        if enclosure is None:
            fail(f"build {build} has no download")
        folder, _, name = enclosure.get("url", "").rpartition("/")
        local = os.path.join(files, name)
        if folder != downloads or not name or not os.path.isfile(local):
            fail(f"{enclosure.get('url')} isn't one of this release's files")
        if enclosure.get("length") != str(os.path.getsize(local)):
            fail(f"{name} isn't as long as the feed says")
        if not enclosure.get(f"{SPARKLE}edSignature"):
            fail(f"{name} isn't signed")
    if enclosures[0].get("url") != f"{downloads}/Gaz-{version}.zip":
        fail(f"build {build} downloads {enclosures[0].get('url')}")


def manifest(version, mac, windows):
    print(json.dumps({"latest": version, "windows": windows, "macos": mac, "linux": ""}, indent=2))


COMMANDS = {"newest-version": (newest_version, 1), "check": (check, 5), "manifest": (manifest, 3)}

if __name__ == "__main__":
    command, count = COMMANDS.get(sys.argv[1] if len(sys.argv) > 1 else "", (None, 0))
    if command is None or len(sys.argv) != count + 2:
        sys.exit(__doc__)
    command(*sys.argv[2:])
