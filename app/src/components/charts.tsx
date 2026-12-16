// Small SVG/Canvas charts in the design's colours. No chart library.
import { useEffect, useRef } from "react";
import type { Heatmap } from "../bindings/Heatmap";
import type { Histogram } from "../bindings/Histogram";
import type { Mistake } from "../bindings/Mistake";
import { kindColor } from "./ui";

export function Line({ values, height = 160, color = "#4FD1E8", fill = true, invert = false }: { values: (number | null)[]; height?: number; color?: string; fill?: boolean; invert?: boolean }) {
  const pts = values.map((v, i) => [i, v] as const).filter((p): p is readonly [number, number] => p[1] != null);
  if (pts.length < 2) return <div className="dim" style={{ height, display: "grid", placeItems: "center" }}>Not enough data yet</div>;
  const w = 600;
  const min = Math.min(...pts.map((p) => p[1])), max = Math.max(...pts.map((p) => p[1]));
  const span = max - min || 1;
  const x = (i: number) => (i / Math.max(1, values.length - 1)) * w;
  const y = (v: number) => { const t = (v - min) / span; return 8 + (invert ? t : 1 - t) * (height - 16); };
  const d = pts.map((p, i) => `${i ? "L" : "M"}${x(p[0]).toFixed(1)},${y(p[1]).toFixed(1)}`).join(" ");
  const id = `g${color.slice(1)}`;
  return (
    <svg viewBox={`0 0 ${w} ${height}`} width="100%" height={height} preserveAspectRatio="none" role="img">
      <defs>
        <linearGradient id={id} x1="0" x2="0" y1="0" y2="1">
          <stop offset="0" stopColor={color} stopOpacity="0.28" />
          <stop offset="1" stopColor={color} stopOpacity="0" />
        </linearGradient>
      </defs>
      {[0.25, 0.5, 0.75].map((f) => <line key={f} x1="0" x2={w} y1={height * f} y2={height * f} stroke="rgba(255,255,255,0.06)" />)}
      {fill && <path d={`${d} L${x(pts[pts.length - 1][0])},${height} L${x(pts[0][0])},${height} Z`} fill={`url(#${id})`} />}
      <path d={d} fill="none" stroke={color} strokeWidth="2.5" vectorEffect="non-scaling-stroke" strokeLinejoin="round" />
    </svg>
  );
}

export function Bars({ values, height = 80, color = "#4FD1E8", highlight }: { values: number[]; height?: number; color?: string; highlight?: (i: number) => string | undefined }) {
  const max = Math.max(1, ...values);
  const w = 600, bw = w / Math.max(1, values.length);
  return (
    <svg viewBox={`0 0 ${w} ${height}`} width="100%" height={height} preserveAspectRatio="none" role="img">
      {values.map((v, i) => {
        const h = (v / max) * (height - 4);
        return <rect key={i} x={i * bw + 1} y={height - h} width={Math.max(1, bw - 2)} height={h} rx={Math.min(3, bw / 3)} fill={highlight?.(i) ?? color} opacity={0.9} />;
      })}
    </svg>
  );
}

/** Hit-error histogram centred on 0 ms. */
export function HitError({ h, mean }: { h: Histogram; mean: number | null }) {
  const n = h.counts.length;
  const lo = h.start_ms, hi = h.start_ms + n * h.bin_ms;
  const zero = ((0 - lo) / (hi - lo)) * 100;
  const m = mean == null ? null : ((mean - lo) / (hi - lo)) * 100;
  return (
    <div style={{ position: "relative" }}>
      <Bars values={h.counts} height={90} highlight={(i) => { const c = lo + (i + 0.5) * h.bin_ms; return Math.abs(c) > 25 ? "#FFC857" : undefined; }} />
      <div style={{ position: "absolute", top: 0, bottom: 0, left: `${zero}%`, width: 1, background: "rgba(255,255,255,0.4)" }} />
      {m != null && <div style={{ position: "absolute", top: -4, bottom: -4, left: `${m}%`, width: 2, background: "#FF5C93", borderRadius: 2 }} title={`mean ${mean?.toFixed(1)} ms`} />}
      <div className="spread dim num" style={{ fontSize: 12, marginTop: 6 }}>
        <span>{Math.round(lo)} ms</span><span>0</span><span>+{Math.round(hi)} ms</span>
      </div>
    </div>
  );
}

export function Radar({ axes, size = 280 }: { axes: { axis: string; value: number; previous: number | null }[]; size?: number }) {
  const c = size / 2, r = size / 2 - 36, n = axes.length;
  if (n < 3) return <div className="dim" style={{ height: size, display: "grid", placeItems: "center" }}>Play a few more maps to build your radar</div>;
  const pt = (i: number, v: number) => { const a = -Math.PI / 2 + (i / n) * Math.PI * 2; return [c + Math.cos(a) * r * (v / 100), c + Math.sin(a) * r * (v / 100)]; };
  const poly = (k: "value" | "previous") => axes.map((a, i) => pt(i, a[k] ?? 0).join(",")).join(" ");
  const hasPrev = axes.some((a) => a.previous != null);
  return (
    <svg viewBox={`0 0 ${size} ${size}`} width="100%" style={{ maxWidth: size }} role="img" aria-label="Skill radar">
      {[25, 50, 75, 100].map((v) => <polygon key={v} points={axes.map((_, i) => pt(i, v).join(",")).join(" ")} fill="none" stroke="rgba(255,255,255,0.08)" />)}
      {axes.map((_, i) => { const [x, y] = pt(i, 100); return <line key={i} x1={c} y1={c} x2={x} y2={y} stroke="rgba(255,255,255,0.06)" />; })}
      {hasPrev && <polygon points={poly("previous")} fill="rgba(183,188,212,0.08)" stroke="#8A90A8" strokeDasharray="4 4" />}
      <polygon points={poly("value")} fill="rgba(255,92,147,0.22)" stroke="#FF5C93" strokeWidth="2" />
      {axes.map((a, i) => { const [x, y] = pt(i, 122); return <text key={a.axis} x={x} y={y} fill="#B7BCD4" fontSize="12" fontWeight="600" textAnchor="middle" dominantBaseline="middle" style={{ textTransform: "capitalize" }}>{a.axis}</text>; })}
    </svg>
  );
}

/** Aim heatmap: presses relative to the note, travel direction → right. */
export function HeatmapView({ hm, size = 300 }: { hm: Heatmap; size?: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const cv = ref.current;
    if (!cv) return;
    const dpr = window.devicePixelRatio || 1;
    cv.width = size * dpr; cv.height = size * dpr;
    const g = cv.getContext("2d")!;
    g.scale(dpr, dpr);
    g.clearRect(0, 0, size, size);
    const s = size / 2 / hm.extent;
    const cx = size / 2;
    g.strokeStyle = "rgba(255,255,255,0.08)";
    for (const rr of [0.5, 1, 1.5]) { g.beginPath(); g.arc(cx, cx, rr * s, 0, Math.PI * 2); g.stroke(); }
    g.strokeStyle = "rgba(79,209,232,0.55)"; g.lineWidth = 2;
    g.beginPath(); g.arc(cx, cx, s, 0, Math.PI * 2); g.stroke();
    g.lineWidth = 1;
    for (const p of hm.points) {
      g.fillStyle = p.judgement === "miss" ? "rgba(255,92,147,0.85)" : p.judgement === "great" ? "rgba(79,209,232,0.35)" : "rgba(255,200,87,0.7)";
      g.beginPath(); g.arc(cx + p.dx * s, cx + p.dy * s, 2.2, 0, Math.PI * 2); g.fill();
    }
    g.strokeStyle = "#FF5C93"; g.lineWidth = 2;
    const mx = cx + hm.mean_dx * s, my = cx + hm.mean_dy * s;
    g.beginPath(); g.moveTo(mx - 7, my); g.lineTo(mx + 7, my); g.moveTo(mx, my - 7); g.lineTo(mx, my + 7); g.stroke();
    g.fillStyle = "rgba(183,188,212,0.7)"; g.font = "600 11px system-ui";
    g.fillText("direction of travel →", 10, size - 10);
  }, [hm, size]);
  return <canvas ref={ref} style={{ width: size, height: size, maxWidth: "100%" }} aria-label="Aim heatmap" />;
}

/** Mistakes on a timeline over a difficulty curve. */
export function Timeline({ duration, strains, mistakes, onPick }: { duration: number; strains: number[]; mistakes: Mistake[]; onPick?: (m: Mistake) => void }) {
  const w = 1000, h = 90;
  const max = Math.max(1, ...strains);
  const d = strains.map((v, i) => `${i ? "L" : "M"}${((i / Math.max(1, strains.length - 1)) * w).toFixed(1)},${(h - (v / max) * (h - 20)).toFixed(1)}`).join(" ");
  return (
    <svg viewBox={`0 0 ${w} ${h + 18}`} width="100%" height={h + 18} preserveAspectRatio="none" role="img">
      {strains.length > 1 && <path d={`${d} L${w},${h} L0,${h} Z`} fill="rgba(79,209,232,0.12)" stroke="rgba(79,209,232,0.6)" vectorEffect="non-scaling-stroke" />}
      {mistakes.map((m, i) => {
        const x = (m.time_ms / Math.max(1, duration)) * w;
        return (
          <g key={i} onClick={() => onPick?.(m)} style={{ cursor: onPick ? "pointer" : "default" }}>
            <title>{`${m.kind} at ${(m.time_ms / 1000).toFixed(1)} s`}</title>
            <line x1={x} x2={x} y1={6} y2={h} stroke={kindColor[m.kind]} strokeWidth="3" vectorEffect="non-scaling-stroke" />
            <circle cx={x} cy={h + 8} r="5" fill={kindColor[m.kind]} />
          </g>
        );
      })}
    </svg>
  );
}
