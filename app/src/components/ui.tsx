import { useEffect, useState, type ReactNode } from "react";
import { api, fileUrl } from "../api";

export const ICONS: Record<string, string> = {
  library: "M3 4h10M3 8h10M3 12h6",
  play: "M4 3l9 5-9 5z",
  replay: "M8 2a6 6 0 1 0 6 6M8 5v3l2 2",
  weakness: "M8 2l5.5 4-2 6.5h-7L2.5 6z",
  progress: "M2 13l4-5 3 3 5-7",
  search: "M7 3a4 4 0 1 0 0 8a4 4 0 1 0 0-8M10 10l4 4",
  sessions: "M3 4h10v9H3zM3 7h10M6 2v3M10 2v3",
  settings: "M8 5a3 3 0 1 0 0 6a3 3 0 1 0 0-6M8 1v2M8 13v2M1 8h2M13 8h2",
};

export function Icon({ name, size = 18, color = "currentColor" }: { name: string; size?: number; color?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke={color} strokeWidth={1.6} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={ICONS[name]} />
    </svg>
  );
}

export function Logo({ size = 30 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 30 30" aria-hidden="true">
      <circle cx="15" cy="15" r="11" fill="none" stroke="#FF5C93" strokeWidth="4" />
      <circle cx="15" cy="15" r="3.5" fill="#4FD1E8" />
    </svg>
  );
}

export function gradeColor(g?: string | null): string {
  switch (g) {
    case "XH": case "X": case "SS": case "SH": case "S": return "#FFC857";
    case "A": return "#6EE7A8";
    case "B": return "#4FD1E8";
    case "C": return "#FFA25C";
    case "D": case "F": return "#FF5C93";
    default: return "#8A90A8";
  }
}
export const gradeLabel = (g?: string | null) => (!g ? "—" : g === "X" ? "SS" : g === "XH" ? "SS" : g === "SH" ? "S" : g);

export function Grade({ g, size = 32 }: { g?: string | null; size?: number }) {
  return (
    <div className="grade" style={{ width: size, height: size, color: gradeColor(g), fontSize: size * 0.4 }} title={g ? `Grade ${gradeLabel(g)}` : "Not played"}>
      {gradeLabel(g)}
    </div>
  );
}

export function Stat({ label, value, unit, note, noteClass }: { label: string; value: ReactNode; unit?: string; note?: ReactNode; noteClass?: string }) {
  return (
    <div className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 6 }}>
      <div className="stat-label">{label}</div>
      <div>
        <span className="stat-value">{value}</span>
        {unit && <span className="stat-unit">{unit}</span>}
      </div>
      {note && <div className={`stat-note ${noteClass ?? ""}`}>{note}</div>}
    </div>
  );
}

export function Seg<T extends string | number>({ value, options, onChange, label }: { value: T; options: [T, string][]; onChange: (v: T) => void; label?: string }) {
  return (
    <div className="seg" role="radiogroup" aria-label={label}>
      {options.map(([v, l]) => (
        <button key={String(v)} role="radio" aria-checked={v === value} className={v === value ? "on" : ""} onClick={() => onChange(v)}>
          {l}
        </button>
      ))}
    </div>
  );
}

export function Toggle({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return <button className={`toggle ${on ? "on" : ""}`} role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)} />;
}

/** Map background from the local files, or a quiet gradient when there is none. */
export function Cover({ md5, large, style }: { md5: string; large?: boolean; style?: React.CSSProperties }) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setSrc(null);
    api.getCover(md5).then(async (c) => live && setSrc(await fileUrl(large ? c.large : c.small))).catch(() => {});
    return () => { live = false; };
  }, [md5, large]);
  const hue = parseInt(md5.slice(0, 6), 16) % 360;
  const fallback = `linear-gradient(135deg, hsl(${hue} 22% 22%), hsl(${(hue + 40) % 360} 18% 12%))`;
  return src ? <img className="cover" src={src} alt="" style={style} /> : <div className="cover" style={{ background: fallback, ...style }} />;
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="glass empty">
      <div className="h2" style={{ marginBottom: 8 }}>{title}</div>
      <div className="muted">{children}</div>
    </div>
  );
}

export function ErrorBox({ error }: { error: unknown }) {
  const msg = typeof error === "object" && error && "message" in error ? String((error as { message: string }).message) : String(error);
  return <div className="glass panel err-banner">{msg}</div>;
}

export const fmtLen = (ms: number) => `${Math.floor(ms / 60000)}:${String(Math.floor((ms % 60000) / 1000)).padStart(2, "0")}`;
export const fmtTime = (ms: number) => `${Math.floor(ms / 60000)}:${((ms % 60000) / 1000).toFixed(1).padStart(4, "0")}`;
export function fmtAgo(t: number): string {
  const s = (Date.now() - t) / 1000;
  if (s < 90) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  return new Date(t).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}
export const fmtNum = (n: number | null | undefined, d = 0) => (n == null ? "—" : n.toLocaleString(undefined, { minimumFractionDigits: d, maximumFractionDigits: d }));
export const fmtMinutes = (min: number) => (min >= 60 ? `${Math.floor(min / 60)} h ${String(min % 60).padStart(2, "0")} min` : `${min} min`);
export const causeText: Record<string, string> = {
  overshoot: "Overaimed", undershoot: "Underaimed", off_target: "Off target", early: "Early", late: "Late", no_tap: "No tap",
  skipped: "Skipped", note_lock: "Note lock", slider_left_follow: "Left follow circle", slider_released: "Released slider",
};
export const kindText: Record<string, string> = { miss: "Miss", "100": "100", "50": "50", slider_break: "Slider break" };
export const kindColor: Record<string, string> = { miss: "#FF5C93", "100": "#FFC857", "50": "#FFA25C", slider_break: "#B18CFF" };
