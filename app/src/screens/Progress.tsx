import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, errorText } from "../api";
import { Line } from "../components/charts";
import { Grade, Seg, Stat, fmtNum } from "../components/ui";
import { useNav } from "../nav";

export default function Progress() {
  const nav = useNav();
  const [days, setDays] = useState(90);
  const [metric, setMetric] = useState<"pp" | "rank" | "acc" | "ur">("pp");
  const pts = useQuery({ queryKey: ["progress", days], queryFn: () => api.getProgress(days) });
  const status = useQuery({ queryKey: ["api-status"], queryFn: api.apiStatus });
  const top = useQuery({ queryKey: ["top-plays"], queryFn: api.apiTopPlays, enabled: !!status.data?.signed_in });
  const local = useQuery({ queryKey: ["scores-top"], queryFn: () => api.listScores({ beatmap_md5: null, from_ms: null, to_ms: null, client: null, page: { cursor: 0, limit: 200 } }) });

  const p = pts.data ?? [];
  const first = p.find((x) => x.pp != null), last = [...p].reverse().find((x) => x.pp != null);
  const firstRank = p.find((x) => x.global_rank != null), lastRank = [...p].reverse().find((x) => x.global_rank != null);
  const series = p.map((x) => (metric === "pp" ? x.pp : metric === "rank" ? x.global_rank : metric === "acc" ? x.accuracy : x.avg_ur));
  const urs = p.map((x) => x.avg_ur).filter((x): x is number => x != null);
  const plays = p.reduce((a, x) => a + x.plays, 0);
  const localTop = (local.data?.items ?? []).filter((s) => s.pp != null).sort((a, b) => (b.pp ?? 0) - (a.pp ?? 0)).slice(0, 8);
  const span = days === 7 ? "7 days" : days === 30 ? "30 days" : days === 90 ? "90 days" : "a year";

  return (
    <div className="page">
      <header className="spread" style={{ paddingTop: 6 }}>
        <div>
          <div className="eyebrow">{status.data?.signed_in ? `Daily snapshots of ${status.data.username}'s profile, plus your local plays` : "Your local plays. Sign in to the osu! API in Settings for pp and rank history."}</div>
          <h1 className="h1">Progress</h1>
        </div>
        <Seg label="Range" value={days} onChange={setDays} options={[[7, "7d"], [30, "30d"], [90, "90d"], [365, "1y"]]} />
      </header>
      <div className="grid g4">
        <Stat label="Total pp" value={fmtNum(last?.pp)} unit="pp" note={first && last && first !== last ? `${last.pp! - first.pp! >= 0 ? "+" : ""}${Math.round(last.pp! - first.pp!)} in ${span}` : "Needs two snapshots"} noteClass="up" />
        <Stat label="Global rank" value={lastRank?.global_rank != null ? `#${Math.round(lastRank.global_rank).toLocaleString()}` : "—"} note={firstRank && lastRank && firstRank !== lastRank ? `${firstRank.global_rank! >= lastRank.global_rank! ? "↑" : "↓"} ${Math.round(Math.abs(firstRank.global_rank! - lastRank.global_rank!)).toLocaleString()} places` : undefined} noteClass={firstRank && lastRank && firstRank.global_rank! >= lastRank.global_rank! ? "up" : "down"} />
        <Stat label="Accuracy" value={fmtNum(last?.accuracy, 1)} unit="%" />
        <Stat label="Plays here" value={plays.toLocaleString()} note={urs.length ? `Average UR ${(urs.reduce((a, b) => a + b, 0) / urs.length).toFixed(1)}` : undefined} />
      </div>
      <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div className="spread">
          <h2 className="h2">{metric === "pp" ? "pp" : metric === "rank" ? "Global rank" : metric === "acc" ? "Accuracy" : "Average UR"} over time</h2>
          <Seg label="Metric" value={metric} onChange={setMetric} options={[["pp", "pp"], ["rank", "Rank"], ["acc", "Accuracy"], ["ur", "UR"]]} />
        </div>
        <Line values={series} height={220} color={metric === "ur" ? "#FFC857" : metric === "rank" ? "#FF5C93" : "#4FD1E8"} invert={metric === "rank" || metric === "ur"} />
        <div className="spread dim num" style={{ fontSize: 12 }}>{p.length > 0 && <><span>{p[0].date}</span><span>{p[p.length - 1].date}</span></>}</div>
      </section>
      <section className="glass panel">
        <div className="spread" style={{ marginBottom: 8 }}><h2 className="h2">Top plays</h2><span className="muted" style={{ fontSize: 13 }}>{status.data?.signed_in ? "From your osu! profile" : "From your local replays"}</span></div>
        {top.isError && <div className="query-err">{errorText(top.error)}</div>}
        {(status.data?.signed_in && top.data ? top.data.map((t, i) => ({ key: String(t.score_id), rank: t.rank, title: t.title, version: t.version, pp: t.pp, acc: t.accuracy, when: t.ended_at ? new Date(t.ended_at).getTime() : null, id: null as string | null, i }))
          : localTop.map((s, i) => ({ key: s.id, rank: s.grade, title: s.title, version: s.version, pp: s.pp, acc: s.accuracy, when: s.played_at, id: s.id, i }))).map((r) => (
          <div key={r.key} className="list-row" style={{ gridTemplateColumns: "28px 36px minmax(0,1fr) 80px 70px 70px", cursor: r.id ? "pointer" : "default" }} onClick={() => r.id && nav({ page: "report", scoreId: r.id })}>
            <span className="dim num">{r.i + 1}</span><Grade g={r.rank} />
            <span className="ellipsis"><b>{r.title}</b> <span className="muted">[{r.version}]</span></span>
            <span className="num" style={{ fontWeight: 700 }}>{r.pp != null ? `${Math.round(r.pp)} pp` : "—"}</span>
            <span className="num muted">{r.acc.toFixed(1)}%</span>
            <span className="muted" style={{ fontSize: 13 }}>{r.when ? new Date(r.when).toLocaleDateString(undefined, { month: "short", day: "numeric" }) : ""}</span>
          </div>
        ))}
      </section>
    </div>
  );
}
