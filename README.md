# O!Coach

A free osu!standard coach for **osu!stable and osu!lazer**. It reads your replays and maps, read-only, and turns them into a post-play report, a replay viewer that jumps to your mistakes, a skill profile with weak spots, practice picks from your own library, sessions, streaks and goals.

O!Coach never touches the game: no memory reading, no injection, no input automation, no overlays, and it never writes to osu!'s files. See [docs/SAFETY.md](docs/SAFETY.md).

## What's here

| Path | What it is |
| --- | --- |
| `crates/ocoach-readers` | Read-only parsers: `osu!.db`, `scores.db`, `collection.db`, `.osr` replays (stable and lazer), install detection, the lazer snapshot reader. The only crate that opens game files. |
| `crates/ocoach-analysis` | Replay judging (hit windows, note lock, slider ticks), UR, hit-error histogram, aim heatmap, mistake causes, map pattern tags, pp via rosu-pp. |
| `crates/ocoach-store` | O!Coach's own SQLite database and migrations. |
| `crates/ocoach-api` | osu! API v2 client: OAuth with the user's own app, one shared rate limiter (≤ 60/min, ~1/s), backs off on 429. |
| `crates/ocoach-core` | Every feature the UI calls, plus the typed UI contract (exported to TypeScript). |
| `crates/ocoach-cli` | `ocoach` command: analyse a replay, scan installs, print reports. |
| `app/` | The desktop app: Tauri 2 shell (`app/src-tauri`) and React + TypeScript screens (`app/src`). |
| `tools/lazer-export` | Small .NET helper that reads a *copy* of lazer's `client.realm` and prints JSON. |

Architecture and formulas: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Choices that are easy to change: [docs/DECISIONS.md](docs/DECISIONS.md).

## Build

Needs Rust 1.80+, Node 20+, and the .NET 8 SDK (for the lazer helper). On Windows the WebView2 runtime is already present on Windows 10/11.

```sh
# tests (no osu! install needed; everything runs on fixtures)
cargo test --workspace

# UI in a browser with demo data
cd app && npm ci && npm run dev        # http://localhost:5173

# lazer helper (Windows, self-contained)
dotnet publish tools/lazer-export -c Release -r win-x64 --self-contained -p:PublishSingleFile=true -o tools/lazer-export/publish

# the desktop app
cd app && npm run tauri dev            # run
cd app && npm run tauri build          # installer in target/release/bundle
```

`cargo test` also regenerates `app/src/bindings/*.ts` from the Rust contract, so the UI types always match.

## CLI

```sh
cargo run -p ocoach-cli -- analyze path/to/replay.osr path/to/map.osu
cargo run -p ocoach-cli -- scan --stable "C:\Users\you\AppData\Local\osu!"
cargo run -p ocoach-cli -- scores
cargo run -p ocoach-cli -- report stable:<replay md5>
```

## Status

0.1.0, first full build. Everything is tested on fixtures; it has not yet been run against a real osu! install. The first things to check on a real machine are listed in [docs/DECISIONS.md](docs/DECISIONS.md#first-run-checks).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). osu! is a trademark of ppy Pty Ltd; O!Coach is not affiliated with or endorsed by ppy.
