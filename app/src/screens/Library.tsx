import { useEffect, useMemo, useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { api, errorText, pickFile } from "../api";
import type { MapSummary } from "../bindings/MapSummary";
import { Bars } from "../components/charts";
import { Cover, Empty, ErrorBox, Grade, Seg, fmtLen } from "../components/ui";
import { useNav } from "../nav";

const CHIPS: [string, string][] = [
  ["All", ""],
  ["Jumps", "tag=jumps"],
  ["Streams", "tag=streams"],
  ["Tech", "tag=sliders"],
  ["Played this week", "days<7"],
  ["Not played", "played=no"],
  ["S or better", "rank=S"],
];

function useDebounced<T>(v: T, ms: number): T {
  const [d, setD] = useState(v);
  useEffect(() => { const t = setTimeout(() => setD(v), ms); return () => clearTimeout(t); }, [v, ms]);
  return d;
}

export default function Library({ md5 }: { md5?: string }) {
  const [text, setText] = useState("");
  const [chip, setChip] = useState("");
  const [client, setClient] = useState<"both" | "stable" | "lazer">("both");
  const [view, setView] = useState<"grid" | "list">("grid");
  const [sort, setSort] = useState("title");
  const [limit, setLimit] = useState(60);
  const [selected, setSelected] = useState<string | undefined>(md5);
  const [notice, setNotice] = useState<string | null>(null);
  const q = useDebounced([text, chip, client === "both" ? "" : `client=${client}`].filter(Boolean).join(" "), 200);

  const maps = useQuery({
    queryKey: ["maps", q, sort, limit],
    queryFn: () => api.listMaps({ text: q, sort, descending: sort === "stars" || sort === "played", page: { cursor: 0, limit }, mods: null }),
    placeholderData: (p) => p,
  });
  const collections = useQuery({ queryKey: ["collections"], queryFn: api.listCollections });
  const smart = collections.data?.filter((c) => c.smart_query) ?? [];
  const items = maps.data?.page.items ?? [];
  const sel = selected ?? items[0]?.md5;

  const addMap = useMutation({
    mutationFn: async () => {
      const p = await pickFile("Choose a downloaded beatmap", ["osz"]);
      return p ? api.importOsz(p) : null;
    },
    onSuccess: (r) => r && setNotice(r.map((x) => x.detail).join(" ")),
    onError: (e) => setNotice(errorText(e)),
  });
  const saveSmart = useMutation({
    mutationFn: () => api.saveSmartCollection(prompt("Name this smart collection") || "My filter", q),
    onSuccess: () => collections.refetch(),
  });

  return (
    <div className="page">
      <header className="spread" style={{ paddingTop: 6 }}>
        <div>
          <div className="eyebrow num">{maps.data ? `${maps.data.page.total.toLocaleString()} maps` : "Loading your library"}</div>
          <h1 className="h1">Library</h1>
        </div>
        <div className="row">
          <button className="btn ghost" onClick={() => q && saveSmart.mutate()} disabled={!q}>Save as smart collection</button>
          <button className="btn primary" onClick={() => addMap.mutate()} title="Hands a downloaded .osz to osu! to import, like a double-click">Add .osz</button>
        </div>
      </header>
      {notice && <div className="glass panel row" style={{ justifyContent: "space-between" }}><span>{notice}</span><button className="btn small" onClick={() => setNotice(null)}>OK</button></div>}

      <div className="row">
        <label className="glass search">
          <span style={{ position: "absolute", left: -9999 }}>Search your library</span>
          <svg width="18" height="18" viewBox="0 0 16 16" fill="none" stroke="#B7BCD4" strokeWidth="1.6" strokeLinecap="round"><path d="M7 3a4 4 0 1 0 0 8a4 4 0 1 0 0-8M10 10l4 4" /></svg>
          <input value={text} onChange={(e) => setText(e.target.value)} placeholder="Search: stars>5 ar>=9 bpm<200 tag=streams camellia" spellCheck={false} />
        </label>
        <Seg label="Client" value={client} onChange={setClient} options={[["both", "Both"], ["stable", "stable"], ["lazer", "lazer"]]} />
        <Seg label="View" value={view} onChange={setView} options={[["grid", "Grid"], ["list", "List"]]} />
        <select className="field" style={{ width: 150, borderRadius: 999 }} value={sort} onChange={(e) => setSort(e.target.value)} aria-label="Sort">
          <option value="title">Title</option><option value="artist">Artist</option><option value="stars">Stars</option>
          <option value="bpm">BPM</option><option value="length">Length</option><option value="played">Last played</option>
        </select>
      </div>
      {maps.data?.query_errors.map((e, i) => <div key={i} className="query-err">“{text.slice(e.start, e.end) || q.slice(e.start, e.end)}”: {e.message}</div>)}

      <div className="row" style={{ gap: 8 }}>
        {CHIPS.map(([label, frag]) => <button key={label} className={`chip ${chip === frag ? "on" : ""}`} onClick={() => setChip(frag)}>{label}</button>)}
        {smart.map((c) => <button key={c.id} className={`chip ${chip === c.smart_query ? "on" : ""}`} onClick={() => setChip(c.smart_query!)}>Smart: {c.name}</button>)}
      </div>

      {maps.isError && <ErrorBox error={maps.error} />}
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0, 1fr) 380px", gap: 14, alignItems: "start" }}>
        <div>
          {maps.isSuccess && items.length === 0 && <Empty title="No maps match">Try fewer filters, or clear the search.</Empty>}
          {view === "grid" ? (
            <div className="grid" style={{ gridTemplateColumns: "repeat(auto-fill, minmax(220px, 1fr))" }}>
              {items.map((m) => <MapCard key={m.md5} m={m} on={m.md5 === sel} onClick={() => setSelected(m.md5)} />)}
            </div>
          ) : (
            <div className="glass" style={{ padding: 8 }}>
              {items.map((m) => (
                <div key={m.md5} className="list-row" style={{ gridTemplateColumns: "36px minmax(0,1fr) 70px 70px 60px", cursor: "pointer", background: m.md5 === sel ? "rgba(255,255,255,0.05)" : undefined }} onClick={() => setSelected(m.md5)}>
                  <Grade g={m.best_grade} />
                  <div style={{ minWidth: 0 }}><div className="ellipsis" style={{ fontWeight: 600 }}>{m.title}</div><div className="ellipsis muted" style={{ fontSize: 13 }}>{m.artist} · [{m.version}]</div></div>
                  <span className="num" style={{ color: "var(--yellow)" }}>{m.stars?.toFixed(2) ?? "?"}★</span>
                  <span className="num muted">{Math.round(m.bpm)} BPM</span>
                  <span className="num muted">{fmtLen(m.length_ms)}</span>
                </div>
              ))}
            </div>
          )}
          {maps.data?.page.next_cursor != null && (
            <div style={{ textAlign: "center", marginTop: 14 }}><button className="btn" onClick={() => setLimit((l) => l + 60)}>Show more</button></div>
          )}
        </div>
        {sel && <MapPanel md5={sel} />}
      </div>
    </div>
  );
}

function MapCard({ m, on, onClick }: { m: MapSummary; on: boolean; onClick: () => void }) {
  return (
    <article className={`glass card ${on ? "sel" : ""}`} onClick={onClick} tabIndex={0} onKeyDown={(e) => e.key === "Enter" && onClick()}>
      <Cover md5={m.cover_key} />
      <div className="card-body">
        <div className="row" style={{ justifyContent: "space-between", alignItems: "flex-start", flexWrap: "nowrap", gap: 10 }}>
          <div style={{ minWidth: 0 }}>
            <div className="ellipsis" style={{ fontFamily: "var(--font-display)", fontWeight: 600, fontSize: 15 }}>{m.title}</div>
            <div className="ellipsis muted" style={{ fontSize: 13 }}>{m.artist} · [{m.version}]</div>
          </div>
          <Grade g={m.best_grade} />
        </div>
        <div className="row" style={{ gap: 6 }}>
          <span className="pill" style={{ color: "var(--yellow)" }}>{m.stars != null ? `${m.stars.toFixed(2)}★` : "…★"}</span>
          <span className="pill">{Math.round(m.bpm)} BPM</span>
          <span className="pill">{fmtLen(m.length_ms)}</span>
        </div>
      </div>
    </article>
  );
}

function MapPanel({ md5 }: { md5: string }) {
  const nav = useNav();
  const [mods, setMods] = useState("");
  const d = useQuery({ queryKey: ["map", md5, mods], queryFn: () => api.getMap(md5, mods), placeholderData: (p) => (p?.summary.md5 === md5 ? p : undefined) });
  const best = useMemo(() => d.data?.scores[0], [d.data]);
  const last = useMemo(() => d.data?.scores.slice().sort((a, b) => b.played_at - a.played_at)[0], [d.data]);
  if (d.isError) return <ErrorBox error={d.error} />;
  if (!d.data) return <div className="glass panel" style={{ minHeight: 420 }} />;
  const { summary: m, attrs, pp_table, density, hardest_section } = d.data;
  const hard = hardest_section ? `${fmtLen(hardest_section.start_ms)}–${fmtLen(hardest_section.end_ms)}` : null;
  return (
    <section className="glass" style={{ overflow: "hidden", position: "sticky", top: 0 }}>
      <Cover md5={m.cover_key} large />
      <div style={{ padding: 18, display: "flex", flexDirection: "column", gap: 14 }}>
        <div>
          <div style={{ font: "600 20px var(--font-display)" }}>{m.title}</div>
          <div className="muted" style={{ fontSize: 13 }}>{m.artist} · mapped by {m.mapper} · {m.status}</div>
          <div className="row" style={{ gap: 6, marginTop: 8 }}>
            <span className="pill">[{m.version}]</span>
            {m.in_stable && <span className="pill">stable</span>}
            {m.in_lazer && <span className="pill">lazer</span>}
            {m.tags.map((t) => <span key={t} className="pill" style={{ color: "var(--cyan)" }}>{t}</span>)}
          </div>
        </div>
        <Seg label="Mods" value={mods} onChange={setMods} options={[["", "NM"], ["HR", "HR"], ["DT", "DT"], ["HDDT", "HDDT"], ["EZ", "EZ"]]} />
        <div className="grid g4" style={{ gap: 8 }}>
          {([["AR", attrs.ar], ["CS", attrs.cs], ["OD", attrs.od], ["HP", attrs.hp]] as const).map(([k, v]) => (
            <div key={k} className="sub" style={{ padding: 10 }}><div className="stat-label">{k}</div><div className="num" style={{ fontSize: 16, fontWeight: 700 }}>{Math.round(v * 10) / 10}</div></div>
          ))}
        </div>
        <div>
          <div className="stat-label">Density{hard && ` · hardest section ${hard}`}</div>
          <Bars values={density.map((p) => p.objects_per_sec)} height={60} highlight={(i) => (hardest_section && density[i].time_ms >= hardest_section.start_ms && density[i].time_ms <= hardest_section.end_ms ? "#FF5C93" : undefined)} />
        </div>
        <div>
          <div className="stat-label" style={{ marginBottom: 6 }}>pp at accuracy · {attrs.stars.toFixed(2)}★</div>
          <div className="grid" style={{ gridTemplateColumns: `repeat(${pp_table.length}, 1fr)`, gap: 6 }}>
            {pp_table.map((p) => (
              <div key={p.accuracy} className="sub" style={{ padding: 8, textAlign: "center" }}>
                <div className="dim" style={{ fontSize: 12 }}>{p.accuracy === 100 ? "SS" : `${p.accuracy}%`}</div>
                <div className="num" style={{ fontWeight: 700 }}>{Math.round(p.pp)}</div>
              </div>
            ))}
          </div>
        </div>
        {best ? (
          <div className="sub row" style={{ justifyContent: "space-between" }}>
            <div><div className="stat-label">Your best</div><div className="num" style={{ fontWeight: 600 }}>{best.grade} · {best.accuracy.toFixed(2)}%{best.pp != null && ` · ${Math.round(best.pp)} pp`}</div></div>
            <Grade g={best.grade} size={40} />
          </div>
        ) : <div className="sub muted">You have not played this map yet.</div>}
        <div className="row" style={{ gap: 10 }}>
          <button className="btn primary" disabled={!last} onClick={() => last && nav({ page: "report", scoreId: last.id })}>Open last report</button>
          <button className="btn" onClick={() => nav({ page: "skills", similarTo: m.md5 })}>Similar maps</button>
        </div>
      </div>
    </section>
  );
}
