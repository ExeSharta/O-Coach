# Decisions (and how to change them)

These were made during the first build, following the plan's recommendations. Each is easy to change.

| Decision | Why | To change |
| --- | --- | --- |
| **Rust + Tauri 2** for the app, React + TypeScript for screens | Fast parsers and analysis, small installer (~10 MB vs ~100 MB for Electron), strong typing end to end, Windows-first via WebView2. | — |
| **GPL-3.0-or-later** | Keeps forks open, matches Fumen (GPL-3.0). All dependencies (MIT/Apache) are compatible. | Replace `LICENSE` and `license` in `Cargo.toml` / `package.json` (e.g. MIT). |
| **Each user registers their own osu! OAuth app** | The API rules don't allow shipping a shared secret in a desktop app. Setup is 2 minutes and explained in Settings. | `crates/ocoach-core/src/api_service.rs` (`api_configure`). |
| **Maps added through the client's own importer** (`osu!.exe file.osz`) | Never writes to `Songs/` or lazer's database. | `crates/ocoach-core/src/import.rs`. |
| **No map mirrors** | No answer from osu! support yet. You download maps from the website; "Add .osz" hands them over. | Add a downloader beside `import.rs` once allowed. |
| **No live overlays (tosu)** | Reads game memory. Out until osu! support says yes in writing. | Not built. |
| **Lazer read through a .NET helper on a copy** | The only Rust Realm reader supports an old file format; the official Realm SDK reads any version. The helper refuses non-copies. | `tools/lazer-export`, `crates/ocoach-readers/src/lazer.rs`. |
| **ts-rs** for UI types (not tauri-specta) | tauri-specta 2 is still a release candidate; ts-rs is stable. Commands are thin and listed in `app/src/api.ts`. | Swap later without touching core. |
| **Plain CSS** with the design tokens (not Tailwind/Radix/Motion) | The approved canvas is hand-styled; plain CSS ports it 1:1 with no build plugins. | `app/src/styles.css`. |
| **Skill scores are transparent heuristics** | Explainable and testable; formulas in ARCHITECTURE.md. | `crates/ocoach-core/src/coach.rs`. |

## Not done yet

- Not yet run against a real osu! install or real replays (no real files were available while building; everything is tested on generated fixtures).
- Failed plays: stable only saves replays for passes (and fails you save with F2), so other fails are invisible without a memory reader.
- The front end keeps the current design as-is "for testing", as asked; final polish comes later.
- Code signing for the Windows installer.
- macOS/Linux paths are detected but untested.

## First-run checks

1. Start the app with osu!stable installed: the Library should fill within seconds, the sidebar should say "Watching stable".
2. Pass a map: the post-play popup should appear within ~2 s. Open the report and check *approximate timing* does **not** show (that means the judge reproduced osu!'s own 300/100/50/miss counts).
3. With lazer installed, Settings → Clients should show lazer "Found" with map and score counts. If it says the helper is missing, the installer was built without `tools/lazer-export/publish`.
4. Settings → osu! account: create the OAuth app, sign in, and check Progress shows today's pp.
