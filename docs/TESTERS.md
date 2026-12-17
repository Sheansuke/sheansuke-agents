# Beta tester guide

Thanks for trying Sheansuke Agents. Beta builds may trigger operating system warnings. Windows builds are unsigned. Starting with beta.4, macOS builds are signed and notarized. Only install files from this repository's [Releases](https://github.com/Sheansuke/sheansuke-agents/releases) page.

## Before you install

- You need at least one provider CLI installed and signed in on your computer (Claude Code, Codex, or Antigravity). See the README, "Install", step 1.
- Check your download against the `.sha256` file next to it in the release:
  - Windows (PowerShell): `Get-FileHash "<file>" -Algorithm SHA256`
  - macOS: `shasum -a 256 "<file>"`
  - Linux: `sha256sum -c "<file>.sha256"` (run it in the folder with both files)

## Windows 10/11 (64-bit)

1. Download `Sheansuke Agents_<version>_x64-setup.exe` (GitHub may show the spaces as dots) and run it.
2. If **Windows protected your PC** (SmartScreen) appears, choose **More info**, then **Run anyway**.
3. Windows 10 may need the WebView2 Runtime (already included in Windows 11).

## macOS (Apple Silicon only: M1 or newer)

Intel Macs are not supported by this build.

1. Download `Sheansuke Agents_<version>_aarch64.dmg`, open it and drag the app to **Applications**.
2. For beta.4 and newer, open the app from Applications. For older, unnotarized builds, try this order:
   - macOS 15 and newer: open the app once, then go to **System Settings › Privacy & Security** and choose **Open Anyway**.
   - Older macOS: right-click the app and choose **Open**.
   - If macOS says the app is "damaged", run this once in Terminal and open it again:
     `xattr -dr com.apple.quarantine "/Applications/Sheansuke Agents.app"`

## Linux (64-bit x86, experimental)

**Experimental:** the build is produced by CI but nobody has run it on a real Linux desktop yet. Expect rough edges and please report them.

Requirements:

- A desktop with **WebKitGTK 4.1** (Ubuntu 22.04+, Debian 12+, Fedora 38+ or similar). The `.deb` pulls it in; with the AppImage it must already be installed (`sudo apt install libwebkit2gtk-4.1-0`).
- Claude Code and/or Codex **installed and signed in** from a terminal first, as on the other systems. Make sure the `claude` / `codex` commands work in the terminal you launch the app from.

Install, pick one:

- **AppImage** (no install): `chmod +x "Sheansuke Agents_<version>_amd64.AppImage"` then run it. If it will not start, try `--appimage-extract-and-run`, or install `libfuse2` (`sudo apt install libfuse2`).
- **.deb** (Debian/Ubuntu): `sudo apt install ./"Sheansuke Agents_<version>_amd64.deb"`, then start it from your app menu.

What is different or does not work on Linux (known from the code, not from testing):

- **No tray / background mode.** Closing the window quits the app, and anything running stops. Keep the window open (minimize it) while a flow runs.
- **MCP secrets are stored in plain text** (file readable only by your user). Windows encrypts them; Linux and macOS do not yet. Do not put important tokens in app MCPs while testing.
- **Folder picker:** the desktop app uses the system dialog and should work. If no dialog opens, install `zenity` or an XDG portal and tell us. The picker of the browser-only dev mode is Windows-only.
- **Notifications and opening folders** use the desktop's standard services (libnotify and `xdg-open`); if they do nothing, say which desktop you use.
- Wayland/GNOME window decorations, HiDPI scaling and the system theme are untested.

## Linux, web mode (any distro, no .deb or AppImage needed)

For distros where the `.deb` / AppImage do not work (Arch, Fedora without WebKitGTK 4.1, Alpine, older Debian, a server or a VM). It is the same app, but it runs as a small local server and you use it in your normal browser. No desktop window, no GTK or WebKit needed.

**Experimental:** CI builds it and it was started and checked with `curl` in a clean Linux container (page loads, API refuses requests without the token, port bound to `127.0.0.1`). Nobody has used the full UI with a real browser and a real provider on a desktop Linux yet.

Requirements: Linux **x86_64** (64-bit Intel/AMD). The binary is static (musl), so it does not depend on your glibc. Claude Code and/or Codex installed and signed in, with `claude` / `codex` working in the terminal you start it from. A browser.

Steps:

1. Download `sheansuke-agents-web-<version>-linux-x86_64.tar.gz` and its `.sha256` from the release, then check it: `sha256sum -c sheansuke-agents-web-<version>-linux-x86_64.tar.gz.sha256`
2. Extract it anywhere: `tar -xzf sheansuke-agents-web-<version>-linux-x86_64.tar.gz`
3. Start it: `cd sheansuke-agents-web-<version>-linux-x86_64 && ./start.sh`
4. It prints a link like `http://127.0.0.1:4380/?token=...` and tries to open your browser (needs `xdg-open`). If nothing opens, copy the **full** link into your browser. The code in the link changes on every start and only that link works.
5. Stop it with `Ctrl+C`. Closing the terminal also stops it.

Options (environment variables): `SHEANSUKE_WEB_PORT=4390` changes the port, `SHEANSUKE_NO_BROWSER=1` only prints the link (useful over SSH, then forward the port: `ssh -L 4380:127.0.0.1:4380 host`).

Differences and limits:

- **Local only.** It listens on `127.0.0.1`. Do not expose the port to the network; there is no remote-access mode yet.
- **No folder picker.** Adding a folder to a department needs the full path typed by hand (for example `/home/you/project`).
- **No tray or background mode.** The app runs only while the terminal command runs.
- **MCP secrets are plain text** (file readable only by your user), same as the desktop Linux build. Do not use important tokens while testing.
- Your data lives in `~/.sheansukeagents/`, shared with the desktop app if you also install it.
- x86_64 only. ARM64 (Raspberry Pi, ARM servers) is not built yet.

## What to try

Start in **simulated** mode (no quota used), then switch to **live**. Create a department, add agents, ask the coordinator for a plan, and run a flow.

## Reporting problems

Use the round bug button in the app (or **Settings › General › Help**). It prepares a diagnostics block with versions and OS, not your chats. Do not paste secrets or private file contents.
