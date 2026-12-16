import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, inTauri, onEvent } from "./api";
import type { AnalysisReady } from "./bindings/AnalysisReady";
import type { ScanProgress } from "./bindings/ScanProgress";
import { Icon, Logo, Grade, fmtNum } from "./components/ui";
import { NavCtx, type Route } from "./nav";
import Library from "./screens/Library";
import Report from "./screens/Report";
import Replay from "./screens/Replay";
import Weakness from "./screens/Weakness";
import Progress from "./screens/Progress";
import SkillSearch from "./screens/SkillSearch";
import Sessions from "./screens/Sessions";
import SettingsPage from "./screens/Settings";
import Welcome from "./screens/Welcome";

const NAV: [Route["page"], string, string][] = [
  ["library", "library", "Library"],
  ["report", "play", "Last play"],
  ["replay", "replay", "Replay viewer"],
  ["weakness", "weakness", "Weakness"],
  ["progress", "progress", "Progress"],
  ["skills", "search", "Skill search"],
  ["sessions", "sessions", "Sessions & goals"],
  ["settings", "settings", "Settings"],
];

function TitleBar() {
  if (!inTauri) return <div className="titlebar" />;
  const win = async () => (await import("@tauri-apps/api/window")).getCurrentWindow();
  return (
    <div className="titlebar" data-tauri-drag-region>
      <button aria-label="Minimize" onClick={async () => (await win()).minimize()}>&#8211;</button>
      <button aria-label="Maximize" onClick={async () => (await win()).toggleMaximize()}>&#9633;</button>
      <button aria-label="Close" className="close" onClick={async () => (await win()).close()}>&#10005;</button>
    </div>
  );
}

export default function App() {
  // `#weakness` etc. opens a page directly (handy for reviews and screenshots)
  const [route, setRoute] = useState<Route>(() => {
    const h = window.location.hash.slice(1) as Route["page"];
    return NAV.some(([p]) => p === h) ? ({ page: h } as Route) : { page: "library" };
  });
  const [toast, setToast] = useState<AnalysisReady | null>(null);
  const [scan, setScan] = useState<ScanProgress | null>(null);
  const qc = useQueryClient();
  const installs = useQuery({ queryKey: ["installs"], queryFn: api.getInstalls });
  const streak = useQuery({ queryKey: ["streak"], queryFn: api.getStreak });
  const settings = useQuery({ queryKey: ["settings"], queryFn: api.getSettings });

  useEffect(() => {
    const subs = [
      onEvent<AnalysisReady>("analysis_ready", (a) => {
        qc.invalidateQueries();
        if (settings.data?.post_play_popup !== false) setToast(a);
      }),
      onEvent("library_changed", () => qc.invalidateQueries()),
      onEvent<ScanProgress>("scan_progress", (p) => setScan(p.phase === "done" ? null : p)),
      onEvent("settings_changed", () => qc.invalidateQueries({ queryKey: ["settings"] })),
    ];
    return () => { subs.forEach((p) => p.then((off) => off())); };
  }, [qc, settings.data?.post_play_popup]);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), 12_000);
    return () => clearTimeout(t);
  }, [toast]);

  const found = installs.data?.filter((i) => i.status !== "not_found") ?? [];
  const noInstalls = installs.isSuccess && found.length === 0;
  const watching = found.map((i) => i.client).join(" + ");

  let page;
  if (noInstalls && route.page !== "settings") page = <Welcome />;
  else
    switch (route.page) {
      case "library": page = <Library md5={route.md5} />; break;
      case "report": page = <Report scoreId={route.scoreId} />; break;
      case "replay": page = <Replay scoreId={route.scoreId} atMs={route.atMs} />; break;
      case "weakness": page = <Weakness />; break;
      case "progress": page = <Progress />; break;
      case "skills": page = <SkillSearch query={route.query} similarTo={route.similarTo} />; break;
      case "sessions": page = <Sessions />; break;
      case "settings": page = <SettingsPage />; break;
    }

  return (
    <NavCtx.Provider value={setRoute}>
      <div className="ambient" aria-hidden="true" />
      <div className="shell" style={{ ["--pink" as string]: settings.data?.accent ?? "#FF5C93" }}>
        <TitleBar />
        <div className="body">
          <nav className="glass nav" aria-label="Main">
            <div className="brand"><Logo /><span>O!Coach</span></div>
            {NAV.map(([p, icon, label]) => (
              <button key={p} className={`nav-item ${route.page === p ? "active" : ""}`} aria-current={route.page === p ? "page" : undefined} onClick={() => setRoute({ page: p } as Route)}>
                <Icon name={icon} />
                {label}
              </button>
            ))}
            <div className="streak-card">
              <div className="stat-label">Practice streak</div>
              <div className="num" style={{ fontSize: 24, fontWeight: 700 }}>
                {streak.data ? `${streak.data.current_days} ${streak.data.current_days === 1 ? "day" : "days"}` : "—"}
              </div>
              <div className="row" style={{ gap: 6, fontSize: 12, color: "var(--muted)" }}>
                <span className="dot" style={{ background: found.length ? "var(--green)" : "var(--dim)" }} />
                {scan ? `Scanning ${scan.client}: ${scan.phase}` : found.length ? `Watching ${watching}` : "No osu! install found"}
              </div>
            </div>
          </nav>
          <main className="main">{page}</main>
        </div>
      </div>
      {toast && (
        <div className="glass toast" role="status">
          <div className="row" style={{ alignItems: "flex-start", flexWrap: "nowrap" }}>
            <Grade g={toast.grade} size={40} />
            <div style={{ minWidth: 0, flex: 1 }}>
              <div className="eyebrow">New play analysed</div>
              <div className="ellipsis" style={{ fontWeight: 600 }}>{toast.title} [{toast.version}]</div>
              <div className="muted num" style={{ fontSize: 13 }}>
                {toast.accuracy.toFixed(2)}% · {toast.misses} {toast.misses === 1 ? "miss" : "misses"}{toast.ur != null && ` · ${fmtNum(toast.ur, 1)} UR`}{toast.pp != null && ` · ${Math.round(toast.pp)} pp`}
              </div>
              <div className="row" style={{ marginTop: 10, gap: 8 }}>
                <button className="btn primary small" onClick={() => { setRoute({ page: "report", scoreId: toast.score_id }); setToast(null); }}>Open report</button>
                <button className="btn small" onClick={() => setToast(null)}>Dismiss</button>
              </div>
            </div>
          </div>
        </div>
      )}
    </NavCtx.Provider>
  );
}
