#!/usr/bin/env bash
# Packs the local web mode (server + browser UI, no desktop window) as a portable Linux tarball.
# Needs: `npm run build` already done (dist/), and the static musl binary built with
#   cargo build --release --locked --target x86_64-unknown-linux-musl
# Usage: scripts/package-web-linux.sh <version> [output-dir]   -> <output-dir>/sheansuke-agents-web-<version>-linux-x86_64.tar.gz (+ .sha256)
set -euo pipefail
version="${1:?usage: package-web-linux.sh <version> [output-dir]}"
outdir="${2:-release-files}"
target="x86_64-unknown-linux-musl"
bin="target/$target/release/sheansuke-agents"
[ -x "$bin" ] || { echo "Missing $bin: build it first (see the header of this script)." >&2; exit 1; }
[ -f dist/index.html ] || { echo "Missing dist/: run npm run build first." >&2; exit 1; }

name="sheansuke-agents-web-${version}-linux-x86_64"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
dir="$stage/$name"
mkdir -p "$dir"
install -m 755 "$bin" "$dir/sheansuke-agents"
cp -r dist demo "$dir/"
cp Cargo.toml LICENSE NOTICE THIRD-PARTY-NOTICES.md "$dir/"
cat > "$dir/start.sh" <<'SH'
#!/bin/sh
# Starts Sheansuke Agents in your browser (local web mode, this computer only).
cd "$(dirname "$0")" || exit 1
echo "Sheansuke Agents: opening your browser. If it does not open, copy the full link below (the code in it changes on every start)."
echo "Stop with Ctrl+C. Set SHEANSUKE_NO_BROWSER=1 to only print the link, SHEANSUKE_WEB_PORT=<port> to change the port."
exec ./sheansuke-agents
SH
chmod 755 "$dir/start.sh"
cat > "$dir/README.txt" <<TXT
Sheansuke Agents ${version} - local web mode for Linux (x86_64, static build, any distro)

1. Make sure Claude Code and/or Codex are installed and signed in (the claude / codex commands work in your terminal).
2. Run:  ./start.sh
   It prints a link like http://127.0.0.1:4380/?token=... and opens your browser. Use that exact link.
3. Stop with Ctrl+C. Closing the terminal also stops it.

Notes: it listens on 127.0.0.1 only. No tray or background mode. No native folder picker: type full folder paths.
MCP secrets are stored in plain text (readable only by your user). Full guide: docs/TESTERS.md in the repository.
TXT

mkdir -p "$outdir"
tarball="$outdir/$name.tar.gz"
tar -C "$stage" -czf "$tarball" "$name"
(cd "$outdir" && sha256sum "$(basename "$tarball")" > "$(basename "$tarball").sha256")
echo "Created $tarball"
