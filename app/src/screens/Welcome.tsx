import { useMutation, useQueryClient } from "@tanstack/react-query";
import { api, errorText, pickFolder } from "../api";
import type { Client } from "../bindings/Client";
import { Logo } from "../components/ui";

/** First run, when neither client was found automatically. */
export default function Welcome() {
  const qc = useQueryClient();
  const choose = useMutation({
    mutationFn: async (client: Client) => {
      const p = await pickFolder(client === "stable" ? "Choose your osu! folder (with osu!.db)" : "Choose your osu!lazer data folder (with client.realm)");
      if (!p) return null;
      await api.setInstallPath(client, p);
      return api.rescan();
    },
    onSuccess: () => qc.invalidateQueries(),
  });
  return (
    <div className="page" style={{ maxWidth: 720, paddingTop: 60 }}>
      <section className="glass panel" style={{ padding: 32, display: "flex", flexDirection: "column", gap: 16, alignItems: "flex-start" }}>
        <Logo size={44} />
        <h1 className="h1">Welcome to O!Coach</h1>
        <p className="muted" style={{ margin: 0 }}>
          O!Coach reads your osu! replays and maps, read-only, and turns them into reports, a skill profile and practice picks.
          It did not find osu! in the usual places. Point it at your install:
        </p>
        <div className="row">
          <button className="btn primary" onClick={() => choose.mutate("stable")}>Choose osu!stable folder</button>
          <button className="btn" onClick={() => choose.mutate("lazer")}>Choose osu!lazer folder</button>
        </div>
        <p className="dim" style={{ margin: 0, fontSize: 13 }}>
          stable is usually <code>%LOCALAPPDATA%\osu!</code>. lazer keeps its data in <code>%APPDATA%\osu</code>.
        </p>
        {choose.isError && <div className="query-err">{errorText(choose.error)}</div>}
      </section>
    </div>
  );
}
