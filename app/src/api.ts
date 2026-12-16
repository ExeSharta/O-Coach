// Typed wrappers over the Tauri commands. Types come from the Rust contract
// (generated into ./bindings by `cargo test`), so the two sides cannot drift.
// Outside Tauri (plain `npm run dev` in a browser) calls go to demo data, so
// the screens can be reviewed without osu! installed.

import type { AnalysisReady } from "./bindings/AnalysisReady";
import type { ApiStatus } from "./bindings/ApiStatus";
import type { AppError } from "./bindings/AppError";
import type { Client } from "./bindings/Client";
import type { Collection } from "./bindings/Collection";
import type { Cover } from "./bindings/Cover";
import type { DayActivity } from "./bindings/DayActivity";
import type { Goal } from "./bindings/Goal";
import type { Heatmap } from "./bindings/Heatmap";
import type { HeatmapQuery } from "./bindings/HeatmapQuery";
import type { ImportResult } from "./bindings/ImportResult";
import type { Install } from "./bindings/Install";
import type { MapDetail } from "./bindings/MapDetail";
import type { MapList } from "./bindings/MapList";
import type { MapQuery } from "./bindings/MapQuery";
import type { MapSummary } from "./bindings/MapSummary";
import type { NewGoal } from "./bindings/NewGoal";
import type { PickPage } from "./bindings/PickPage";
import type { PlayReport } from "./bindings/PlayReport";
import type { ProgressPoint } from "./bindings/ProgressPoint";
import type { ReplayMeta } from "./bindings/ReplayMeta";
import type { ScorePage } from "./bindings/ScorePage";
import type { ScoreQuery } from "./bindings/ScoreQuery";
import type { Session } from "./bindings/Session";
import type { Settings } from "./bindings/Settings";
import type { SkillProfile } from "./bindings/SkillProfile";
import type { SkillQuery } from "./bindings/SkillQuery";
import type { Streak } from "./bindings/Streak";
import type { TopPlay } from "./bindings/TopPlay";
import type { WeeklyReport } from "./bindings/WeeklyReport";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!inTauri) {
    const { demo } = await import("./demo");
    return demo(cmd, args) as Promise<T>;
  }
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export function isAppError(e: unknown): e is AppError {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}
export function errorText(e: unknown): string {
  return isAppError(e) ? e.message : String(e);
}

/** Minutes east of UTC, for day boundaries in your time zone. */
export const tz = () => -new Date().getTimezoneOffset();

export const api = {
  getSettings: () => call<Settings>("get_settings"),
  setSettings: (settings: Settings) => call<Settings>("set_settings", { settings }),
  getInstalls: () => call<Install[]>("get_installs"),
  setInstallPath: (client: Client, path: string) => call<Install>("set_install_path", { client, path }),
  rescan: () => call<Install[]>("rescan"),

  listMaps: (query: MapQuery) => call<MapList>("list_maps", { query }),
  getMap: (md5: string, mods?: string) => call<MapDetail>("get_map", { md5, mods: mods ?? null }),
  findSimilar: (md5: string, limit = 20) => call<MapSummary[]>("find_similar", { md5, limit }),
  getCover: (key: string) => call<Cover>("get_cover", { key }),
  listCollections: () => call<Collection[]>("list_collections"),
  saveSmartCollection: (name: string, query: string) => call<Collection>("save_smart_collection", { name, query }),
  importOsz: (path: string) => call<ImportResult[]>("import_osz", { path }),

  listScores: (query: ScoreQuery) => call<ScorePage>("list_scores", { query }),
  getReport: (scoreId: string) => call<PlayReport>("get_report", { scoreId }),
  getReplayMeta: (scoreId: string) => call<ReplayMeta>("get_replay_meta", { scoreId }),
  getReplayFrames: async (scoreId: string, fromMs?: number, toMs?: number) => {
    const buf = await call<ArrayBuffer>("get_replay_frames", { scoreId, fromMs: fromMs ?? null, toMs: toMs ?? null });
    return decodeFrames(buf);
  },
  importReplay: (path: string) => call<AnalysisReady>("import_replay", { path }),
  getHeatmap: (query: HeatmapQuery) => call<Heatmap>("get_heatmap", { query }),

  getSkillProfile: () => call<SkillProfile>("get_skill_profile"),
  searchBySkill: (query: SkillQuery) => call<PickPage>("search_by_skill", { query }),

  listSessions: (fromMs: number, toMs: number) => call<Session[]>("list_sessions", { fromMs, toMs }),
  getStreak: () => call<Streak>("get_streak", { tzOffsetMin: tz() }),
  getActivity: (days: number) => call<DayActivity[]>("get_activity", { days, tzOffsetMin: tz() }),
  getWeeklyReport: (dayMs: number) => call<WeeklyReport>("get_weekly_report", { dayMs, tzOffsetMin: tz() }),
  listGoals: () => call<Goal[]>("list_goals", { tzOffsetMin: tz() }),
  addGoal: (goal: NewGoal) => call<Goal>("add_goal", { goal }),
  deleteGoal: (id: number) => call<void>("delete_goal", { id }),
  getProgress: (days: number) => call<ProgressPoint[]>("get_progress", { days, tzOffsetMin: tz() }),

  apiStatus: () => call<ApiStatus>("api_status"),
  apiConfigure: (clientId: string, clientSecret: string) => call<ApiStatus>("api_configure", { clientId, clientSecret }),
  apiSignIn: () => call<ApiStatus>("api_sign_in"),
  apiSignOut: () => call<ApiStatus>("api_sign_out"),
  apiTopPlays: () => call<TopPlay[]>("api_top_plays"),
  apiCommunityTags: (md5: string) => call<string[]>("api_community_tags", { md5 }),
};

export type Frames = { t: Float32Array; x: Float32Array; y: Float32Array; keys: Uint32Array; length: number };

/** Unpacks `f32 t, f32 x, f32 y, u32 keys` little-endian records. */
export function decodeFrames(buf: ArrayBuffer): Frames {
  const n = Math.floor(buf.byteLength / 16);
  const v = new DataView(buf);
  const f: Frames = { t: new Float32Array(n), x: new Float32Array(n), y: new Float32Array(n), keys: new Uint32Array(n), length: n };
  for (let i = 0; i < n; i++) {
    const o = i * 16;
    f.t[i] = v.getFloat32(o, true);
    f.x[i] = v.getFloat32(o + 4, true);
    f.y[i] = v.getFloat32(o + 8, true);
    f.keys[i] = v.getUint32(o + 12, true);
  }
  return f;
}

/** Subscribes to a back-end event; returns an unsubscribe function. */
export async function onEvent<T>(name: string, cb: (payload: T) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<T>(name, (e) => cb(e.payload));
}

/** Local file → URL the web view may load (covers live in the app cache). */
export async function fileUrl(path: string): Promise<string> {
  if (!inTauri) return path;
  const { convertFileSrc } = await import("@tauri-apps/api/core");
  return convertFileSrc(path);
}

export async function pickFolder(title: string): Promise<string | null> {
  if (!inTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ directory: true, title });
  return typeof r === "string" ? r : null;
}

export async function pickFile(title: string, ext: string[]): Promise<string | null> {
  if (!inTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ title, filters: [{ name: ext.join(", "), extensions: ext }] });
  return typeof r === "string" ? r : null;
}
