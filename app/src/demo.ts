// Demo data for reviewing the UI in a plain browser (`npm run dev`).
// Never used inside the app. Names are made up, as in the design canvas.

import type { MapSummary } from "./bindings/MapSummary";
import type { ScoreSummary } from "./bindings/ScoreSummary";
import type { Settings } from "./bindings/Settings";

const now = Date.now();
const MAPS: [string, string, string, number, number, number, string][] = [
  ["Neon Skyline", "Kaito Lane", "Expert", 5.84, 192, 192, "A"],
  ["Paper Lanterns", "Mirae", "Insane", 5.12, 174, 168, "S"],
  ["Vector Rain", "Lumen Theory", "Extra", 6.31, 210, 245, "B"],
  ["Night Drive", "Halcyon Loop", "Hard", 4.4, 160, 141, "SS"],
  ["Glass Garden", "Ivy Arden", "Expert", 5.55, 185, 220, "A"],
  ["Quiet Static", "North Signal", "Insane", 4.98, 170, 118, "S"],
  ["Afterimage", "Sora Vale", "Extra", 6.72, 222, 213, "C"],
  ["Crimson Hour", "Red Meridian", "Expert", 5.9, 200, 175, ""],
  ["Low Orbit", "Satellite Choir", "Insane", 5.2, 178, 260, "A"],
  ["Tidal Code", "Wavefold", "Expert", 5.66, 188, 181, "B"],
  ["Starling", "Mira Okoye", "Hard", 4.62, 150, 130, "S"],
  ["Echo Chamber", "Parallel Ten", "Extra", 6.05, 205, 228, ""],
];
const TAGS = [["jumps"], ["streams", "stamina"], ["streams", "speed streams"], ["jumps", "rhythm changes"], ["jumps", "sliders"], ["bursts"], ["wide jumps", "high ar"], ["streams"], ["jumps", "high ar"], ["sliders"], ["jumps"], ["streams", "stamina"]];

const md5 = (i: number) => (i + 1).toString(16).padStart(32, "a");
const maps: MapSummary[] = MAPS.map(([title, artist, version, stars, bpm, len, grade], i) => ({
  md5: md5(i), set_id: 1000 + i, beatmap_id: 5000 + i, title, artist, mapper: "Sample Mapper", version, status: "ranked",
  stars, ar: 9 + (i % 4) * 0.2, cs: 4 + (i % 3) * 0.2, od: 8.5, hp: 6, bpm, length_ms: len * 1000,
  best_grade: grade || null, best_pp: grade ? Math.round(stars * 48) : null, play_count: grade ? 3 + i : 0,
  in_stable: true, in_lazer: i % 3 !== 0, tags: TAGS[i], cover_key: md5(i),
}));
const score = (i: number, ago: number, acc: number, miss: number): ScoreSummary => ({
  id: `stable:demo${i}`, client: "stable", beatmap_md5: maps[i % maps.length].md5, title: maps[i % maps.length].title,
  version: maps[i % maps.length].version, artist: maps[i % maps.length].artist, played_at: now - ago, mods: i % 2 ? "HD" : "NM",
  accuracy: acc, grade: acc > 98 && !miss ? "S" : "A", max_combo: 800 - miss * 120, misses: miss, pp: 180 + i * 9,
  ur: 88 + (i % 5) * 4, stars: maps[i % maps.length].stars, has_replay: true, analyzed: true,
});
const scores = Array.from({ length: 14 }, (_, i) => score(i, i * 7 * 60_000 + (i > 8 ? 86_400_000 : 0), 96 + (i % 4) * 0.7, i % 3));
let settings: Settings = { add_target: "both", pp_mode: "stable", post_play_popup: true, break_reminder_minutes: 60, accent: "#FF5C93", stable_path: null, lazer_path: null, session_gap_minutes: 30, weakness_window: 50 };
const rnd = (s: number) => { const x = Math.sin(s * 9301 + 49297) * 233280; return x - Math.floor(x); };

function report(id: string) {
  const s = scores.find((x) => x.id === id) ?? scores[0];
  const counts = { n300: 1167, n100: 14, n50: 0, miss: 3 };
  const hist = Array.from({ length: 41 }, (_, i) => Math.round(120 * Math.exp(-(((i - 19.5) / 6) ** 2))));
  const mistakes = [
    { object_index: 410, time_ms: 102_318, kind: "miss", offset_ms: 18, cause: "late", pattern: "jump", jump_px: 340, cursor_speed: 2.9, local_ur: 131 },
    { object_index: 433, time_ms: 104_600, kind: "100", offset_ms: -31, cause: "early", pattern: "burst", jump_px: 60, cursor_speed: 0.8, local_ur: 118 },
    { object_index: 451, time_ms: 107_900, kind: "miss", offset_ms: null, cause: "overshoot", pattern: "jump", jump_px: 310, cursor_speed: 3.4, local_ur: 125 },
    { object_index: 470, time_ms: 113_000, kind: "miss", offset_ms: 22, cause: "late", pattern: "jump", jump_px: 290, cursor_speed: 2.6, local_ur: 140 },
    { object_index: 612, time_ms: 151_400, kind: "slider_break", offset_ms: null, cause: "slider_left_follow", pattern: "slider", jump_px: 120, cursor_speed: 1.9, local_ur: 99 },
    { object_index: 120, time_ms: 41_200, kind: "100", offset_ms: 29, cause: "late", pattern: "stream", jump_px: 40, cursor_speed: 0.6, local_ur: 104 },
  ];
  const n = 48;
  return {
    score: s, client: "stable", mods: "HD", rate: 1, ar: 9.6, od: 9, cs: 4.2, bpm: 192, stars: 5.84, grade: "A", accuracy: 97.82,
    personal_rank: 4, deltas: { accuracy: 0.6, ur: -2.1 }, best_ur_on_map: 88.1, ur: 92.4, ur_converted: 92.4, mean_offset_ms: -3.1,
    hit_error_histogram: { start_ms: -41, bin_ms: 2, counts: hist }, counts, judged_match: true, slider_breaks: 1,
    mistakes, cause_summary: [{ cause: "late", count: 3 }, { cause: "overshoot", count: 1 }, { cause: "early", count: 1 }],
    pattern_mistakes: [{ pattern: "jump", count: 3 }, { pattern: "burst", count: 1 }],
    pp: 287, if_fc_pp: 312,
    strains: { section_ms: 4000, aim: Array.from({ length: n }, (_, i) => 120 + 160 * rnd(i) + (i > 24 && i < 30 ? 160 : 0)), speed: Array.from({ length: n }, (_, i) => 80 + 120 * rnd(i + 99)) },
    sections: [{ start_ms: 102_000, end_ms: 118_000, pattern: "jump", objects: 64 }],
    fixes: [
      { title: "Late on back-and-forth jumps", detail: "2 of 3 misses. Your cursor arrives about 18 ms after the circle on jumps wider than 300 px.", drill: { skill: "jumps", stars_min: 4.6, stars_max: 5.2, bpm_min: null, bpm_max: null, mods: null, tags: ["jumps"], auto: false, page: { cursor: null, limit: null } } },
      { title: "Rushing the 1/4 bursts", detail: "Bursts start 9 ms early on average, then drift late. That gave 6 of your 100s.", drill: { skill: "bursts", stars_min: 4.6, stars_max: 5.4, bpm_min: 180, bpm_max: 200, mods: null, tags: ["bursts"], auto: false, page: { cursor: null, limit: null } } },
      { title: "Hold your sliders", detail: "1 slider break, at 2:31. Your cursor leaves the follow circle on short kick sliders.", drill: { skill: "sliders", stars_min: 4.6, stars_max: 5.4, bpm_min: null, bpm_max: null, mods: null, tags: ["sliders"], auto: false, page: { cursor: null, limit: null } } },
    ],
  };
}

function heatmap() {
  const points = Array.from({ length: 400 }, (_, i) => ({
    dx: (rnd(i) + rnd(i + 7) - 1) * 0.7 - 0.12, dy: (rnd(i + 3) + rnd(i + 11) - 1) * 0.6 + 0.08,
    judgement: rnd(i + 5) > 0.93 ? "miss" : rnd(i + 5) > 0.8 ? "ok" : "great", jump_px: 150 + rnd(i + 13) * 300,
  }));
  return { grid_size: 32, extent: 1.6, grid: [], samples: points.length, mean_dx: -0.12, mean_dy: 0.08, points };
}

function replayMeta(id: string) {
  const objects = Array.from({ length: 60 }, (_, i) => ({
    object_index: i, kind: i % 7 === 3 ? "slider" : "circle", time_ms: 100_000 + i * 156,
    x: 256 + Math.cos(i * 1.3) * (120 + (i % 4) * 30), y: 192 + Math.sin(i * 1.3) * (90 + (i % 3) * 20),
    judgement: i === 15 || i === 50 ? "miss" : i === 30 ? "ok" : "great", offset_ms: (rnd(i) - 0.5) * 30,
    cause: i === 15 ? "late" : i === 50 ? "overshoot" : null, slider_break: false, pattern: i % 5 < 2 ? "jump" : "stream",
  }));
  return { score_id: id, duration_ms: 192_000, frame_count: 2000, radius: 54.4 - 4.48 * 4.2, hard_rock: false, objects, mistakes: report(id).mistakes };
}

function frames(): ArrayBuffer {
  const m = replayMeta("x").objects;
  const n = 2000;
  const buf = new ArrayBuffer(n * 16);
  const v = new DataView(buf);
  for (let i = 0; i < n; i++) {
    const t = 99_000 + i * 6;
    const k = Math.min(m.length - 1, Math.max(0, Math.floor((t - 100_000) / 156)));
    const a = m[k], b = m[Math.min(m.length - 1, k + 1)];
    const f = Math.max(0, Math.min(1, (t - a.time_ms) / 156));
    v.setFloat32(i * 16, t, true);
    v.setFloat32(i * 16 + 4, a.x + (b.x - a.x) * f + (rnd(i) - 0.5) * 6, true);
    v.setFloat32(i * 16 + 8, a.y + (b.y - a.y) * f + (rnd(i + 1) - 0.5) * 6, true);
    v.setUint32(i * 16 + 12, Math.abs(t - a.time_ms) < 30 ? (k % 2 ? 8 : 4) : 0, true);
  }
  return buf;
}

const DAY = 86_400_000;
export async function demo(cmd: string, args: any = {}): Promise<unknown> {
  await new Promise((r) => setTimeout(r, 120));
  switch (cmd) {
    case "get_settings": return settings;
    case "set_settings": settings = args.settings; return settings;
    case "get_installs":
    case "rescan":
      return [
        { client: "stable", path: "C:\\Users\\you\\AppData\\Local\\osu!", status: "ok", detail: null, last_scan_at: now - 60_000, maps: 1240, scores: 2148 },
        { client: "lazer", path: "C:\\Users\\you\\AppData\\Roaming\\osu", status: "ok", detail: null, last_scan_at: now - 60_000, maps: 812, scores: 655 },
      ];
    case "list_maps": {
      const t = (args.query.text as string).toLowerCase().trim();
      const items = maps.filter((m) => !t || t.split(/\s+/).every((w) => w.includes("=") || w.includes(">") || w.includes("<") || `${m.title} ${m.artist} ${m.tags.join(" ")}`.toLowerCase().includes(w)));
      return { page: { items, next_cursor: null, total: items.length }, facets: [{ key: "tag=jumps", label: "jumps", count: 6 }, { key: "tag=streams", label: "streams", count: 4 }], query_errors: [] };
    }
    case "get_map": {
      const m = maps.find((x) => x.md5 === args.md5) ?? maps[0];
      return {
        summary: m, attrs: { stars: (m.stars ?? 5), aim: (m.stars ?? 5) / 2, speed: (m.stars ?? 5) / 2.2, slider_factor: 0.98, speed_note_count: 300, max_combo: 1210, ar: m.ar, od: m.od, cs: m.cs, hp: m.hp, n_circles: 700, n_sliders: 280, n_spinners: 2 },
        tags: m.tags.map((tag) => ({ tag, confidence: 0.8 })), sections: [], hardest_section: { start_ms: 102_000, end_ms: 118_000, pattern: "jump", objects: 64 },
        density: Array.from({ length: 60 }, (_, i) => ({ time_ms: i * 3000, objects_per_sec: 3 + 4 * rnd(i) + (i > 33 && i < 40 ? 3 : 0) })),
        strains: report("").strains, pp_table: [95, 97, 98, 99, 100].map((a, i) => ({ accuracy: a, pp: Math.round((m.stars ?? 5) * 41 + i * 14) })),
        scores: scores.filter((s) => s.beatmap_md5 === m.md5),
      };
    }
    case "find_similar": return maps.slice(1, 6);
    case "get_cover": throw { code: "not_found", message: "demo has no covers" };
    case "list_collections": return [{ id: 1, name: "Warm-up set", source: "ocoach", smart_query: "stars<4.8 tag=streams", size: 18 }];
    case "save_smart_collection": return { id: 2, name: args.name, source: "ocoach", smart_query: args.query, size: 0 };
    case "import_osz": return [{ path: args.path, target: "stable", started: true, detail: "Sent to osu!stable." }];
    case "list_scores": return { items: scores, next_cursor: null, total: scores.length };
    case "get_report": return report(args.scoreId);
    case "get_replay_meta": return replayMeta(args.scoreId);
    case "get_replay_frames": return frames();
    case "get_heatmap": return heatmap();
    case "get_skill_profile":
      return {
        plays_used: 50, avg_ur: 96.8, mean_bias_ms: -2.4, slider_breaks_per_play: 0.8, misses_per_play: 2.1, comfort_stars: 5.3, previous_taken_at: now - 30 * DAY,
        axes: [["aim", 78, 70], ["speed", 55, 50], ["stamina", 48, 47], ["reading", 70, 62], ["accuracy", 82, 76], ["tech", 42, 40]].map(([axis, value, previous]) => ({ axis, value, previous, delta: (value as number) - (previous as number) })),
        weaknesses: report("").fixes.map((f, i) => ({ axis: ["tech", "stamina", "aim"][i], title: ["Tech and slider control", "Stamina past 2 minutes", "Late on wide jumps"][i], evidence: f.detail, drill: f.drill })),
      };
    case "search_by_skill":
      return { items: maps.slice(0, 6).map((map, i) => ({ map, fit: 94 - i * 3, reason: `${map.tags[0]} at ${(map.stars ?? 5)}★`, pp_ss: Math.round((map.stars ?? 5) * 52), pp_98: Math.round((map.stars ?? 5) * 45) })), next_cursor: null, total: 6, resolved: args.query };
    case "list_sessions":
      return [0, 1, 3, 4].map((d, i) => ({
        id: i + 1, start_at: now - d * DAY - 72 * 60_000, end_at: now - d * DAY, warmup_end_at: now - d * DAY - 55 * 60_000,
        plays: scores.slice(0, 11 - i * 2).map((s, j) => ({ score_id: s.id, played_at: now - d * DAY - (72 - j * 7) * 60_000, title: s.title, accuracy: s.accuracy, ur: 110 - j * 2 + (j > 8 ? 9 : 0), misses: s.misses })),
        avg_ur: 98.9 + i * 2, avg_accuracy: 97.4 - i * 0.2, ur_rising: i === 0,
      }));
    case "get_streak": return { current_days: 12, longest_days: 23, played_today: true };
    case "get_activity": return Array.from({ length: args.days }, (_, i) => ({ date: new Date(now - (args.days - 1 - i) * DAY).toISOString().slice(0, 10), plays: Math.floor(rnd(i) * 14) * (rnd(i + 50) > 0.25 ? 1 : 0) }));
    case "get_weekly_report": return { week_start: new Date(now - 3 * DAY).toISOString().slice(0, 10), plays: 61, practice_minutes: 418, avg_ur: 98.2, avg_accuracy: 97.3, best_play: scores[2], top_cause: "late" };
    case "list_goals": return [
      { id: 1, kind: "plays", target: 60, unit: "plays", period: "week", current: 41, done: false },
      { id: 2, kind: "ur_below", target: 95, unit: "UR", period: "week", current: 98.2, done: false },
      { id: 3, kind: "practice_days", target: 6, unit: "days", period: "week", current: 6, done: true },
    ];
    case "add_goal": return { id: 9, ...args.goal, unit: "", current: 0, done: false };
    case "delete_goal": return null;
    case "get_progress":
      return Array.from({ length: args.days }, (_, i) => ({ date: new Date(now - (args.days - 1 - i) * DAY).toISOString().slice(0, 10), pp: 5120 + i * (932 / args.days) + rnd(i) * 20, global_rank: 25640 - i * (7210 / args.days), accuracy: 96.2 + i * (1.1 / args.days), play_count: 1700 + i * 5, avg_ur: 104 - i * 0.08 + rnd(i) * 6, plays: Math.floor(rnd(i) * 12) }));
    case "api_status": return { configured: true, signed_in: true, username: "you", user_id: 1, budget: { used_last_minute: 3, limit_per_minute: 60, resting_ms: null } };
    case "api_configure": case "api_sign_in": case "api_sign_out": return demo("api_status");
    case "api_top_plays": return scores.slice(0, 5).map((s, i) => ({ score_id: i, beatmap_id: i, title: s.title, version: s.version, pp: 402 - i * 12, accuracy: s.accuracy, mods: s.mods, rank: s.grade, ended_at: new Date(now - i * 5 * DAY).toISOString() }));
    case "api_community_tags": return ["aim/jump", "streams"];
    default: throw { code: "internal", message: `demo: no handler for ${cmd}` };
  }
}
