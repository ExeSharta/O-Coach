import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../api";
import { HeatmapView, Radar } from "../components/charts";
import { Empty, ErrorBox, Seg, fmtNum } from "../components/ui";
import { emptySkillQuery, useNav } from "../nav";

export default function Weakness() {
  const nav = useNav();
  const qc = useQueryClient();
  const settings = useQuery({ queryKey: ["settings"], queryFn: api.getSettings });
  const p = useQuery({ queryKey: ["profile", settings.data?.weakness_window], queryFn: api.getSkillProfile, enabled: settings.isSuccess });
  const [minJump, setMinJump] = useState(300);
  const hm = useQuery({ queryKey: ["heatmap", minJump], queryFn: () => api.getHeatmap({ score_id: null, last_n: 50, min_jump_px: minJump, pattern: null, max_points: 1500 }) });
  const setWindow = useMutation({
    mutationFn: (n: number) => api.setSettings({ ...settings.data!, weakness_window: n }),
    onSuccess: () => qc.invalidateQueries(),
  });

  if (p.isError) return <div className="page"><ErrorBox error={p.error} /></div>;
  const d = p.data;
  if (d && d.plays_used === 0) return <div className="page"><Empty title="Your profile needs a few plays">Pass some maps (with replays) and O!Coach builds your skill profile from them.</Empty></div>;
  const r = 54.4 - 4.48 * 4; // px per radius for the explanation, at CS 4
  const h = hm.data;
  const where = h && h.samples ? `${Math.abs(Math.round(h.mean_dx * r))} px ${h.mean_dx >= 0 ? "past" : "short of"} and ${Math.abs(Math.round(h.mean_dy * r))} px ${h.mean_dy >= 0 ? "right of" : "left of"}` : null;

  return (
    <div className="page">
      <header className="spread" style={{ paddingTop: 6 }}>
        <div>
          <div className="eyebrow">Built from your last {d?.plays_used ?? "…"} analysed plays</div>
          <h1 className="h1">Weakness profile</h1>
        </div>
        <div className="row">
          {settings.data && <Seg label="Plays used" value={settings.data.weakness_window} onChange={(n) => setWindow.mutate(n)} options={[[20, "Last 20"], [50, "Last 50"], [200, "Last 200"]]} />}
          <button className="btn primary" onClick={() => nav({ page: "skills", query: { ...emptySkillQuery(), auto: true } })}>Build a warm-up</button>
        </div>
      </header>

      <div className="grid" style={{ gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1.1fr)" }}>
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 10, alignItems: "center" }}>
          <div className="spread" style={{ width: "100%" }}>
            <h2 className="h2">Skill radar</h2>
            <div className="row" style={{ gap: 12, fontSize: 12 }}>
              <span className="row" style={{ gap: 6 }}><span className="dot" style={{ background: "var(--pink)" }} />Now</span>
              {d?.previous_taken_at && <span className="row muted" style={{ gap: 6 }}><span className="dot" style={{ background: "var(--dim)" }} />{new Date(d.previous_taken_at).toLocaleDateString(undefined, { month: "short", day: "numeric" })}</span>}
            </div>
          </div>
          {d && <Radar axes={d.axes} size={320} />}
        </section>
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <h2 className="h2">Top {d?.weaknesses.length || ""} to fix</h2>
          {d?.weaknesses.length === 0 && <div className="muted">No clear weak spot in these plays. Keep playing harder maps and check back.</div>}
          {d?.weaknesses.map((w, i) => (
            <div key={i} className="sub row" style={{ alignItems: "flex-start", flexWrap: "nowrap" }}>
              <div className="grade" style={{ width: 28, height: 28, fontSize: 13, color: "var(--pink)" }}>{i + 1}</div>
              <div>
                <div style={{ fontWeight: 600 }}>{w.title}</div>
                <div className="muted" style={{ fontSize: 13 }}>{w.evidence}</div>
                <button className="btn ghost small" style={{ padding: 0, minHeight: 28 }} onClick={() => nav({ page: "skills", query: w.drill })}>Find training maps →</button>
              </div>
            </div>
          ))}
        </section>
      </div>

      <div className="grid" style={{ gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1.1fr)" }}>
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div className="spread">
            <div><h2 className="h2">Aim heatmap</h2><div className="muted num" style={{ fontSize: 13 }}>Jumps over {minJump} px · {h?.samples ?? 0} hits</div></div>
            <Seg label="Jump size" value={minJump} onChange={setMinJump} options={[[0, "All"], [150, "150 px+"], [300, "300 px+"]]} />
          </div>
          <div className="row" style={{ alignItems: "center", flexWrap: "nowrap" }}>
            {h && <HeatmapView hm={h} size={280} />}
            <div className="muted" style={{ fontSize: 14 }}>
              {where ? <>On average you land<br /><b style={{ color: "var(--text)" }}>{where}</b><br />the centre, measured along your direction of travel. {h!.mean_dx > 0.1 ? "That points to overshooting." : h!.mean_dx < -0.1 ? "That points to undershooting." : "Your aim is centred."}</> : "Not enough jumps in recent plays."}
            </div>
          </div>
        </section>
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div><h2 className="h2">Skills in detail</h2><div className="muted" style={{ fontSize: 13 }}>Score out of 100{d?.previous_taken_at ? " · change since the last snapshot" : ""}</div></div>
          {d?.axes.slice().sort((a, b) => b.value - a.value).map((a) => (
            <div key={a.axis} className="row" style={{ flexWrap: "nowrap" }}>
              <span style={{ width: 90, textTransform: "capitalize" }}>{a.axis}</span>
              <div className="bar" style={{ flex: 1 }}><div style={{ width: `${a.value}%`, background: a.value < 50 ? "var(--pink)" : "var(--cyan)" }} /></div>
              <span className="num" style={{ width: 34, textAlign: "right", fontWeight: 700 }}>{Math.round(a.value)}</span>
              <span className={`num ${a.delta != null && a.delta >= 0 ? "up" : "down"}`} style={{ width: 40, textAlign: "right", fontSize: 13 }}>{a.delta == null ? "" : `${a.delta > 0 ? "+" : ""}${Math.round(a.delta)}`}</span>
            </div>
          ))}
          <div className="grid g3" style={{ marginTop: 6 }}>
            <div className="sub"><div className="stat-label">Average UR</div><div className="num" style={{ fontWeight: 700, fontSize: 18 }}>{fmtNum(d?.avg_ur, 1)}</div></div>
            <div className="sub"><div className="stat-label">Early/late bias</div><div className="num" style={{ fontWeight: 700, fontSize: 18 }}>{d?.mean_bias_ms == null ? "—" : `${d.mean_bias_ms > 0 ? "+" : ""}${d.mean_bias_ms.toFixed(1)} ms`}</div></div>
            <div className="sub"><div className="stat-label">Slider breaks / play</div><div className="num" style={{ fontWeight: 700, fontSize: 18 }}>{fmtNum(d?.slider_breaks_per_play, 1)}</div></div>
          </div>
        </section>
      </div>
    </div>
  );
}
