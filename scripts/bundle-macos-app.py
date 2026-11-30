#!/usr/bin/env python3
"""Assemble a macOS .app bundle for min-next-app with its CEF helpers.

macOS CEF requires this layout (see cef-rs `bundle-cef-app`):

    <name>.app/Contents/MacOS/<name>
    <name>.app/Contents/Frameworks/Chromium Embedded Framework.framework
    <name>.app/Contents/Frameworks/<name> Helper*.app/Contents/MacOS/<name> Helper*

The framework is copied from the CEF distribution. Helper apps receive the thin
`min-next-helper` launcher (Chrome's layout: one small stub per role, browser
code once), while the app executable is hardlinked to the cargo output so
rebuilds only need this script to run again.

The main app also gets `assets/icons/AppAssets.xcassets` compiled into
`Contents/Resources/Assets.car` (the classic `AppIcon` set) and the matching
`CFBundleIconName`, so Finder and Launchpad show the app icon. The running
Dock/⌘-Tab icon is set from the embedded light/dark PNGs by `icon.rs`, because
a macOS `.appiconset` cannot carry appearance variants.

The five `<name> Helper*.app` executables are hardlinks of the small
`min-next-helper` stub; only `Contents/MacOS/<name>` carries the full app
binary. A dev-profile app binary is ~8x the release one, so this script refuses
one unless `--debug` is passed.

Usage:
    scripts/bundle-macos-app.py [--debug] [--binary PATH] [--helper-binary PATH]
                                [--cef-dir DIR] [--output DIR]

Defaults:
    --binary         $CARGO_TARGET_DIR/release/min-next-app
    --helper-binary  next to --binary as `min-next-helper`
    --cef-dir        $CEF_PATH, else ~/.local/share/cef
    --output         target/bundle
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
# Relative defaults resolve against the repository root, not the current
# directory, so running this from anywhere (or from scripts/) finds them.
REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
ICONS = REPO_ROOT / "assets" / "icons"
ASSET_CATALOG = ICONS / "AppAssets.xcassets"
ACTOOL = "/usr/bin/actool"
# What AppAssets.xcassets must contribute, checked with `assetutil`: AppIcon's
# ten classic size slots. The running Dock icon is set from code instead: a
# macOS `.appiconset` cannot carry light/dark appearance variants.
ICON_IMAGE_SETS = {"AppIcon": 10}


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


# Locales Chromium ships: 220 .lproj folders (~50 MB) for every UI language.
# This app has a single UI language, so only these stay in the bundle.
KEEP_LOCALES = ("en", "zh_CN", "zh_TW", "zh_HK")
# Chromium's SwiftShader is software GL/Vulkan (~16 MB) used only when no GPU
# is available; macOS machines running this app have one.
DROP_LIBRARIES = ("libvk_swiftshader.dylib", "libvulkan.dylib", "vk_swiftshader_icd.json")


def trim_framework(framework: pathlib.Path) -> tuple[int, int]:
    """Drops unused locales and the software rasteriser from a CEF.

    Returns the bytes saved, so the build reports what it cost. These are
    runtime resources, not code: Chromium only reads the locale matching the
    app locale and falls back to en-US when a .lproj is missing.
    """
    saved = 0
    resources = framework / "Resources"
    if resources.is_dir():
        for entry in resources.glob("*.lproj"):
            if entry.stem in KEEP_LOCALES:
                continue
            saved += dir_size(entry)
            shutil.rmtree(entry, ignore_errors=True)
    libraries = framework / "Libraries"
    for name in DROP_LIBRARIES:
        target = libraries / name
        if target.is_file():
            saved += target.stat().st_size
            target.unlink()
    return saved, 0


def dir_size(path: pathlib.Path) -> int:
    return sum(f.stat().st_size for f in path.rglob("*") if f.is_file())


def bundle_bytes(app: pathlib.Path) -> int:
    """Bytes the bundle occupies, counting each hardlinked executable once."""
    seen = set()
    total = 0
    for path in app.rglob("*"):
        if path.is_symlink() or not path.is_file():
            continue
        stat = path.stat()
        key = (stat.st_dev, stat.st_ino)
        if key in seen:
            continue
        seen.add(key)
        total += stat.st_blocks * 512
    return total


def is_debug_build(binary: pathlib.Path) -> bool:
    """True when the binary still carries debug info, i.e. cargo's dev profile.

    A dev build leaves a debug map (OSO stabs) in the executable; the release
    profile sets `strip = "symbols"`, which removes it. The distinction is worth
    checking because one file becomes all six bundle executables: a 129 MB dev
    binary costs 129 MB of bundle, the 16 MB release binary 16 MB.
    """
    result = subprocess.run(["nm", "-pa", str(binary)], capture_output=True, text=True)
    return " OSO " in result.stdout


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
    # The CEF build lands in $CARGO_TARGET_DIR when it is set (this machine shares
    # one across projects), so default to whatever cargo actually produced.
    target_dir = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", REPO_ROOT / "target"))
    parser.add_argument(
        "--binary",
        type=pathlib.Path,
        default=target_dir / "release/min-next-app",
    )
    parser.add_argument(
        "--helper-binary",
        type=pathlib.Path,
        help="thin CEF helper launcher bundled into every Helper .app (default: next to --binary)",
    )
    parser.add_argument(
        "--debug",
        action="store_true",
        help="bundle a dev-profile binary; the resulting bundle is ~8x larger",
    )
    parser.add_argument(
        "--cef-dir",
        type=pathlib.Path,
        default=pathlib.Path(os.environ.get("CEF_PATH", pathlib.Path.home() / ".local/share/cef")),
    )
    parser.add_argument(
        "--output",
        type=pathlib.Path,
        default=REPO_ROOT / "target/bundle",
    )
    args = parser.parse_args()

    binary = args.binary.resolve()
    if not binary.is_file():
        print(f"binary not found: {binary}", file=sys.stderr)
        return 1
    helper_binary = (args.helper_binary or (binary.parent / "min-next-helper")).resolve()
    if not helper_binary.is_file():
        print(
            f"helper launcher not found: {helper_binary}\n"
            "build with `cargo build --features cef` or pass --helper-binary",
            file=sys.stderr,
        )
        return 1
    if not args.debug and is_debug_build(binary):
        size = binary.stat().st_size / 1024 / 1024
        print(
            f"{binary} is a dev-profile binary ({size:.1f} MB, ~8x the release build);\n"
            "the bundle copies it once as the main executable.\n"
            "Build with --release, or pass --debug for a development bundle.",
            file=sys.stderr,
        )
        return 1
    framework = args.cef_dir / FRAMEWORK
    if not framework.exists():
        print(f"CEF framework not found: {framework} (set CEF_PATH or --cef-dir)", file=sys.stderr)
        return 1

    # Chromium derives its helper names from the main executable's basename
    # (`<main> Helper.app`), and the macOS sandbox refuses to start helpers whose
    # names do not match (`Sandbox setup failed`). The bundle therefore renames
    # the copied executable to the display name, so the layout is consistent:
    # `Min Next.app` -> `Min Next Helper*.app`. The cargo artifact keeps its own
    # name; nothing at runtime depends on it.
    executable = DISPLAY_NAME
    app = args.output.resolve() / f"{DISPLAY_NAME}.app"
    if app.exists():
        shutil.rmtree(app)

    make_app(app, executable, helper=False, binary=binary)
    # Copy, do not symlink: the Chromium sandbox in helper processes cannot read
    # the framework through a link into the user's CEF distribution.
    framework_target = app / "Contents" / "Frameworks" / FRAMEWORK
    shutil.copytree(framework, framework_target, symlinks=True)
    saved, _ = trim_framework(framework_target)
    if saved:
        print(f"trimmed {saved / 1024 / 1024:.1f} MB from the CEF framework")

    for helper in HELPERS:
        helper_executable = f"{DISPLAY_NAME} {helper}"
        make_app(
            app / "Contents" / "Frameworks" / f"{helper_executable}.app",
            helper_executable,
            helper=True,
            binary=helper_binary,
        )

    print(f"{app}/Contents/MacOS/{executable}")
    print(
        "bundle %.1f MB on disk (hardlinked helpers counted once), app executable %.1f MB, "
        "helper launcher %.0f KB"
        % (
            bundle_bytes(app) / 1024 / 1024,
            binary.stat().st_size / 1024 / 1024,
            helper_binary.stat().st_size / 1024,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
