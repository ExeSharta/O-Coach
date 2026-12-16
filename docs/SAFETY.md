# Safety rules

O!Coach is built for a player whose account terms forbid cheat tools. These rules are not settings; they are enforced in code and by a test (`crates/ocoach-core/tests/safety.rs`) that fails the build if they break.

## Never inside the game

- No reading or writing game memory, no attaching to the osu! process, no DLL injection or hooks.
- No input automation (no simulated keys or mouse).
- No in-game or live overlays. Live UR/pp overlays (tosu-style) are **not built** and stay out unless osu! support says yes in writing.

The safety test fails if the source mentions process-memory, hooking or input-injection APIs (`ReadProcessMemory`, `OpenProcess`, `SendInput`, `SetWindowsHookEx`, `ptrace`, …).

## Read-only files

- osu!stable: `osu!.db`, `scores.db`, `collection.db`, `.osu` files, backgrounds and replays are opened read-only (on Windows with full share flags, so osu! is never blocked).
- osu!lazer: `client.realm` is **copied** into O!Coach's cache (`lazer-snapshot/`) and the helper reads the copy. The helper refuses any realm that is not in a `lazer-snapshot` folder. Lazer's hashed files are read in place, read-only.
- Only these files may write anything, and only into O!Coach's own data/cache folders: `safe_fs.rs` (snapshot copies, which refuse a destination inside the game folder), `ocoach-store` (its own database), `ocoach-core/src/lib.rs` (its folders), `covers.rs` (thumbnails), `import.rs` (.osz copies). The safety test enforces the list.
- The end-to-end test checks every file in a fake osu! folder is byte-for-byte unchanged after a scan, analysis and replay import.

## Adding maps

A downloaded `.osz` is handed to the client's own program (`osu!.exe <file>`), exactly like a double-click. O!Coach never copies into `Songs/` and never edits lazer's database. No map mirrors are built in.

## The osu! API

- Each user signs in with their own OAuth app; O!Coach ships no secret. Tokens and the client secret live in Windows Credential Manager.
- One shared limiter: at most 60 requests a minute, spaced about one a second, and a 60-second rest after any HTTP 429.
- Only single, user-driven lookups (your profile once a day, your top plays, tags for a map you open). No crawling.
- Development and tests never call the live API; they run on fixtures.

## Where not to share it

osu! forum rules ban linking utilities made with generative-AI help, so O!Coach is not to be posted on the osu! forums.
