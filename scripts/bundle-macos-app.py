#!/usr/bin/env python3
"""Assemble a macOS .app bundle for min-next-app with its CEF helpers.

macOS CEF requires this layout (see cef-rs `bundle-cef-app`):

    <name>.app/Contents/MacOS/<name>
    <name>.app/Contents/Frameworks/Chromium Embedded Framework.framework
    <name>.app/Contents/Frameworks/<name> Helper*.app/Contents/MacOS/<name> Helper*

The framework is a relative symlink into the CEF distribution and the executable
is hardlinked to the cargo output, so rebuilds only need this script to run again.

Usage:
    scripts/bundle-macos-app.py [--binary PATH] [--cef-dir DIR] [--output DIR]

Defaults:
    --binary   target/debug/min-next-app
    --cef-dir  $CEF_PATH, else ~/.local/share/cef
    --output   target/bundle
"""

import argparse
import os
import pathlib
import plistlib
import shutil
import sys

BUNDLE_ID = "dev.min-next.app"
DISPLAY_NAME = "Min Next"
VERSION = "0.1.0"
FRAMEWORK = "Chromium Embedded Framework.framework"
HELPERS = ["Helper (GPU)", "Helper (Renderer)", "Helper (Plugin)", "Helper (Alerts)", "Helper"]
ICON = pathlib.Path(__file__).resolve().parent.parent / "assets" / "icons" / "min-next.icns"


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
        # min-next.icns is copied into Contents/Resources by make_app.
        data["CFBundleIconFile"] = ICON.stem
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
    if not helper and ICON.is_file():
        shutil.copy2(ICON, contents / "Resources" / ICON.name)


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