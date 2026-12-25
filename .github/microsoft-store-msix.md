# Microsoft Store MSIX

The `Microsoft Store MSIX` workflow builds an x64 package for each new `v*` tag. It can also be run manually with an existing tag that contains the packaging scripts. Download the workflow artifact and upload the `.msix` to the existing Sheansuke Agents submission in Partner Center. Certification and publishing remain manual.

The package uses the Store identity and disables the GitHub desktop updater through the `store-distribution` Cargo feature. That feature also makes the app ask the Microsoft Store for updates when it opens and from **Check for updates**. The standard desktop release workflow remains unchanged. The package declares `runFullTrust` because the desktop app runs local processes. Partner Center requires a justification for this capability.

The Store version is derived from `src-tauri/tauri.conf.json` and must match the tag. The first component is the app major plus one, the second is the app minor, and the third is the app patch times 1000 plus the beta number. Stable releases use 999 in place of the beta number. The fourth component is zero. For example, `0.2.0-beta.6` maps to `1.2.6.0`, `0.2.0` to `1.2.999.0`, and `0.2.1-beta.1` to `1.2.1001.0`.

The mapping supports beta numbers 1–998 and rejects versions exceeding the MSIX component limits. If a future version falls outside these limits, revise the mapping while keeping it higher than the last submitted Store version. Verify the resulting package version in Partner Center before submitting.

For a local Windows build, install the Windows SDK, Rust, Node.js and project dependencies, then run `./scripts/build-store-msix.ps1 -Version 1.2.6.0` with the desired unused Store version. The package is written under `src-tauri/target/store`. The generated package is intended for Store submission.

## Verify Store updates

Store updates only work in an app installed from the Store, so a local build or sideloaded package cannot confirm them. Publish two versions (a package flight also works), install the older one from the Store, and open it once the newer one is live. Check the prompt, the version it names, canceling the Store dialogs, installing with active work, and the restart. Windows only reopens an app that ran for at least 60 seconds.

Microsoft notes that a published update can take a couple of hours to be offered, and that repeated checks return the last known answer (one real check every 30 minutes, ten per day).
