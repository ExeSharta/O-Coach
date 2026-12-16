# Architecture

```
 osu!stable files ─┐                         ┌─ osu! API v2 (your account, ≤60/min)
 (read-only)       │                         │
 lazer realm copy ─┤  ocoach-readers         │  ocoach-api
 (via lazer-export)┘        │                │       │
                            ▼                ▼       ▼
                     ocoach-analysis ──► ocoach-core ◄── ocoach-store (SQLite, O!Coach's own)
                                              │
                                   Tauri commands + events
                                              │
                                      React screens (app/src)
```

`ocoach-core::Core` is UI-agnostic: the Tauri app and the `ocoach` CLI both drive it. Every type that crosses to the UI lives in `crates/ocoach-core/src/contract.rs` and derives `ts_rs::TS`; `cargo test` writes them to `app/src/bindings/`.

## Library sync

- **stable**: `osu!.db` (versions up to 20250107, where star-rating pairs became floats), `scores.db`, `collection.db`, and every `.osr` in `Data/r` and `Replays` (indexed by reading the first 64 KB of each). A replay with no `scores.db` entry yet (stable writes it on exit) still becomes a score. Brand-new maps that `osu!.db` doesn't list yet are found by hashing `.osu` files in recently changed `Songs` folders.
- **lazer**: `client.realm` is copied to the cache, `lazer-export` reads the copy and prints JSON (format 1: beatmaps, scores, collections). Replays and `.osu` files are read from lazer's hashed `files/` store.
- Scans are idempotent. The watcher (`notify`) imports a new replay within a second or two (retrying while the file is still being written) and rescans after `osu!.db` or the realm changes (20 s / 15 s debounce).

Score ids: `stable:<replay md5>` or `lazer:<score guid>`. File references: `file:<path>` or `lazer:<sha256>`.

## Replay analysis (engine v1)

- Difficulty: HR ×1.4 AR/OD/HP and ×1.3 CS (capped at 10), EZ ×0.5; DT/HT change the clock rate. Radius `54.4 − 4.48·CS`. Hit windows 300/100/50 = `80−6·OD`, `140−8·OD`, `200−10·OD` ms.
- Objects come from rosu-map (slider ticks, repeats, tails), with stacking (stack leniency) and HR's vertical flip.
- Judging follows stable: one press judges the earliest unjudged object; pressing a later note while an earlier one is still hittable is **note lock**. Lazer replays use lazer's 400 ms early-miss window. Sliders score by head + ticks + repeats + tail with the 2.4× follow circle; a missed head, tick or repeat is a slider break. Spinners count as 300s.
- Each play records whether the judged 300/100/50/miss counts match the client's own counts (`judged_match`); the report says "approximate timing" when they differ.
- UR = 10 × standard deviation of hit offsets (`ur_converted` divides by the clock rate). Local UR uses the 10 objects on either side.
- Causes: a miss with the cursor past the circle along the direction of travel is *overshoot*, short of it *undershoot*, sideways *off target*; a press outside the window is *early*/*late*; cursor on the circle with no press is *no tap*; neither is *skipped*. 100s and 50s get early/late.
- Aim heatmap: every press, as an offset from the note divided by the radius and rotated so the direction of travel points right. 32×32 grid over ±1.6 radii, plus up to 2000 raw points.
- Pattern labels from the map: *stream* (5+ notes at ≤ 1/4 beat), *burst* (3–4), *jump* (≤ 1/2 beat and > 2.5 radii apart), *slider*, *spinner*, *rhythm change*. Map tags (streams, speed streams, spaced streams, bursts, jumps, wide jumps, sliders, rhythm changes, high/low AR, stamina) come from their shares; each has a confidence 0–1.
- pp and star rating: rosu-pp 4 (lazer's current pp; stable plays are calculated in classic/legacy mode).

## Coaching formulas

All are heuristics over your last N analysed plays (setting `weakness_window`, default 50), shown with their evidence.

- *Clean play quality* = accuracy mapped 80–100 % → 0–1, times (1 − 10 × miss rate).
- *Comfort level* of a dimension = 75th percentile over clean plays (quality ≥ 0.6).
- **aim** = comfort aim-stars / 4 × 85 + 15 % of jump success; **speed** = comfort speed-stars / 3.5 × 85 + 15 % of stream success; **stamina** from clean plays over 3 minutes and stream success; **reading** = comfort AR mapped 7–11 → 0–85 + 15 % of rhythm-change success; **accuracy** = (250 − UR) / 1.8; **tech** = 70 % slider success + 30 % slider breaks per play.
  Pattern *success* = 100 − 2000 × mistake rate (a 5 % mistake rate scores 0).
- **Weaknesses**: patterns whose mistake rate is ≥ 1.3× your overall rate (with ≥ 5 mistakes), a mean early/late bias of 6 ms or more, and overshoot/undershoot when aim causes outnumber timing causes 2:1. Each comes with a drill query.
- **Picks / fit %** = 60 % × average confidence of the asked tags + 40 % × closeness to the middle of the star range.
- **Sessions** split after `session_gap_minutes` (default 30). *Warm-up* ends at the first play whose UR is within 10 % of the session's settled level (median of the second half). *UR rising* = last third ≥ 12 % above the best third.
- A skill snapshot is saved at most once a day for the radar's "before" line.

## UI contract

Commands (Tauri, camelCase arguments): settings and installs (`get_settings`, `set_settings`, `get_installs`, `set_install_path`, `rescan`), library (`list_maps`, `get_map`, `find_similar`, `get_cover`, `list_collections`, `save_smart_collection`, `import_osz`), plays (`list_scores`, `get_report`, `get_replay_meta`, `get_replay_frames` → raw 16-byte records, `import_replay`, `get_heatmap`), coaching (`get_skill_profile`, `search_by_skill`), sessions (`list_sessions`, `get_streak`, `get_activity`, `get_weekly_report`, `list_goals`, `add_goal`, `delete_goal`, `get_progress`), API (`api_status`, `api_configure`, `api_sign_in`, `api_sign_out`, `api_top_plays`, `api_community_tags`).

Events: `scan_progress`, `new_score`, `analysis_ready`, `api_budget`, `library_changed`, `settings_changed`, `import_progress`.

Errors reach the UI as `{ code, message }` with a fixed set of codes (`ErrorCode`).

Search syntax (`list_maps`): `stars>5 ar>=9 bpm<200 length<3:00 od=9 tag=streams status=ranked played=no days<7 acc>=98 rank=S client=lazer` plus free text (title, artist, mapper, difficulty, tags). Values are always bound parameters; errors carry byte spans so the UI can point at them.

## Database

`ocoach.db` in the app data folder (WAL). Migrations run in order using `PRAGMA user_version`; before migrating, the old file is backed up as `ocoach.db.v<N>.bak`. Tables: `setting`, `install`, `beatmap`, `map_attrs`, `map_tag`, `score`, `analysis` (with the full analysis JSON and engine version, re-run when the engine changes), `aim_point`, `mistake`, `session`, `goal`, `profile_snapshot`, `skill_snapshot`, `collection`, `collection_item`, `api_cache`, `import_job`.

## Tests

`cargo test --workspace`: parsers for every database version, replay decoding (stable and lazer headers), judging edge cases, stacking, heatmap rotation, patterns, pp, the rate limiter under paused time, the OAuth callback server, query compilation, sessions/streaks/goals, skill profile, an end-to-end run on a fake stable install (scan → analyse → report → replay frames → heatmap → sessions → picks → new replay import, with the game folder checked unchanged), and the safety test.
