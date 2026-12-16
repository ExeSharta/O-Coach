import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, errorText, pickFolder } from "../api";
import type { Client } from "../bindings/Client";
import type { Settings as S } from "../bindings/Settings";
import { Seg, Toggle, fmtAgo } from "../components/ui";

const ACCENTS = ["#FF5C93", "#4FD1E8", "#FFC857", "#6EE7A8", "#B18CFF"];

export default function Settings() {
  const qc = useQueryClient();
  const s = useQuery({ queryKey: ["settings"], queryFn: api.getSettings });
  const installs = useQuery({ queryKey: ["installs"], queryFn: api.getInstalls });
  const status = useQuery({ queryKey: ["api-status"], queryFn: api.apiStatus, refetchInterval: 5000 });
  const save = useMutation({ mutationFn: (n: S) => api.setSettings(n), onSuccess: (n) => qc.setQueryData(["settings"], n) });
  const rescan = useMutation({ mutationFn: api.rescan, onSuccess: () => qc.invalidateQueries() });
  const setPath = useMutation({
    mutationFn: async (client: Client) => {
      const p = await pickFolder(client === "stable" ? "Choose your osu! folder (with osu!.db)" : "Choose your osu!lazer data folder (with client.realm)");
      return p ? api.setInstallPath(client, p) : null;
    },
    onSuccess: () => { qc.invalidateQueries({ queryKey: ["installs"] }); rescan.mutate(); },
  });
  const [cid, setCid] = useState("");
  const [secret, setSecret] = useState("");
  const configure = useMutation({ mutationFn: () => api.apiConfigure(cid, secret), onSuccess: () => { setSecret(""); status.refetch(); } });
  const signIn = useMutation({ mutationFn: api.apiSignIn, onSuccess: () => { status.refetch(); qc.invalidateQueries({ queryKey: ["progress"] }); } });
  const signOut = useMutation({ mutationFn: api.apiSignOut, onSuccess: () => status.refetch() });

  const set = (patch: Partial<S>) => s.data && save.mutate({ ...s.data, ...patch });
  const b = status.data?.budget;
  const err = setPath.error ?? rescan.error ?? save.error;

  return (
    <div className="page" style={{ maxWidth: 980 }}>
      <header className="spread" style={{ paddingTop: 6 }}>
        <div><div className="eyebrow">Reads your osu! files; never changes them</div><h1 className="h1">Settings</h1></div>
        <button className="btn" onClick={() => rescan.mutate()} disabled={rescan.isPending}>{rescan.isPending ? "Scanning…" : "Re-detect clients"}</button>
      </header>
      {err && <div className="glass panel err-banner">{errorText(err)}</div>}

      <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div><h2 className="h2">Clients</h2><div className="muted" style={{ fontSize: 13 }}>Pick which osu! installs O!Coach reads. It only opens their files read-only and never touches the game while it runs.</div></div>
        {installs.data?.map((i) => (
          <div key={i.client} className="sub spread">
            <div style={{ minWidth: 0 }}>
              <div className="row" style={{ gap: 8 }}><b>osu!{i.client}</b>
                <span className="pill" style={{ color: i.status === "ok" ? "var(--green)" : i.status === "error" ? "var(--pink)" : "var(--dim)" }}>{i.status === "ok" ? "Found" : i.status === "error" ? "Problem" : "Not found"}</span>
                {i.status === "ok" && <span className="dim num" style={{ fontSize: 12 }}>{i.maps.toLocaleString()} maps · {i.scores.toLocaleString()} scores{i.last_scan_at && ` · read ${fmtAgo(i.last_scan_at)}`}</span>}
              </div>
              <div className="muted ellipsis num" style={{ fontSize: 13 }}>{i.path || "—"}</div>
              {i.detail && <div className="query-err">{i.detail}</div>}
              <div className="dim" style={{ fontSize: 12 }}>{i.client === "stable" ? "Reads Songs, osu!.db, scores.db, collection.db and new replays in Data/r." : "Reads a copy of the lazer database and watches for new scores."}</div>
            </div>
            <button className="btn small" onClick={() => setPath.mutate(i.client)}>Choose folder</button>
          </div>
        ))}
        {s.data && (
          <>
            <div className="spread">
              <div><div style={{ fontWeight: 600 }}>Where added maps go</div><div className="muted" style={{ fontSize: 13 }}>“Add .osz” hands the file to this client’s own importer, like a double-click.</div></div>
              <Seg label="Add target" value={s.data.add_target} onChange={(v) => set({ add_target: v })} options={[["stable", "stable"], ["lazer", "lazer"], ["both", "Both"]]} />
            </div>
            <div className="spread">
              <div><div style={{ fontWeight: 600 }}>Primary client for pp</div><div className="muted" style={{ fontSize: 13 }}>Judgements always follow the client the play came from.</div></div>
              <Seg label="pp mode" value={s.data.pp_mode} onChange={(v) => set({ pp_mode: v })} options={[["stable", "stable"], ["lazer", "lazer"]]} />
            </div>
          </>
        )}
      </section>

      <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div className="spread">
          <div><h2 className="h2">osu! account</h2><div className="muted" style={{ fontSize: 13 }}>Official osu! API, your account only. Used for pp and rank history, top plays and community tags.</div></div>
          <span className="pill" style={{ color: status.data?.signed_in ? "var(--green)" : "var(--dim)" }}>{status.data?.signed_in ? `Connected as ${status.data.username ?? "you"}` : status.data?.configured ? "Not signed in" : "Not set up"}</span>
        </div>
        {!status.data?.signed_in && (
          <div className="sub" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
            <div className="muted" style={{ fontSize: 13 }}>
              1. On osu.ppy.sh go to Settings → OAuth → New OAuth Application.<br />
              2. Name it “O!Coach” and set the callback URL to <code style={{ color: "var(--text)" }}>http://127.0.0.1:7270/callback</code>.<br />
              3. Paste the client ID and secret here. The secret is kept in Windows Credential Manager, not in a file.
            </div>
            <div className="row" style={{ flexWrap: "nowrap" }}>
              <input className="field num" placeholder="Client ID" value={cid} onChange={(e) => setCid(e.target.value)} />
              <input className="field" type="password" placeholder="Client secret" value={secret} onChange={(e) => setSecret(e.target.value)} />
              <button className="btn small" disabled={!cid || !secret} onClick={() => configure.mutate()}>Save</button>
            </div>
            {configure.isError && <div className="query-err">{errorText(configure.error)}</div>}
            <div className="row">
              <button className="btn primary" disabled={!status.data?.configured || signIn.isPending} onClick={() => signIn.mutate()}>{signIn.isPending ? "Waiting for the browser…" : "Sign in with osu!"}</button>
              {signIn.isError && <span className="query-err">{errorText(signIn.error)}</span>}
            </div>
          </div>
        )}
        {status.data?.signed_in && <div><button className="btn" onClick={() => signOut.mutate()}>Disconnect</button></div>}
        {b && (
          <div className="spread">
            <div><div style={{ fontWeight: 600 }}>API budget</div><div className="muted" style={{ fontSize: 13 }}>Stays well under {b.limit_per_minute} requests a minute, about one a second.{b.resting_ms ? ` Resting for ${Math.ceil(b.resting_ms / 1000)} s after a rate-limit reply.` : ""}</div></div>
            <div style={{ width: 160 }}>
              <div className="num" style={{ textAlign: "right", fontWeight: 700 }}>{b.used_last_minute} / {b.limit_per_minute}</div>
              <div className="bar"><div style={{ width: `${(100 * b.used_last_minute) / b.limit_per_minute}%`, background: "var(--cyan)" }} /></div>
            </div>
          </div>
        )}
      </section>

      {s.data && (
        <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <h2 className="h2">Coach</h2>
          <div className="spread"><div><div style={{ fontWeight: 600 }}>Post-play popup</div><div className="muted" style={{ fontSize: 13 }}>Show a short summary seconds after each pass.</div></div><Toggle label="Post-play popup" on={s.data.post_play_popup} onChange={(v) => set({ post_play_popup: v })} /></div>
          <div className="spread"><div><div style={{ fontWeight: 600 }}>Break reminders</div><div className="muted" style={{ fontSize: 13 }}>Suggest a break when UR keeps rising in a session.</div></div><Toggle label="Break reminders" on={s.data.break_reminder_minutes != null} onChange={(v) => set({ break_reminder_minutes: v ? 60 : null })} /></div>
          <div className="spread"><div><div style={{ fontWeight: 600 }}>Session gap</div><div className="muted" style={{ fontSize: 13 }}>Plays further apart than this start a new session.</div></div><Seg label="Session gap" value={s.data.session_gap_minutes} onChange={(v) => set({ session_gap_minutes: v })} options={[[15, "15 min"], [30, "30 min"], [60, "1 h"]]} /></div>
          <div className="spread"><div><div style={{ fontWeight: 600 }}>Accent colour</div><div className="muted" style={{ fontSize: 13 }}>Tints buttons and highlights.</div></div>
            <div className="row" style={{ gap: 8 }}>{ACCENTS.map((c) => <button key={c} aria-label={`Accent ${c}`} onClick={() => set({ accent: c })} style={{ width: 28, height: 28, borderRadius: "50%", background: c, border: s.data!.accent === c ? "3px solid white" : "1px solid var(--edge)", cursor: "pointer" }} />)}</div>
          </div>
        </section>
      )}

      <section className="glass panel" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        <h2 className="h2">Safety</h2>
        {[
          ["Never inside the game", "No injection, hooks, memory reading or writing, input automation or in-game overlays."],
          ["Read-only files", "Replays, maps and databases are only read. Lazer's database is copied first and the copy is read. Maps go in through the client's own import."],
          ["Live overlays off", "Live UR and pp overlays are not built. They stay out unless osu! support says yes in writing."],
        ].map(([t, d]) => <div key={t} className="sub"><div style={{ fontWeight: 600 }}>{t}</div><div className="muted" style={{ fontSize: 13 }}>{d}</div></div>)}
      </section>
    </div>
  );
}
