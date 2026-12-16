import { useQuery } from "@tanstack/react-query";
import { api } from "../api";
import { HitError, Timeline } from "../components/charts";
import { Empty, ErrorBox, Grade, Stat, causeText, fmtAgo, fmtLen, fmtNum, kindColor, kindText } from "../components/ui";
import { useNav } from "../nav";

/** Post-play report. Without an id it shows your most recent play with a replay. */
export default function Report({ scoreId }: { scoreId?: string }) {
  const nav = useNav();
  const latest = useQuery({
    queryKey: ["latest-score"],
    queryFn: async () => (await api.listScores({ beatmap_md5: null, from_ms: null, to_ms: null, client: null, page: { cursor: 0, limit: 20 } })).items.find((s) => s.has_replay),
    enabled: !scoreId,
  });
  const id = scoreId ?? latest.data?.id;
  const r = useQuery({ queryKey: ["report", id], queryFn: () => api.getReport(id!), enabled: !!id });

  if (!scoreId && latest.isSuccess && !latest.data) return <div className="page"><Empty title="No plays with a replay yet">Pass a map in osu! and the report shows up here on its own.</Empty></div>;
  if (r.isError) return <div className="page"><ErrorBox error={r.error} /></div>;
  if (!r.data) return <div className="page"><div className="glass panel" style={{ height: 200 }} /></div>;
  const d = r.data;
  const s = d.score;
  const strains = d.strains.aim.map((a, i) => a + (d.strains.speed[i] ?? 0));
  const duration = Math.max(d.strains.section_ms * d.strains.aim.length, ...d.mistakes.map((m) => m.time_ms + 1000));
  const hits = d.counts.n300 + d.counts.n100 + d.counts.n50;
  const misses = d.mistakes.filter((m) => m.kind === "miss");
  const missNote = misses.length && misses.every((m) => d.sections.some((x) => m.time_ms >= x.start_ms && m.time_ms <= x.end_ms))
    ? `All in ${fmtLen(d.sections[0].start_ms)}–${fmtLen(d.sections[0].end_ms)}` : misses.length ? `First at ${fmtLen(misses[0].time_ms)}` : "Full combo on notes";
  const delta = (v: number | null, unit: string) => v == null ? undefined : `${v > 0 ? "+" : ""}${v.toFixed(1)}${unit} vs your average`;

  return (
    <div className="page">
      <header className="spread" style={{ paddingTop: 6 }}>
        <div>
          <div className="eyebrow">Post-play report · {fmtAgo(s.played_at)}</div>
          <h1 className="h1">{s.artist} – {s.title} <span className="muted" style={{ fontWeight: 600 }}>[{s.version}]</span></h1>
          <div className="row" style={{ gap: 6, marginTop: 8 }}>
            {d.mods !== "NM" && <span className="pill" style={{ color: "var(--pink)" }}>{d.mods}</span>}
            <span className="pill" style={{ color: "var(--yellow)" }}>{d.stars.toFixed(2)}★</span>
            <span className="pill">AR {fmtNum(d.ar, 1)}</span>
            <span className="pill">OD {fmtNum(d.od, 1)}</span>
            <span className="pill">{Math.round(d.bpm)} BPM</span>
            <span className="pill">osu!{d.client}</span>
            {!d.judged_match && <span className="pill" title="O!Coach's judgement differs slightly from the client's counts on this play; the client's numbers are shown.">approximate timing</span>}
          </div>
        </div>
        <div className="glass row" style={{ padding: "12px 16px", borderRadius: 20 }}>
          <Grade g={d.grade} size={48} />
          <div><div className="stat-label">Rank</div><div style={{ fontWeight: 700 }}>#{d.personal_rank} personal best</div></div>
        </div>
      </header>

      <div className="grid g4">
        <Stat label="Accuracy" value={d.accuracy.toFixed(2)} unit="%" note={delta(d.deltas.accuracy, "")} noteClass={d.deltas.accuracy != null && d.deltas.accuracy >= 0 ? "up" : "down"} />
        <Stat label="Unstable rate" value={fmtNum(d.ur_converted ?? d.ur, 1)} unit="UR" note={d.best_ur_on_map != null ? `Best on this map: ${d.best_ur_on_map.toFixed(1)}` : undefined} />
        <Stat label="Misses" value={d.counts.miss} note={missNote} />
        <Stat label="Performance" value={Math.round(d.pp)} unit="pp" note={d.if_fc_pp > d.pp + 0.5 ? `If FC: ${Math.round(d.if_fc_pp)} pp` : "Full combo"} />
      </div>

      <div className="grid" style={{ gridTemplateColumns: "minmax(0, 1.2fr) minmax(0, 1fr)" }}>
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <div className="spread"><h2 className="h2">Hit error</h2><span className="muted num" style={{ fontSize: 13 }}>{hits.toLocaleString()} hits</span></div>
          <HitError h={d.hit_error_histogram} mean={d.mean_offset_ms} />
          <div className="spread">
            <div><span className="num" style={{ fontWeight: 700, fontSize: 18 }}>{d.mean_offset_ms != null ? `${d.mean_offset_ms > 0 ? "+" : ""}${d.mean_offset_ms.toFixed(1)} ms` : "—"}</span>
              <div className="stat-note">mean · {d.mean_offset_ms == null ? "" : Math.abs(d.mean_offset_ms) < 2 ? "right on the beat" : d.mean_offset_ms < 0 ? "you tap slightly early" : "you tap slightly late"}</div></div>
            <div className="row" style={{ gap: 16 }}>
              {([["300", d.counts.n300, "var(--cyan)"], ["100", d.counts.n100, "var(--yellow)"], ["50", d.counts.n50, "var(--orange)"], ["Miss", d.counts.miss, "var(--pink)"]] as const).map(([k, v, c]) => (
                <div key={k} style={{ textAlign: "center" }}><div className="stat-label" style={{ color: c }}>{k}</div><div className="num" style={{ fontWeight: 700 }}>{v.toLocaleString()}</div></div>
              ))}
            </div>
          </div>
        </section>

        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <div className="spread"><h2 className="h2">Top {Math.min(3, d.fixes.length) || ""} to fix</h2><button className="btn ghost small" onClick={() => nav({ page: "weakness" })}>Full analysis</button></div>
          {d.fixes.length === 0 && <div className="muted">Nothing stands out on this play. Nice.</div>}
          {d.fixes.map((f, i) => (
            <div key={i} className="sub row" style={{ alignItems: "flex-start", flexWrap: "nowrap" }}>
              <div className="grade" style={{ width: 28, height: 28, fontSize: 13, color: "var(--pink)" }}>{i + 1}</div>
              <div style={{ minWidth: 0 }}>
                <div style={{ fontWeight: 600 }}>{f.title}</div>
                <div className="muted" style={{ fontSize: 13 }}>{f.detail}</div>
                <button className="btn ghost small" style={{ padding: 0, minHeight: 28 }} onClick={() => nav({ page: "skills", query: f.drill })}>
                  Drill: {f.drill.skill ?? "maps"}{f.drill.stars_max != null ? ` at ${f.drill.stars_max.toFixed(1)}★` : ""} →
                </button>
              </div>
            </div>
          ))}
        </section>
      </div>

      <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <div className="spread">
          <h2 className="h2">Mistakes on the timeline</h2>
          <div className="row" style={{ gap: 14, fontSize: 12 }}>
            {Object.entries(kindText).map(([k, l]) => <span key={k} className="row" style={{ gap: 6 }}><span className="dot" style={{ background: kindColor[k] }} />{l}</span>)}
            <span className="row" style={{ gap: 6 }}><span className="dot" style={{ background: "rgba(79,209,232,0.6)" }} />Difficulty</span>
          </div>
        </div>
        <Timeline duration={duration} strains={strains} mistakes={d.mistakes} onPick={(m) => nav({ page: "replay", scoreId: s.id, atMs: m.time_ms })} />
        <div className="spread dim num" style={{ fontSize: 12 }}><span>0:00</span><span>{fmtLen(duration / 2)}</span><span>{fmtLen(duration)}</span></div>
        {d.cause_summary.length > 0 && (
          <div className="row" style={{ gap: 6 }}>
            {d.cause_summary.map((c) => <span key={c.cause} className="pill">{causeText[c.cause] ?? c.cause} × {c.count}</span>)}
          </div>
        )}
        <div className="row">
          <button className="btn primary" onClick={() => nav({ page: "replay", scoreId: s.id })}>Watch the replay</button>
          <button className="btn" disabled={!d.mistakes.length} onClick={() => nav({ page: "replay", scoreId: s.id, atMs: d.mistakes.slice().sort((a, b) => a.time_ms - b.time_ms)[0]?.time_ms })}>Jump to first mistake</button>
        </div>
      </section>
    </div>
  );
}
