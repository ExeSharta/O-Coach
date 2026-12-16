import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, errorText } from "../api";
import type { NewGoal } from "../bindings/NewGoal";
import type { Session } from "../bindings/Session";
import { Line } from "../components/charts";
import { Empty, fmtMinutes, fmtNum } from "../components/ui";
import { emptySkillQuery, useNav } from "../nav";

const DAY = 86_400_000;
const GOAL_KINDS: [string, string][] = [["plays", "Plays"], ["practice_days", "Practice days"], ["ur_below", "Average UR under"], ["accuracy_above", "Average accuracy over"], ["pp", "Reach pp"]];
const minutes = (s: Session) => Math.round((s.end_at - s.start_at) / 60000) + 3;
const dayLabel = (t: number) => {
  const d = new Date(t), today = new Date();
  const diff = Math.round((new Date(today.toDateString()).getTime() - new Date(d.toDateString()).getTime()) / DAY);
  return diff === 0 ? "Today" : diff === 1 ? "Yesterday" : d.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
};
const clock = (t: number) => new Date(t).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

export default function Sessions() {
  const nav = useNav();
  const qc = useQueryClient();
  const now = Date.now();
  const gap = useQuery({ queryKey: ["settings"], queryFn: api.getSettings }).data?.session_gap_minutes ?? 30;
  const sessions = useQuery({ queryKey: ["sessions"], queryFn: () => api.listSessions(now - 30 * DAY, now + DAY) });
  const streak = useQuery({ queryKey: ["streak"], queryFn: api.getStreak });
  const goals = useQuery({ queryKey: ["goals"], queryFn: api.listGoals });
  const week = useQuery({ queryKey: ["week"], queryFn: () => api.getWeeklyReport(Date.now()) });
  const activity = useQuery({ queryKey: ["activity"], queryFn: () => api.getActivity(84) });
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState<NewGoal>({ kind: "plays", target: 50, period: "week" });
  const add = useMutation({ mutationFn: () => api.addGoal(draft), onSuccess: () => { setAdding(false); qc.invalidateQueries({ queryKey: ["goals"] }); } });
  const del = useMutation({ mutationFn: (id: number) => api.deleteGoal(id), onSuccess: () => qc.invalidateQueries({ queryKey: ["goals"] }) });

  const s0 = sessions.data?.[0];
  const isToday = s0 && dayLabel(s0.end_at) === "Today";
  const maxPlays = Math.max(1, ...(activity.data ?? []).map((d) => d.plays));

  return (
    <div className="page">
      <header className="spread" style={{ paddingTop: 6 }}>
        <div><div className="eyebrow">Sessions split after {gap} quiet minutes</div><h1 className="h1">Sessions and goals</h1></div>
        <div className="row">
          <button className="btn" onClick={() => nav({ page: "skills", query: { ...emptySkillQuery(), auto: true } })}>Start warm-up</button>
          <button className="btn primary" onClick={() => setAdding(true)}>New goal</button>
        </div>
      </header>

      <div className="grid" style={{ gridTemplateColumns: "minmax(0, 1.6fr) minmax(0, 1fr)" }}>
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div className="spread">
            <h2 className="h2">{isToday ? "Today’s session" : "Last session"}</h2>
            {s0 && <div className="row muted num" style={{ gap: 14, fontSize: 13 }}><span>{s0.plays.length} plays</span><span>{fmtMinutes(minutes(s0))}</span><span>{s0.avg_accuracy.toFixed(1)}%</span></div>}
          </div>
          {!s0 && <div className="muted">No sessions yet.</div>}
          {s0 && (
            <>
              <Line values={s0.plays.map((p) => p.ur)} height={150} color="#FFC857" invert />
              <div className="spread dim num" style={{ fontSize: 12 }}><span>{clock(s0.start_at)}</span><span>UR per play (lower is steadier)</span><span>{clock(s0.end_at)}</span></div>
              {s0.warmup_end_at && <div className="muted" style={{ fontSize: 13 }}>Warmed up by {clock(s0.warmup_end_at)}: your UR settled after the first {s0.plays.filter((p) => p.played_at < s0.warmup_end_at!).length} plays.</div>}
              {s0.ur_rising && <div className="sub" style={{ borderColor: "rgba(255,92,147,0.4)" }}>Your UR has been climbing this session. A 10-minute break usually helps more than another try.</div>}
            </>
          )}
        </section>
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          <h2 className="h2">Streak</h2>
          <div><span className="stat-value">{streak.data?.current_days ?? "—"}</span><span className="stat-unit">days in a row</span></div>
          <div className="muted" style={{ fontSize: 13 }}>Longest: {streak.data?.longest_days ?? 0} days.{streak.data && !streak.data.played_today && " Play one map today to keep it."}</div>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(12, 1fr)", gridAutoFlow: "column", gridTemplateRows: "repeat(7, 1fr)", gap: 3, marginTop: 8 }} aria-label="Plays per day, last 12 weeks">
            {activity.data?.map((d) => <div key={d.date} title={`${d.date}: ${d.plays} plays`} style={{ aspectRatio: "1", borderRadius: 3, background: d.plays ? `rgba(255,92,147,${0.25 + 0.75 * (d.plays / maxPlays)})` : "rgba(255,255,255,0.05)" }} />)}
          </div>
        </section>
      </div>

      <div className="grid g2">
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <h2 className="h2">Goals</h2>
          {goals.data?.length === 0 && !adding && <div className="muted">No goals yet. Add one to track it here.</div>}
          {goals.data?.map((g) => {
            const pct = g.kind === "ur_below" ? (g.current > 0 ? Math.min(100, (g.target / g.current) * 100) : 0) : Math.min(100, (g.current / g.target) * 100);
            return (
              <div key={g.id} style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                <div className="spread">
                  <span style={{ fontWeight: 600 }}>{GOAL_KINDS.find((k) => k[0] === g.kind)?.[1]} {g.target} {g.unit} <span className="dim">this {g.period}</span></span>
                  <span className="row" style={{ gap: 8 }}><span className="num muted">{fmtNum(g.current, g.kind === "ur_below" || g.kind === "accuracy_above" ? 1 : 0)} / {g.target}</span><button className="btn small ghost" style={{ minHeight: 26, padding: "0 6px" }} aria-label="Delete goal" onClick={() => del.mutate(g.id)}>✕</button></span>
                </div>
                <div className="bar"><div style={{ width: `${pct}%`, background: g.done ? "var(--green)" : "var(--pink)" }} /></div>
              </div>
            );
          })}
          {adding && (
            <div className="sub" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
              <div className="row" style={{ flexWrap: "nowrap" }}>
                <select className="field" value={draft.kind} onChange={(e) => setDraft({ ...draft, kind: e.target.value })}>{GOAL_KINDS.map(([k, l]) => <option key={k} value={k}>{l}</option>)}</select>
                <input className="field num" style={{ width: 100 }} type="number" min={1} value={draft.target} onChange={(e) => setDraft({ ...draft, target: Number(e.target.value) })} />
                <select className="field" style={{ width: 120 }} value={draft.period} onChange={(e) => setDraft({ ...draft, period: e.target.value })}><option value="week">a week</option><option value="month">a month</option></select>
              </div>
              {add.isError && <div className="query-err">{errorText(add.error)}</div>}
              <div className="row"><button className="btn primary small" onClick={() => add.mutate()}>Add goal</button><button className="btn small" onClick={() => setAdding(false)}>Cancel</button></div>
            </div>
          )}
        </section>
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div className="spread"><h2 className="h2">Weekly report</h2><span className="muted" style={{ fontSize: 13 }}>{week.data && `Week of ${week.data.week_start}`}</span></div>
          {week.data && (
            <div className="grid g2" style={{ gap: 10 }}>
              <div className="sub"><div className="stat-label">Plays</div><div className="num" style={{ fontWeight: 700, fontSize: 20 }}>{week.data.plays}</div></div>
              <div className="sub"><div className="stat-label">Practice</div><div className="num" style={{ fontWeight: 700, fontSize: 20 }}>{fmtMinutes(week.data.practice_minutes)}</div></div>
              <div className="sub"><div className="stat-label">Average UR</div><div className="num" style={{ fontWeight: 700, fontSize: 20 }}>{fmtNum(week.data.avg_ur, 1)}</div></div>
              <div className="sub"><div className="stat-label">Average accuracy</div><div className="num" style={{ fontWeight: 700, fontSize: 20 }}>{week.data.avg_accuracy != null ? `${week.data.avg_accuracy.toFixed(2)}%` : "—"}</div></div>
            </div>
          )}
          {week.data?.best_play && <div className="muted" style={{ fontSize: 13 }}>Best play: <b style={{ color: "var(--text)" }}>{week.data.best_play.title}</b>{week.data.best_play.pp != null && `, ${Math.round(week.data.best_play.pp)} pp`}. {week.data.top_cause && `Most common mistake: ${week.data.top_cause.replace(/_/g, " ")}.`}</div>}
        </section>
      </div>

      <section className="glass panel">
        <h2 className="h2" style={{ marginBottom: 8 }}>Past sessions</h2>
        {sessions.data?.length === 0 && <Empty title="No sessions in the last 30 days" />}
        {sessions.data?.map((s) => (
          <div key={s.id} className="list-row" style={{ gridTemplateColumns: "minmax(0,1fr) 110px 90px 100px" }}>
            <div><div style={{ fontWeight: 600 }}>{dayLabel(s.start_at)}</div><div className="muted num" style={{ fontSize: 13 }}>{fmtMinutes(minutes(s))} · {s.plays.length} plays</div></div>
            <span className="num">{fmtNum(s.avg_ur, 1)} UR</span>
            <span className="num muted">{s.avg_accuracy.toFixed(1)}%</span>
            <span style={{ fontSize: 12 }} className={s.ur_rising ? "down" : "muted"}>{s.ur_rising ? "UR rising" : s.warmup_end_at ? "warm-up seen" : ""}</span>
          </div>
        ))}
      </section>
    </div>
  );
}
