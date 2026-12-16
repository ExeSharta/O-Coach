import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../api";
import type { MapSummary } from "../bindings/MapSummary";
import type { SkillQuery } from "../bindings/SkillQuery";
import { Cover, Empty, ErrorBox, Seg, Toggle, fmtLen } from "../components/ui";
import { emptySkillQuery, useNav } from "../nav";

// Skill groups → the tags O!Coach computes for each map.
const GROUPS: [string, [string, string][]][] = [
  ["Aim", [["Jumps", "jumps"], ["Big jumps", "wide jumps"]]],
  ["Tapping and streams", [["Streams", "streams"], ["Speed streams", "speed streams"], ["Spaced streams", "spaced streams"], ["Bursts", "bursts"], ["Stamina", "stamina"]]],
  ["Tech and reading", [["Sliders", "sliders"], ["Rhythm reading", "rhythm changes"], ["High AR", "high ar"], ["Low AR", "low ar"]]],
];

export default function SkillSearch({ query, similarTo }: { query?: SkillQuery; similarTo?: string }) {
  const [mode, setMode] = useState<"skill" | "similar">(similarTo ? "similar" : "skill");
  useEffect(() => setMode(similarTo ? "similar" : "skill"), [similarTo]);
  return (
    <div className="page">
      <header className="spread" style={{ paddingTop: 6 }}>
        <div>
          <div className="eyebrow">Finds maps in your own library · play them from osu! as usual</div>
          <h1 className="h1">Skill search</h1>
        </div>
        <Seg label="Mode" value={mode} onChange={setMode} options={[["skill", "By skill"], ["similar", "Similar maps"]]} />
      </header>
      {mode === "skill" ? <BySkill initial={query} /> : <Similar md5={similarTo} />}
    </div>
  );
}

function BySkill({ initial }: { initial?: SkillQuery }) {
  const [q, setQ] = useState<SkillQuery>(initial ?? emptySkillQuery());
  useEffect(() => { if (initial) setQ(initial); }, [initial]);
  const [sort, setSort] = useState<"fit" | "pp">("fit");
  const r = useQuery({ queryKey: ["skill", q], queryFn: () => api.searchBySkill(q), placeholderData: (p) => p });
  const tag = q.tags[0] ?? null;
  const set = (patch: Partial<SkillQuery>) => setQ((x) => ({ ...x, ...patch, page: { cursor: 0, limit: 30 } }));
  const items = (r.data?.items ?? []).slice().sort((a, b) => (sort === "pp" ? (b.pp_98 ?? 0) - (a.pp_98 ?? 0) : b.fit - a.fit));
  const res = r.data?.resolved;
  const num = (v: string) => (v.trim() === "" ? null : Number(v));

  return (
    <div className="grid" style={{ gridTemplateColumns: "340px minmax(0, 1fr)", alignItems: "start" }}>
      <aside className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 14, position: "sticky", top: 0 }}>
        <div className="spread" style={{ flexWrap: "nowrap" }}>
          <div><div style={{ fontWeight: 600 }}>Auto mode</div><div className="muted" style={{ fontSize: 13 }}>Fill skill and level from your weakness profile.</div></div>
          <Toggle label="Auto mode" on={q.auto} onChange={(auto) => set({ auto })} />
        </div>
        <div>
          <div className="stat-label">Stars</div>
          <div className="row" style={{ flexWrap: "nowrap" }}>
            <input className="field num" inputMode="decimal" placeholder="min" value={q.stars_min ?? ""} onChange={(e) => set({ stars_min: num(e.target.value) })} />
            <span className="dim">–</span>
            <input className="field num" inputMode="decimal" placeholder="max" value={q.stars_max ?? ""} onChange={(e) => set({ stars_max: num(e.target.value) })} />
          </div>
        </div>
        <div>
          <div className="stat-label">BPM</div>
          <div className="row" style={{ flexWrap: "nowrap" }}>
            <input className="field num" inputMode="numeric" placeholder="min" value={q.bpm_min ?? ""} onChange={(e) => set({ bpm_min: num(e.target.value) })} />
            <span className="dim">–</span>
            <input className="field num" inputMode="numeric" placeholder="max" value={q.bpm_max ?? ""} onChange={(e) => set({ bpm_max: num(e.target.value) })} />
          </div>
        </div>
        <div>
          <div className="stat-label" style={{ marginBottom: 6 }}>Mods for pp</div>
          <Seg label="Mods" value={q.mods ?? ""} onChange={(m) => set({ mods: m || null })} options={[["", "No mods"], ["DT", "DT"], ["HR", "HR"], ["HD", "HD"]]} />
        </div>
        {GROUPS.map(([g, opts]) => (
          <div key={g}>
            <div className="stat-label" style={{ marginBottom: 6 }}>{g}</div>
            <div className="row" style={{ gap: 6 }}>
              {opts.map(([label, t]) => <button key={t} className={`chip ${tag === t ? "on" : ""}`} onClick={() => set({ tags: tag === t ? [] : [t], skill: tag === t ? null : t })}>{label}</button>)}
            </div>
          </div>
        ))}
      </aside>
      <section style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div className="spread">
          <div>
            <div className="h2 num">{r.data ? `${r.data.total.toLocaleString()} maps` : "Searching…"}</div>
            <div className="muted" style={{ fontSize: 13 }}>
              {res ? `for ${res.skill ?? "any skill"}${res.stars_min != null || res.stars_max != null ? ` at ${res.stars_min?.toFixed(1) ?? "0"}–${res.stars_max?.toFixed(1) ?? "∞"}★` : ""}` : ""}
            </div>
          </div>
          <Seg label="Sort" value={sort} onChange={setSort} options={[["fit", "Best fit"], ["pp", "pp"]]} />
        </div>
        {r.isError && <ErrorBox error={r.error} />}
        {r.isSuccess && items.length === 0 && <Empty title="No maps fit">Widen the star range, or pick another skill. Only maps in your library are searched.</Empty>}
        {items.map((p) => <PickRow key={p.map.md5} m={p.map} fit={p.fit} ss={p.pp_ss} p98={p.pp_98} />)}
      </section>
    </div>
  );
}

function PickRow({ m, fit, ss, p98 }: { m: MapSummary; fit?: number; ss?: number | null; p98?: number | null }) {
  const nav = useNav();
  return (
    <article className="glass" style={{ display: "grid", gridTemplateColumns: "72px 180px minmax(0, 1fr) auto", alignItems: "center", gap: 16, padding: 12, borderRadius: 22 }}>
      <div style={{ textAlign: "center" }}>
        {fit != null ? <><div className="num" style={{ fontSize: 22, fontWeight: 700, color: "var(--pink)" }}>{fit}%</div><div className="dim" style={{ fontSize: 12 }}>fit</div></> : <div className="num" style={{ color: "var(--yellow)", fontWeight: 700 }}>{m.stars?.toFixed(2)}★</div>}
      </div>
      <div style={{ borderRadius: 14, overflow: "hidden" }}><Cover md5={m.cover_key} /></div>
      <div style={{ minWidth: 0, display: "flex", flexDirection: "column", gap: 6 }}>
        <div className="ellipsis"><b style={{ fontSize: 15 }}>{m.title}</b> <span className="muted">[{m.version}]</span></div>
        <div className="muted ellipsis" style={{ fontSize: 13 }}>{m.artist} · {m.stars?.toFixed(2) ?? "?"}★ · {m.status}</div>
        <div className="row" style={{ gap: 6 }}>
          {m.tags.map((t) => <span key={t} className="pill" style={{ color: "var(--cyan)" }}>{t}</span>)}
          {([["AR", m.ar], ["CS", m.cs], ["OD", m.od], ["BPM", Math.round(m.bpm)]] as const).map(([k, v]) => <span key={k} className="pill"><span className="dim">{k}</span> {Math.round(Number(v) * 10) / 10}</span>)}
          <span className="pill"><span className="dim">Len</span> {fmtLen(m.length_ms)}</span>
        </div>
      </div>
      <div style={{ textAlign: "right", display: "flex", flexDirection: "column", gap: 6, alignItems: "flex-end" }}>
        {ss != null && <div className="num" style={{ fontSize: 13 }}><span className="dim">SS</span> <b>{Math.round(ss)}</b> · <span className="dim">98%</span> <b>{Math.round(p98 ?? 0)}</b> pp</div>}
        <button className="btn small" onClick={() => nav({ page: "library", md5: m.md5 })}>Show in library</button>
      </div>
    </article>
  );
}

function Similar({ md5 }: { md5?: string }) {
  const base = useQuery({ queryKey: ["map", md5, ""], queryFn: () => api.getMap(md5!, ""), enabled: !!md5 });
  const r = useQuery({ queryKey: ["similar", md5], queryFn: () => api.findSimilar(md5!, 30), enabled: !!md5 });
  if (!md5) return <Empty title="Pick a map first">Open a map in the Library and press “Similar maps”.</Empty>;
  return (
    <section style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      {base.data && <div className="muted">Maps shaped like <b style={{ color: "var(--text)" }}>{base.data.summary.title} [{base.data.summary.version}]</b>: same skill tags, close stars, BPM and AR.</div>}
      {r.isError && <ErrorBox error={r.error} />}
      {r.isSuccess && r.data.length === 0 && <Empty title="Nothing close enough">Your library has no map within 0.6★, 15% BPM and 1 AR of this one.</Empty>}
      {r.data?.map((m) => <PickRow key={m.md5} m={m} />)}
    </section>
  );
}
