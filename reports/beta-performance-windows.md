# Beta performance baseline: Windows

Date: 2026-12-11
Branch/commit: `main` / `11bb72ca920cf0ee38f2c1a4a9020695202b6b1d`

## Scope and build

This is a local Windows baseline for the Tauri desktop app. It uses the Rust release profile and the embedded Tauri custom protocol. The frontend was built with `pnpm exec vite build --mode test`; Vite's `build` command still creates a production build by default. No `.env.test` file or `import.meta.env.MODE`/`NODE_ENV` conditional was found in the app source, so the test mode did not select alternate app code. The app's runtime simulated mode reports `Simulated`, and its response explicitly states that no agent was called. Provider credential environment variables were cleared and `SHEANSUKE_NO_BROWSER=1` was set. A synthetic `PerfAgent` fixture and all app data were isolated under the supplied profile directory. No provider request or user credential was used. Vite documents that `vite build` is production by default even when `--mode` selects another env mode ([env variables and modes](https://vite.dev/guide/env-and-mode.html)).

The measured executable SHA-256 was `2050393F0BFF365BC029021D3614C5D7FFF1524DCFC0D6E90541289BFD8E43E`. The process was launched directly from `target/performance-target/release/sheansuke-agents-desktop.exe`; its Tauri data directory was redirected to the same isolated profile. This avoids measuring the dev server and prevents test data from entering the checkout. After the diagnostic DevTools build, the local executable was rebuilt without temporary hooks and sanity-checked with one simulated turn (UI ready in 954.5 ms; reply visible in 481.94 ms); its current SHA-256 is `12A5090B51B115471A5F77321234C98A8098631CF935DA1D4DBFD3739EB70C78`. That post-measurement rebuild is not the binary used for the reported numbers.

Build tools: Rust/Cargo 1.100.1, Node 24.22.3, pnpm (bundled executable), Vite 7.3.8, Windows NT 10.0.26300.0, 32 logical processors. The machine CPU model could not be queried in this environment. The frontend build completed with 421 modules; Vite warned that the 1.46 MB main JS chunk exceeds its 500 kB advisory threshold. `src-tauri/tauri.conf.json` still names `npm run build` as its before-build command; for this baseline the frontend was built manually with pnpm, then Cargo built the desktop binary with `--features tauri/custom-protocol`.

Commands used for the build:

```powershell
pnpm --config.verify-deps-before-run=warn exec vite build --mode test
cargo build --manifest-path src-tauri/Cargo.toml --bin sheansuke-agents-desktop --release --features tauri/custom-protocol -j 1
```

## Scenario and measurements

The harness waits for the actual embedded simulated-mode label before starting its sample, sends five sequential synthetic chat turns through the UI, then samples the process group every 15 seconds during an idle soak. Startup values are measured from process launch. Response timing ends when the simulated reply text becomes visible; UI Automation polling is included, so this is an upper bound for user-visible response time, not an isolated backend benchmark.

Source review: the Rust chat handler returns from its simulated branch before invoking provider integrations (`modules/agents-chat/backend.rs`). The chat surface itself has transient UI timeouts, but no periodic polling loop. Other app surfaces do poll: command activity and file approvals at 1.5 s, department flow status at 2 s, and output logs at 1.5 s while visible (slower while hidden). These refreshes are intentional: in particular, command activity reflects results arriving through MCP promptly without requiring manual refresh. I did not change or classify that behavior as a defect. Those screens were not open in this chat-focused scenario; the baseline therefore does not represent a fully populated department dashboard.

| Metric | Observed |
| --- | ---: |
| Window available after launch | 84.3 ms |
| Embedded simulated UI ready | 647.9 ms |
| Simulated chat turns | 5 |
| Reply visible, mean (range) | 308.37 ms (294.35–320.10 ms) |
| Rust process CPU over ~303 s | 4.016 s (about 1.32% of one logical processor) |
| Rust working set / private bytes | 34–36.6 MB / 7.4–9.6 MB |
| WebView2 process count | 6 |
| WebView2 group CPU over ~303 s | 9.125 s (about 3.01% of one logical processor) |
| WebView2 group working set / private bytes | 363.1–474.2 MB / 356.8–479.1 MB |

The completed 30-minute soak used the same executable and five simulated turns. It ran for 1,809.63 seconds and captured 129 process-group samples. Startup UI-ready time was 865.3 ms; the five replies averaged 584.40 ms (518.66–630.38 ms). Across the run, Rust used 36.172 CPU seconds (2.00% of one logical processor averaged over the run); WebView2 used 67.36 seconds (3.72%). Rust stayed between 34.1–37.1 MB working set and 7.3–9.2 MB private bytes. WebView2 ranged 368.6–532.6 MB working set and 313.8–548.5 MB private bytes; at the final sample it was 511.9 MB / 433.0 MB.

Five-minute WebView2 group averages (working set / private bytes) show warm-up and later fluctuation rather than a steadily rising line: minutes 0–5, 469.5 / 391.6 MB; 5–10, 511.0 / 397.0 MB; 10–15, 514.5 / 435.0 MB; 15–20, 513.0 / 433.6 MB; 20–25, 487.2 / 408.2 MB; 25–30, 497.0 / 418.3 MB. The final three samples averaged 511.6 / 432.7 MB. The private-byte peak (548.5 MB) occurred near startup at 7.34 s. This supports a warm-up plus fluctuation interpretation for this run, but still does not rule out a leak under other workloads.

CPU percentage is `(CPU seconds delta / elapsed seconds) * 100`, so it is expressed as a percentage of one logical processor. For percentage of the whole 32-processor machine, divide by 32. WebView2 memory and CPU are the sum of newly launched `msedgewebview2` processes, including browser, renderer, and helper processes. Working set and private bytes are process-level OS counters, not JavaScript heap measurements. Microsoft documents that the number of WebView2 processes varies with features and that its process group includes browser, renderer, and helper processes ([process model](https://learn.microsoft.com/microsoft-edge/webview2/concepts/process-model)).

The WebView2 group grew by about 111 MB of working set and 122 MB of private bytes from the first sample through the five turns and idle soak. It fluctuated and did not show a clear monotonic rise in the final samples. This is a signal to profile further, not proof of a leak: the run combines first-render warm-up, five turns, and only five minutes idle, and no heap snapshot was captured. Rust process memory stayed within a narrow range.

A second five-turn run after fixing UI Automation's stale-button reference completed with the same executable. UI-ready time was 500.2 ms and reply visibility averaged 426.26 ms (265.86–480.70 ms). It used `-IdleSeconds 0`, so it is a harness repeatability check, not a second idle-memory sample. The different timings underline that these single-machine interactive numbers are a baseline, not an SLA.

## Harness and artifacts

The repeatable runner is [measure-tauri-windows.ps1](../scripts/performance/measure-tauri-windows.ps1). It requires an initialized isolated app profile (including the test database) and an already-built release executable. Defaults are five turns and five minutes of idle sampling; pass a higher `-IdleSeconds` value for a longer soak. Raw CSVs and stderr logs are written to the supplied profile root, outside the repository. The initial valid run artifacts were:

- `samples-20261211-220441.csv`
- `latencies-20261211-220441.csv`
- `samples-20261211-224739.csv` (30-minute soak)
- `latencies-20261211-224739.csv`

They are located in `C:\Users\Sheansuke\.codex\visualizations\2026\12\11\01a2672f-2a5d-7040-a7cd-dc49c7131132\sheansuke-performance`, rather than committed to the repository. The executable build and Vite output are also local ignored artifacts.

To reproduce with a fresh Windows profile, choose a writable `$profileRoot` outside the checkout and build with a matching Tauri data-directory override:

```powershell
$profileRoot = 'C:\perf-profile'
$env:CARGO_TARGET_DIR = 'target/performance-target'
$env:TAURI_CONFIG = ConvertTo-Json -InputObject @{ app = @{ appDirectoriesOverride = (Join-Path $profileRoot 'tauri-data') } } -Compress -Depth 20
pnpm exec vite build --mode test
cargo build --manifest-path src-tauri/Cargo.toml --bin sheansuke-agents-desktop --release --features tauri/custom-protocol -j 1
```

Launch the executable once with `USERPROFILE`, `HOME`, and `CODEX_HOME` pointed inside `$profileRoot` so the app creates its isolated database, then close it. The runner seeds only the synthetic `PerfAgent` row in that database and can be repeated with `-ProfileRoot $profileRoot -Turns 5 -IdleSeconds 1800`. It clears provider-key variables and sets `SHEANSUKE_NO_BROWSER=1` itself.

Rust's Cargo release profile is optimized for release use; optimization settings can affect runtime speed and debuggability ([Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html)). For WebView2, Microsoft recommends ETW/WPR and DevTools memory/performance profiling to distinguish process memory from JavaScript heap and diagnose leaks ([performance guidance](https://learn.microsoft.com/microsoft-edge/webview2/concepts/performance)).

## Findings, limits, and next step

- No product fix was retained. Temporary, env-gated DevTools/heap hooks were used for profiling and then removed; no polling behavior or runtime configuration remains changed. The process-level WebView2 growth is not enough evidence for a code fix.
- A Windows Performance Recorder CPU trace could not be captured: WPR rejected enabling the system profiling privilege (`0xc5585011`). The environment also denied CIM process/hardware queries. After correcting the injected configuration, a temporary diagnostic-only hook opened Edge DevTools and its Memory panel. Short live readings fluctuated between 24.9 and 33.5 MB of JS heap, with recent allocation-rate labels between 394 and 697 kB/s. Those are instantaneous estimates, not heap snapshots or a sustained trend. UI Automation could read the controls but could not activate “Take heap snapshot”; remote debugging on port 9333 and F12/context-menu opening also remained unavailable. No heap snapshot or ETW trace was saved.
- The native UI Automation harness was unstable when attempting more than five repeated sends; this baseline therefore uses five. Five turns completed in both the initial run and 30-minute soak. The longer session was idle after those turns, so it is a prolonged idle session rather than a high-volume conversation test.
- These are measurements from one Windows environment, with one five-minute and one 30-minute run of the same executable. The five-minute runner repeat confirms scripted UI interaction but is not a second memory soak. Cold OS/cache start, repeated independent soaks, realistic high-volume interaction, other hardware, and macOS remain unverified. Do not infer macOS performance from this result.

Recommended next diagnostic for the WebView2 increase: capture WebView2 ETW plus DevTools heap snapshots at the start and end of a repeated soak. Only treat the trend as a leak if it reproduces across runs and the retained heap or detached objects also grow. Do not periodically reload or change memory-management behavior without that evidence.
