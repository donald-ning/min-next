#!/usr/bin/env python3
"""Assemble a macOS .app bundle for min-next-app with its CEF helpers.

macOS CEF requires this layout (see cef-rs `bundle-cef-app`):

    <name>.app/Contents/MacOS/<name>
    <name>.app/Contents/Frameworks/Chromium Embedded Framework.framework
    <name>.app/Contents/Frameworks/<name> Helper*.app/Contents/MacOS/<name> Helper*

The framework is a relative symlink into the CEF distribution and the executable
is hardlinked to the cargo output, so rebuilds only need this script to run again.

The main app also gets `assets/icons/AppAssets.xcassets` compiled into
`Contents/Resources/Assets.car` (light and dark icon renditions) and the matching
`CFBundleIconName`, so the Dock and Finder follow the system appearance.

Usage:
    scripts/bundle-macos-app.py [--binary PATH] [--cef-dir DIR] [--output DIR]

Defaults:
    --binary   target/debug/min-next-app
    --cef-dir  $CEF_PATH, else ~/.local/share/cef
    --output   target/bundle
"""

import argparse
import json
import os
import pathlib
import plistlib
import shutil
import subprocess
import sys

BUNDLE_ID = "dev.min-next.app"
DISPLAY_NAME = "Min Next"
VERSION = "0.1.0"
FRAMEWORK = "Chromium Embedded Framework.framework"
HELPERS = ["Helper (GPU)", "Helper (Renderer)", "Helper (Plugin)", "Helper (Alerts)", "Helper"]
ICONS = pathlib.Path(__file__).resolve().parent.parent / "assets" / "icons"
ASSET_CATALOG = ICONS / "AppAssets.xcassets"
ACTOOL = "/usr/bin/actool"
# What AppAssets.xcassets must contribute, checked with `assetutil`: AppIcon holds
# the classic ten slots that Finder and Get Info use; the MinNextIcon* image
# sets hold the light and dark Dock renditions (one size slot per imageset).
ICON_IMAGE_SETS = {"AppIcon": 10, "MinNextIcon": 4, "MinNextIcon128": 4, "MinNextIcon16": 4}


def _renditions(catalog: pathlib.Path) -> list:
    info = subprocess.run(["assetutil", "--info", str(catalog)], capture_output=True, text=True)
    try:
        return [entry for entry in json.loads(info.stdout) if isinstance(entry, dict)]
    except json.JSONDecodeError:
        return []


def count_renditions(catalog: pathlib.Path, name: str) -> int:
    return sum(1 for entry in _renditions(catalog) if entry.get("Name") == name)


def list_renditions(catalog: pathlib.Path) -> list:
    names = set()
    for entry in _renditions(catalog):
        if not entry.get("Name"):
            continue
        appearance = "dark" if "Dark" in str(entry.get("Appearance")) else "light"
        names.add("%s@%sx/%s" % (entry["Name"], entry.get("Scale"), appearance))
    return sorted(names)


def compile_asset_catalog(resources: pathlib.Path) -> None:
    """Compile AppAssets.xcassets into Contents/Resources.

    actool exits 0 even when it could not assign some content (a dark slot next to
    another size in the same imageset, a stray PNG): it reports "unassigned
    children" as a warning and omits those renditions. Before this check a
    misdeclared catalog silently produced an app with no icon at all, so a
    warning, a missing Assets.car or missing light/dark renditions all fail.
    """
    catalog = resources / "Assets.car"
    catalog.unlink(missing_ok=True)
    result = subprocess.run(
        [
            ACTOOL,
            "--compile",
            str(resources),
            "--platform",
            "macosx",
            "--minimum-deployment-target",
            "11.0",
            "--app-icon",
            "AppIcon",
            "--errors",
            "--warnings",
            # actool is only runnable with this flag, even when nothing else is produced.
            "--output-partial-info-plist",
            str(resources / "partial.plist"),
            str(ASSET_CATALOG),
        ],
        capture_output=True,
        text=True,
    )
    output = result.stdout + result.stderr
    (resources / "partial.plist").unlink(missing_ok=True)
    if result.returncode != 0 or "unassigned" in output:
        raise RuntimeError("actool failed for %s:\n%s" % (ASSET_CATALOG, output))
    if not catalog.is_file():
        raise RuntimeError("actool produced no Assets.car in %s:\n%s" % (resources, output))
    missing = [
        "%s (%d/%d)" % (name, count_renditions(catalog, name), count)
        for name, count in ICON_IMAGE_SETS.items()
        if count_renditions(catalog, name) < count
    ]
    if missing:
        raise RuntimeError(
            "Assets.car lacks light/dark icon renditions for %s; found %s"
            % (missing, list_renditions(catalog))
        )
    if not (resources / "AppIcon.icns").is_file():
        raise RuntimeError("actool produced no AppIcon.icns")


def info_plist(executable: str, helper: bool) -> dict:
    display_name = executable if helper else DISPLAY_NAME
    data = {
        "CFBundleName": display_name,
        "CFBundleDisplayName": display_name,
        "CFBundleIdentifier": BUNDLE_ID,
        "CFBundleExecutable": executable,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundlePackageType": "APPL",
        "CFBundleSignature": "????",
        "CFBundleVersion": VERSION,
        "CFBundleShortVersionString": VERSION,
        "CFBundleDevelopmentRegion": "English",
        "LSEnvironment": {"MallocNanoZone": "0"},
        "LSFileQuarantineEnabled": True,
        "LSMinimumSystemVersion": "11.0",
        "NSHighResolutionCapable": True,
        "NSSupportsAutomaticGraphicsSwitching": True,
    }
    if helper:
        data["LSUIElement"] = "1"
    else:
        # Resolves the light/dark renditions compiled into Assets.car.
        # Classic .icns for Finder/Get Info; CFBundleIconName lets the Dock pick
        # the light or dark rendition from Assets.car.
        data["CFBundleIconFile"] = "AppIcon"
        data["CFBundleIconName"] = "AppIcon"
    return data


def link_or_copy(src: pathlib.Path, dst: pathlib.Path) -> None:
    dst.unlink(missing_ok=True)
    try:
        os.link(src, dst)
    except OSError:
        shutil.copy2(src, dst)


def make_app(app: pathlib.Path, executable: str, helper: bool, binary: pathlib.Path) -> None:
    contents = app / "Contents"
    for sub in ("MacOS", "Resources", "Frameworks"):
        (contents / sub).mkdir(parents=True, exist_ok=True)
    with open(contents / "Info.plist", "wb") as handle:
        plistlib.dump(info_plist(executable, helper), handle)
    link_or_copy(binary, contents / "MacOS" / executable)
    if not helper:
        compile_asset_catalog(contents / "Resources")


def main() -> int:
    if sys.platform != "darwin":
        print("this script only builds macOS bundles", file=sys.stderr)
        return 1

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=pathlib.Path, default=pathlib.Path("target/debug/min-next-app"))
    parser.add_argument(
        "--cef-dir",
        type=pathlib.Path,
        default=pathlib.Path(os.environ.get("CEF_PATH", pathlib.Path.home() / ".local/share/cef")),
    )
    parser.add_argument("--output", type=pathlib.Path, default=pathlib.Path("target/bundle"))
    args = parser.parse_args()

    binary = args.binary.resolve()
    if not binary.is_file():
        print(f"binary not found: {binary}", file=sys.stderr)
        return 1
    framework = args.cef_dir / FRAMEWORK
    if not framework.exists():
        print(f"CEF framework not found: {framework} (set CEF_PATH or --cef-dir)", file=sys.stderr)
        return 1

    name = binary.name
    app = args.output.resolve() / f"{DISPLAY_NAME}.app"
    if app.exists():
        shutil.rmtree(app)

    make_app(app, name, helper=False, binary=binary)
    # Copy, do not symlink: the Chromium sandbox in helper processes cannot read
    # the framework through a link into the user's CEF distribution.
    framework_target = app / "Contents" / "Frameworks" / FRAMEWORK
    shutil.copytree(framework, framework_target, symlinks=True)

    for helper in HELPERS:
        make_app(
            app / "Contents" / "Frameworks" / f"{name} {helper}.app",
            f"{name} {helper}",
            helper=True,
            binary=binary,
        )

    print(f"{app}/Contents/MacOS/{name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
