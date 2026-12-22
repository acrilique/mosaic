"""Writes what the app reads to learn of a release: for each system, where
its update is and the signature the app checks it against.

    manifest.py DIR TAG REPOSITORY NOTES [WITHOUT...] > latest.json

DIR has the updates with a `.sig` beside each. A system without one is an
error, unless it is named in WITHOUT (`macos`): the copies of the app on
it are then told of no release, and stay as they are.
"""

import json
import pathlib
import sys

# How the file of an update ends, the system it is for as the app names
# it, and how the app is to install it.
KINDS = [
    (".AppImage", "linux-x86_64", "appimage"),
    (".msi", "windows-x86_64", "wix"),
    ("_aarch64.app.tar.gz", "macos-aarch64", "app"),
    ("_x86_64.app.tar.gz", "macos-x86_64", "app"),
]


def manifest(directory, tag, repository, notes, without=()):
    kinds = [kind for kind in KINDS if kind[1].split("-")[0] not in without]
    platforms = {}
    for signature in sorted(pathlib.Path(directory).rglob("*.sig")):
        update = signature.name.removesuffix(".sig")
        for ending, platform, kind in kinds:
            if not update.endswith(ending):
                continue
            if platform in platforms:
                sys.exit(f"two updates for {platform}")
            platforms[platform] = {
                "url": f"https://github.com/{repository}/releases/download/{tag}/{update}",
                "signature": signature.read_text().strip(),
                "format": kind,
            }
    missing = [platform for _, platform, _ in kinds if platform not in platforms]
    if missing:
        sys.exit(f"no update for {', '.join(missing)}")
    return {"version": tag.removeprefix("v"), "notes": notes, "platforms": platforms}


if __name__ == "__main__":
    directory, tag, repository, notes, *without = sys.argv[1:]
    notes = pathlib.Path(notes).read_text()
    released = manifest(directory, tag, repository, notes, without)
    json.dump(released, sys.stdout, indent=2)
