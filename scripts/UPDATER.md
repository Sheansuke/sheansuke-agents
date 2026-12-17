# Desktop updates

The desktop app checks published GitHub releases at startup. Beta installations may receive prereleases. Stable installations only receive stable releases. The web mode has no updater.

## Configure signing once

1. On your own trusted computer, generate a Tauri signing key outside the repository. From the project root in PowerShell

   ```powershell
   New-Item -ItemType Directory -Force "$HOME\.tauri" | Out-Null
   npx tauri signer generate -w "$HOME\.tauri\sheansuke-updater.key"
   ```

2. Put the contents of the generated `.pub` file in `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`. This public key can be committed.
3. In the app repository's GitHub Actions secrets, set `TAURI_SIGNING_PRIVATE_KEY` to the private key file contents. If you used a password, set `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` too. Use the GitHub secret UI or pipe the file directly to `gh secret set`. Never paste the private key into chat or commit it.
4. Back up the private key and its password securely. Losing the key prevents updates for installations that trust it.
5. Commit the public key before creating the next version tag. The release workflow then creates signed bundles and `latest.json` in the draft. Review and publish the release to make it available.

## Verify a release

Install the first updater-enabled version manually. Publish a newer signed test release and check from the older installation. Verify the prompt, postponement, installation and restart on each supported platform. Windows NSIS, macOS Apple Silicon and Linux AppImage are covered by the current build matrix. Debian packages and the standalone web server require their normal installation method.

The update signature is independent of Apple notarization and Windows Authenticode. The workflow does not enable either platform signature by itself.
