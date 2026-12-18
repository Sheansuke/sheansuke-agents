"""Build a Tauri v2 manifest from signed release files. Fail closed on incomplete bundles."""
import json
import re
import sys
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import quote


def manifest(directory: Path, tag: str, repository: str, notes: str) -> dict:
    config = json.loads(Path("src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    if tag != "v" + config["version"]:
        raise ValueError("Release tag must match the Tauri application version")
    patterns = {
        "windows-x86_64": "*_x64-setup.exe",
        "darwin-aarch64": "*.app.tar.gz",
        "linux-x86_64": "*.AppImage",
    }
    platforms = {}
    for target, pattern in patterns.items():
        files = list(directory.glob(pattern))
        if len(files) != 1:
            raise ValueError(f"Expected one {target} update bundle, found {len(files)}")
        bundle = files[0]
        if not re.fullmatch(r"[A-Za-z0-9._-]+", bundle.name):
            raise ValueError(f"Unsafe release asset name: {bundle.name}")
        signature = Path(str(bundle) + ".sig").read_text(encoding="utf-8").strip()
        if not signature:
            raise ValueError(f"Empty signature for {target}")
        platforms[target] = {
            "signature": signature,
            "url": f"https://github.com/{repository}/releases/download/{quote(tag, safe='')}/{quote(bundle.name, safe='')}",
        }
    return {
        "version": tag.removeprefix("v"),
        "notes": notes,
        "pub_date": datetime.now(timezone.utc).isoformat().replace("+00:00", "Z"),
        "platforms": platforms,
    }


if __name__ == "__main__":
    directory, tag, repository = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
    notes_file = Path(".github/release-notes") / f"{tag}.md"
    notes = notes_file.read_text(encoding="utf-8") if notes_file.exists() else tag
    result = manifest(directory, tag, repository, notes)
    (directory / "latest.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
