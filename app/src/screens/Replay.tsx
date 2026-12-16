import { useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, type Frames } from "../api";
import type { Mistake } from "../bindings/Mistake";
import type { ObjectResult } from "../bindings/ObjectResult";
import { Empty, ErrorBox, Seg, causeText, fmtTime, kindColor, kindText } from "../components/ui";
import { useNav } from "../nav";

const W = 512, H = 384, PAD = 40;

function preemptMs(ar: number) {
  return ar < 5 ? 1200 + (600 * (5 - ar)) / 5 : 1200 - (750 * (ar - 5)) / 5;
}

/** Index of the last frame at or before t (binary search). */
function frameAt(f: Frames, t: number) {
  let lo = 0, hi = f.length - 1;
  if (hi < 0 || t < f.t[0]) return 0;
  while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (f.t[mid] <= t) lo = mid; else hi = mid - 1; }
  return lo;
}

export default function Replay({ scoreId, atMs }: { scoreId?: string; atMs?: number }) {
  const nav = useNav();
  const latest = useQuery({
    queryKey: ["latest-score"],
    queryFn: async () => (await api.listScores({ beatmap_md5: null, from_ms: null, to_ms: null, client: null, page: { cursor: 0, limit: 20 } })).items.find((s) => s.has_replay),
    enabled: !scoreId,
  });
  const id = scoreId ?? latest.data?.id;
  const meta = useQuery({ queryKey: ["replay-meta", id], queryFn: () => api.getReplayMeta(id!), enabled: !!id });
  const frames = useQuery({ queryKey: ["replay-frames", id], queryFn: () => api.getReplayFrames(id!), enabled: !!id, staleTime: Infinity });
  const report = useQuery({ queryKey: ["report", id], queryFn: () => api.getReport(id!), enabled: !!id });

  const [t, setT] = useState(atMs ?? 0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [filter, setFilter] = useState<"all" | "miss" | "100" | "slider_break">("all");
  const canvas = useRef<HTMLCanvasElement>(null);

  // start at the first object (or the asked moment, a little before it)
  useEffect(() => {
    if (!meta.data) return;
    setT(atMs != null ? Math.max(0, atMs - 800) : Math.max(0, (meta.data.objects[0]?.time_ms ?? 0) - 300));
  }, [meta.data, atMs]);

  useEffect(() => {
    if (!playing) return;
    let last = performance.now(), raf = 0;
    const step = (now: number) => {
      setT((x) => Math.min(meta.data?.duration_ms ?? x, x + (now - last) * speed));
      last = now;
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [playing, speed, meta.data]);

  const preempt = preemptMs(report.data?.ar ?? 9) / (report.data?.rate ?? 1);
  const objs = meta.data?.objects ?? [];

  useEffect(() => {
    const cv = canvas.current, f = frames.data, m = meta.data;
    if (!cv || !f || !m) return;
    const dpr = window.devicePixelRatio || 1;
    const cw = cv.clientWidth;
    const scale = cw / (W + PAD * 2);
    cv.width = cw * dpr; cv.height = (H + PAD * 2) * scale * dpr;
    const g = cv.getContext("2d")!;
    g.setTransform(dpr * scale, 0, 0, dpr * scale, PAD * dpr * scale, PAD * dpr * scale);
    g.clearRect(-PAD, -PAD, W + PAD * 2, H + PAD * 2);
    g.strokeStyle = "rgba(255,255,255,0.06)"; g.lineWidth = 1;
    g.strokeRect(0, 0, W, H);
    const r = m.radius;
    // objects on screen, oldest first so the next note is on top
    const visible = objs.filter((o) => o.time_ms - preempt <= t && t <= o.time_ms + 250).reverse();
    for (const o of visible) drawObject(g, o, t, r, preempt);
    // cursor trail (last 200 ms)
    const i = frameAt(f, t);
    g.lineCap = "round"; g.lineJoin = "round";
    for (let k = Math.max(1, i - 40); k <= i; k++) {
      if (t - f.t[k] > 200) continue;
      g.strokeStyle = `rgba(79,209,232,${0.15 + 0.6 * (1 - (t - f.t[k]) / 200)})`; g.lineWidth = 3;
      g.beginPath(); g.moveTo(f.x[k - 1], f.y[k - 1]); g.lineTo(f.x[k], f.y[k]); g.stroke();
    }
    if (f.length) {
      const pressed = (f.keys[i] & 15) !== 0;
      g.fillStyle = pressed ? "#FF5C93" : "#F3F4FA";
      g.beginPath(); g.arc(f.x[i], f.y[i], pressed ? 7 : 5, 0, Math.PI * 2); g.fill();
    }
  }, [t, frames.data, meta.data, objs, preempt]);

  const mistakes = useMemo(() => (meta.data?.mistakes ?? []).filter((m) => filter === "all" || m.kind === filter).sort((a, b) => a.time_ms - b.time_ms), [meta.data, filter]);
  const current: Mistake | undefined = useMemo(() => {
    const ms = meta.data?.mistakes ?? [];
    return ms.reduce<Mistake | undefined>((best, m) => (Math.abs(m.time_ms - t) < 1500 && (!best || Math.abs(m.time_ms - t) < Math.abs(best.time_ms - t)) ? m : best), undefined);
  }, [meta.data, t]);
  const keys = frames.data && frames.data.length ? frames.data.keys[frameAt(frames.data, t)] : 0;

  if (!scoreId && latest.isSuccess && !latest.data) return <div className="page"><Empty title="No replay to show">Pass a map and its replay appears here.</Empty></div>;
  if (meta.isError) return <div className="page"><ErrorBox error={meta.error} /></div>;
  const dur = meta.data?.duration_ms ?? 1;
  const stepFrame = (dir: number) => {
    const f = frames.data; if (!f) return;
    const i = frameAt(f, t) + dir;
    if (i >= 0 && i < f.length) setT(f.t[i]);
  };
  const s = report.data?.score;

  return (
    <div className="page">
      <header className="spread" style={{ paddingTop: 6 }}>
        <div>
          <div className="eyebrow">Replay viewer{s && ` · ${s.title} [${s.version}]${report.data?.mods !== "NM" ? ` · ${report.data?.mods}` : ""}`}</div>
          <h1 className="h1">Watch your mistakes</h1>
        </div>
        <div className="row"><button className="btn" onClick={() => id && nav({ page: "report", scoreId: id })}>Back to report</button></div>
      </header>
      <div className="grid" style={{ gridTemplateColumns: "minmax(0, 1fr) 340px", alignItems: "start" }}>
        <section className="glass" style={{ padding: 14, display: "flex", flexDirection: "column", gap: 12 }}>
          <canvas ref={canvas} style={{ width: "100%", borderRadius: 16, background: "rgba(0,0,0,0.25)" }} aria-label="Replay playfield" />
          <input type="range" min={0} max={dur} value={t} step={1} onChange={(e) => setT(Number(e.target.value))} aria-label="Seek" style={{ width: "100%", accentColor: "var(--pink)" }} />
          <div className="spread">
            <div className="row" style={{ gap: 8 }}>
              <button className="btn small" aria-label="Previous mistake" onClick={() => { const p = mistakes.filter((m) => m.time_ms < t - 600).pop(); if (p) setT(p.time_ms - 800); }}>⏮</button>
              <button className="btn primary small" aria-label={playing ? "Pause" : "Play"} onClick={() => setPlaying((p) => !p)}>{playing ? "❚❚" : "▶"}</button>
              <button className="btn small" aria-label="Next mistake" onClick={() => { const n = mistakes.find((m) => m.time_ms > t + 900); if (n) setT(n.time_ms - 800); }}>⏭</button>
              <span className="num" style={{ fontWeight: 700 }}>{fmtTime(t)}</span><span className="dim num">/ {fmtTime(dur)}</span>
            </div>
            <div className="row" style={{ gap: 8 }}>
              <Seg label="Speed" value={speed} onChange={setSpeed} options={[[0.25, "0.25×"], [0.5, "0.5×"], [1, "1×"], [2, "2×"]]} />
              <button className="btn small" onClick={() => { setPlaying(false); stepFrame(-1); }}>Frame ◂</button>
              <button className="btn small" onClick={() => { setPlaying(false); stepFrame(1); }}>Frame ▸</button>
            </div>
          </div>
        </section>
        <aside style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
            <div className="spread"><h2 className="h2">Mistakes</h2><span className="muted">{meta.data?.mistakes.length ?? 0} total</span></div>
            <Seg label="Filter" value={filter} onChange={setFilter} options={[["all", "All"], ["miss", "Misses"], ["100", "100s"], ["slider_break", "Breaks"]]} />
            <div style={{ maxHeight: 300, overflowY: "auto", display: "flex", flexDirection: "column", gap: 4 }}>
              {mistakes.map((m, i) => (
                <button key={i} className="list-row" style={{ gridTemplateColumns: "56px 1fr", border: 0, background: current === m ? "rgba(255,255,255,0.06)" : "transparent", textAlign: "left", cursor: "pointer" }} onClick={() => { setPlaying(false); setT(m.time_ms - 800); }}>
                  <span className="num muted">{fmtTime(m.time_ms)}</span>
                  <span><span style={{ color: kindColor[m.kind], fontWeight: 700 }}>{kindText[m.kind]}</span><br /><span className="muted" style={{ fontSize: 12 }}>{describe(m)}</span></span>
                </button>
              ))}
            </div>
          </section>
          <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <h2 className="h2">This moment</h2>
            {([["Jump distance", current ? `${Math.round(current.jump_px)} px` : "—"], ["Cursor speed", current?.cursor_speed != null ? `${current.cursor_speed.toFixed(1)} px/ms` : "—"], ["Hit offset", current?.offset_ms != null ? `${current.offset_ms > 0 ? "+" : ""}${Math.round(current.offset_ms)} ms` : "—"], ["Local UR", current?.local_ur != null ? Math.round(current.local_ur) : "—"]] as const).map(([k, v]) => (
              <div key={k} className="spread"><span className="muted">{k}</span><span className="num" style={{ fontWeight: 700 }}>{v}</span></div>
            ))}
            <div className="spread"><span className="muted">Keys</span>
              <span className="row" style={{ gap: 4 }}>{([["K1", 4], ["K2", 8], ["M1", 1], ["M2", 2]] as const).map(([k, bit]) => <span key={k} className={`kbd ${keys & bit ? "on" : ""}`}>{k}</span>)}</span>
            </div>
          </section>
        </aside>
      </div>
    </div>
  );
}

function describe(m: Mistake) {
  const parts = [];
  if (m.cause) parts.push(causeText[m.cause] ?? m.cause);
  if (m.offset_ms != null && (m.cause === "early" || m.cause === "late")) parts[parts.length - 1] += ` ${Math.abs(Math.round(m.offset_ms))} ms`;
  if (m.jump_px > 150) parts.push(`jump ${Math.round(m.jump_px)} px`);
  parts.push(m.pattern.replace("_", " "));
  return parts.join(" · ");
}

function drawObject(g: CanvasRenderingContext2D, o: ObjectResult, t: number, r: number, preempt: number) {
  const fadeIn = Math.min(1, (t - (o.time_ms - preempt)) / 400);
  const after = t > o.time_ms;
  const alpha = after ? Math.max(0, 1 - (t - o.time_ms) / 250) : fadeIn;
  const color = o.judgement === "miss" ? "255,92,147" : o.judgement === "great" ? "79,209,232" : "255,200,87";
  if (o.kind === "spinner") {
    g.strokeStyle = `rgba(243,244,250,${0.5 * alpha})`; g.lineWidth = 3;
    g.beginPath(); g.arc(W / 2, H / 2, 150, 0, Math.PI * 2); g.stroke();
    return;
  }
  g.globalAlpha = alpha;
  g.fillStyle = "rgba(38,40,48,0.9)";
  g.strokeStyle = after ? `rgb(${color})` : "rgba(243,244,250,0.9)";
  g.lineWidth = 3;
  g.beginPath(); g.arc(o.x, o.y, r, 0, Math.PI * 2); g.fill(); g.stroke();
  if (!after) {
    const ap = r * (1 + 2.5 * Math.max(0, (o.time_ms - t) / preempt));
    g.strokeStyle = "rgba(255,92,147,0.8)"; g.lineWidth = 2;
    g.beginPath(); g.arc(o.x, o.y, ap, 0, Math.PI * 2); g.stroke();
  } else if (o.judgement !== "great") {
    g.fillStyle = `rgb(${color})`; g.font = "700 18px system-ui"; g.textAlign = "center";
    g.fillText(o.judgement === "miss" ? "✕" : o.judgement === "ok" ? "100" : "50", o.x, o.y + 6);
  }
  g.globalAlpha = 1;
}
