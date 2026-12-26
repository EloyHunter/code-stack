"""Local verification for Code Stack. Python 3.9+ and the standard library."""

import argparse
import json
from datetime import datetime, timezone
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from app_icon import generate


ROOT = Path(__file__).resolve().parents[1]
MOCKS = {"01-browse": "browse", "02-search": "search", "03-quick-launch": "launch"}
MANIFESTS = ("package.json", "src-tauri/Cargo.toml", "src-tauri/tauri.conf.json")


def require(ok, detail):
    if not ok:
        raise ValueError(detail)


def report(log, message):
    print(message, file=log, flush=True)
    print(message, flush=True)


def run(log, *args, stdin=None):
    print("+", *args, file=log, flush=True)
    program = shutil.which(args[0])
    require(program, f"Missing executable: {args[0]}")
    subprocess.run(
        [program, *args[1:]], cwd=ROOT, input=stdin, stdout=log,
        stderr=subprocess.STDOUT, check=True,
    )


def repository(log):
    guide = (ROOT / "AGENTS.md").read_text(encoding="utf-8")
    imports = (ROOT / "CLAUDE.md").read_text(encoding="utf-8").splitlines()
    require("@AGENTS.md" in imports, "CLAUDE.md must import @AGENTS.md")
    for token in (
        "## Routing", "## Owner decisions", "tool/gate.py", "`route`", "`orchestrate`",
        "`handover`", "`research-tree`", "`kb-intake`", "`answer-as-owner`",
    ):
        require(token in guide, f"Missing guide entry: {token}")
    for name in ("001-implementation-plan", "002-design-spike", "003-phase-1-compatibility"):
        path = ROOT / "Plans" / (name + ".md")
        require(path.is_file() and path.stat().st_size, f"Missing or empty plan: {name}")
    for name, state in MOCKS.items():
        html = (ROOT / "Mocks" / (name + ".html")).read_text(encoding="utf-8")
        scripts = re.findall(r"<script>(.*?)</script>", html, re.S)
        require(len(scripts) == 1 and f'const initial="{state}"' in scripts[0],
                f"Unexpected starting view or script: {name}")
        print(f"Mock: {name}", file=log)
        run(log, "node", "--check", "-", stdin=scripts[0].encode("utf-8"))
    previews = ["Code-Stack", "04-compact-dark", *MOCKS, *(n + "-narrow" for n in MOCKS)]
    for name in previews:
        with (ROOT / "Mocks/Previews" / (name + ".png")).open("rb") as image:
            require(image.read(8) == b"\x89PNG\r\n\x1a\n", f"Invalid PNG signature: {name}")
    run(log, "git", "diff", "--check")
    run(log, "git", "diff", "--cached", "--check")


def prepare(log):
    generate(ROOT / "src-tauri/icons")
    npm_action = "ci" if (ROOT / "package-lock.json").is_file() else "install"
    run(log, "npm", npm_action, "--offline", "--no-audit", "--no-fund")
    if not (ROOT / "src-tauri/Cargo.lock").is_file():
        run(log, "cargo", "generate-lockfile", "--offline", "--manifest-path", "src-tauri/Cargo.toml")
    run(log, "cargo", "fmt", "--manifest-path", "src-tauri/Cargo.toml", "--all")


def application(log):
    for name in MANIFESTS:
        require((ROOT / name).is_file(), f"Incomplete application. Missing {name}")
    for script in ("check", "test", "build"):
        run(log, "npm", "run", script)
    manifest = ("--manifest-path", "src-tauri/Cargo.toml")
    run(log, "cargo", "fmt", *manifest, "--all", "--", "--check")
    for command in ("test", "build"):
        run(log, "cargo", command, *manifest, "--locked", "--offline", "--workspace")


def mac_disk_image(log):
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", "--offline", "--locked",
         "--manifest-path", "src-tauri/Cargo.toml"], cwd=ROOT, stderr=log)
    bundle = Path(json.loads(metadata)["target_directory"]) / "release/bundle"
    app = bundle / "macos/Code Stack.app"
    require(app.is_dir(), "Missing standalone release application")
    run(log, "codesign", "--force", "--sign", "-", "--timestamp=none", str(app))
    run(log, "codesign", "--verify", "--deep", "--strict", str(app))
    output = bundle / "dmg"
    output.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as staging:
        source = Path(staging) / "volume"
        source.mkdir()
        run(log, "ditto", str(app), str(source / app.name))
        (source / "Applications").symlink_to("/Applications")
        image = Path(staging) / "Code Stack.dmg"
        run(log, "hdiutil", "create", "-volname", "Code Stack", "-format", "UDZO",
            "-srcfolder", str(source), str(image))
        run(log, "codesign", "--sign", "-", "--timestamp=none", str(image))
        run(log, "codesign", "--verify", "--strict", str(image))
        run(log, "hdiutil", "verify", str(image))
        image.replace(output / image.name)
    report(log, "PASS release: ad-hoc signed application and verified disk image")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--require-app", action="store_true", help="Fail without the application")
    parser.add_argument("--prepare", action="store_true", help="Generate icons, install cached packages, lock and format Rust before checks")
    parser.add_argument("--release", action="store_true", help="Build a native release bundle after checks")
    args = parser.parse_args()
    folder = ROOT / ".local/gate"
    folder.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
    path = folder / f"{stamp}-{os.getpid()}.log"
    print(f"Log: {path}", flush=True)
    scope = "repository"
    with path.open("x", encoding="utf-8") as log:
        try:
            print(f"Platform: {sys.platform}", file=log)
            repository(log)
            report(log, "PASS repository: agent guides, plans, mock scripts, previews, Git whitespace")
            app_markers = ("package.json", "src-tauri", "Cargo.toml")
            if args.require_app or args.prepare or args.release or any((ROOT / item).exists() for item in app_markers):
                scope = "application"
                if args.prepare:
                    prepare(log)
                application(log)
                report(log, "PASS application: frontend checks, tests and build, Rust format, tests and build")
                if args.release:
                    scope = "release"
                    require(sys.platform in ("darwin", "win32"), "Native release requires macOS or Windows")
                    os.environ["CARGO_NET_OFFLINE"] = "true"
                    os.environ["TAURI_SIGNING_IDENTITY"] = "-"
                    target = "app" if sys.platform == "darwin" else "nsis"
                    run(log, "npm", "run", "tauri", "--", "build", "--bundles", target, "--", "--locked")
                    if sys.platform == "darwin":
                        mac_disk_image(log)
                    run(log, "cargo", "test", "--manifest-path", "src-tauri/Cargo.toml", "--release",
                        "--locked", "--offline", "bounded_results_and_literal_search_over_ten_thousand_rows",
                        "--", "--nocapture")
                    report(log, "PASS release: " + target + " bundle")
            else:
                report(log, "SKIP application: no application scaffold")
            report(log, "SKIP native UI and provider verification: separate platform checks")
        except (OSError, ValueError, subprocess.CalledProcessError) as exc:
            report(log, f"FAIL {scope}: {exc}")
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
