//! `ocoach` — the same engine as the app, from a terminal.
//!
//!   ocoach analyze <replay.osr> <map.osu>   analyse one replay, print JSON
//!   ocoach scan [--stable DIR] [--lazer DIR] [--data DIR]
//!                                           read your installs into a database
//!   ocoach report <score-id> [--data DIR]   post-play report as JSON
//!   ocoach scores [--data DIR]              list recent scores
//!   ocoach maps <query> [--data DIR]        search the library
//!
//! Everything is read-only towards osu!. `--data` defaults to ./ocoach-data.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use ocoach_core::contract::{Client, MapQuery, PageReq, ScoreQuery};
use ocoach_core::{secrets::MemorySecrets, Core, Dirs, NoEvents};

fn usage() -> ExitCode {
    eprintln!("usage:\n  ocoach analyze <replay.osr> <map.osu>\n  ocoach scan [--stable DIR] [--lazer DIR] [--data DIR]\n  ocoach report <score-id> [--data DIR]\n  ocoach scores [--data DIR]\n  ocoach maps <query> [--data DIR]");
    ExitCode::from(2)
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
        } else if a.starts_with("--") {
            skip = true;
        } else {
            out.push(a.clone());
        }
    }
    out
}

fn print<T: serde::Serialize>(v: &T) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().cloned() else { return usage() };
    let rest = &args[1..];
    let pos = positional(rest);
    if cmd == "analyze" {
        let (Some(osr), Some(osu)) = (pos.first(), pos.get(1)) else { return usage() };
        let run = || -> Result<ocoach_analysis::Analysis, String> {
            let rb = ocoach_readers::safe_fs::read_all(std::path::Path::new(osr)).map_err(|e| e.to_string())?;
            let mb = ocoach_readers::safe_fs::read_all(std::path::Path::new(osu)).map_err(|e| e.to_string())?;
            let rep = ocoach_readers::osr::parse(&rb, true).map_err(|e| e.to_string())?;
            ocoach_analysis::analyze(&rep, &mb, &Default::default()).map_err(|e| e.to_string())
        };
        return match run() {
            Ok(mut a) => {
                a.objects.clear(); // keep the output readable
                a.aim_points.clear();
                a.heatmap.points.clear();
                print(&a);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let data = PathBuf::from(flag(rest, "--data").unwrap_or_else(|| "ocoach-data".into()));
    let core = match Core::open(Dirs::new(&data, data.join("cache")), Arc::new(NoEvents), Arc::new(MemorySecrets::default())) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {}", e.message);
            return ExitCode::FAILURE;
        }
    };
    let result: Result<(), ocoach_core::contract::AppError> = (|| {
        match cmd.as_str() {
            "scan" => {
                if let Some(p) = flag(rest, "--stable") {
                    core.set_install_path(Client::Stable, &p)?;
                }
                if let Some(p) = flag(rest, "--lazer") {
                    core.set_install_path(Client::Lazer, &p)?;
                }
                for (client, r) in core.scan_all() {
                    match r {
                        Ok(s) => println!(
                            "{}: {} maps, {} scores, {} replays, {} collections",
                            client.as_str(),
                            s.maps,
                            s.scores,
                            s.replays_indexed,
                            s.collections
                        ),
                        Err(e) => println!("{}: {}", client.as_str(), e.message),
                    }
                }
                core.assign_sessions()?;
                let n = core.compute_missing_attrs(u32::MAX)?;
                println!("computed difficulty for {n} maps");
            }
            "report" => {
                let id = pos.first().ok_or_else(|| {
                    ocoach_core::contract::AppError::new(
                        ocoach_core::contract::ErrorCode::InvalidInput,
                        "give a score id (see `ocoach scores`)",
                    )
                })?;
                print(&core.get_report(id)?);
            }
            "scores" => {
                for s in core.list_scores(&ScoreQuery { page: PageReq { cursor: None, limit: Some(50) }, ..Default::default() })?.items {
                    println!("{}  {:>6.2}%  {:>2} miss  {}  {} [{}]", s.id, s.accuracy, s.misses, s.mods, s.title, s.version);
                }
            }
            "maps" => {
                let l = core.list_maps(&MapQuery { text: pos.join(" "), ..Default::default() })?;
                for e in &l.query_errors {
                    eprintln!("query: {}", e.message);
                }
                for m in l.page.items {
                    println!(
                        "{:>5}★  {:>4.0} BPM  {} - {} [{}]  {}",
                        m.stars.map(|s| format!("{s:.2}")).unwrap_or("?".into()),
                        m.bpm,
                        m.artist,
                        m.title,
                        m.version,
                        m.md5
                    );
                }
                println!("{} maps", l.page.total);
            }
            _ => {
                return Err(ocoach_core::contract::AppError::new(
                    ocoach_core::contract::ErrorCode::InvalidInput,
                    format!("unknown command {cmd}"),
                ))
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {}", e.message);
            ExitCode::FAILURE
        }
    }
}
