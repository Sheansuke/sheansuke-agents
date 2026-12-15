# Beta tester guide

Thanks for trying Sheansuke Agents. This is an **unsigned beta**: it works, but Windows and macOS will warn you the first time. Only install files from this repository's [Releases](https://github.com/Sheansuke/sheansuke-agents/releases) page.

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
2. The first launch is blocked because the app is not notarized. Try this order:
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

## What to try

Start in **simulated** mode (no quota used), then switch to **live**. Create a department, add agents, ask the coordinator for a plan, and run a flow.

## Reporting problems

Use the round bug button in the app (or **Settings › General › Help**). It prepares a diagnostics block with versions and OS, not your chats. Do not paste secrets or private file contents.
