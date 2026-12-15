# Beta tester guide

Thanks for trying Sheansuke Agents. This is an **unsigned beta**: it works, but Windows and macOS will warn you the first time. Only install files from this repository's [Releases](https://github.com/Sheansuke/sheansuke-agents/releases) page.

## Before you install

- You need at least one provider CLI installed and signed in on your computer (Claude Code, Codex, or Antigravity). See the README, "Install", step 1.
- Check your download against the `.sha256` file next to it in the release:
  - Windows (PowerShell): `Get-FileHash "<file>" -Algorithm SHA256`
  - macOS: `shasum -a 256 "<file>"`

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

## What to try

Start in **simulated** mode (no quota used), then switch to **live**. Create a department, add agents, ask the coordinator for a plan, and run a flow. Linux has not been tested.

## Reporting problems

Use the round bug button in the app (or **Settings › General › Help**). It prepares a diagnostics block with versions and OS, not your chats. Do not paste secrets or private file contents.
