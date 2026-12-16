//! End-to-end: a fake osu!stable install on disk → scan → analyse → report,
//! heatmap, sessions, profile and picks. Also proves the scan never writes
//! into the game folder.

use std::path::Path;
use std::sync::Arc;

use ocoach_analysis::map::{fixture::MAP, prepare, Pos};
use ocoach_core::contract::*;
use ocoach_core::{secrets::MemorySecrets, Core, Dirs, NoEvents};
use ocoach_readers::mods::Mods;
use ocoach_readers::osr::Frame;

fn md5_hex(b: &[u8]) -> String {
    ocoach_core::util::md5_hex(b)
}

fn frames_text(frames: &[Frame]) -> String {
    let mut s = String::from("0|256|-500|0,-1|256|-500|0,");
    let mut t = 0i64;
    for f in frames {
        let ft = f.time_ms.round() as i64;
        s.push_str(&format!("{}|{}|{}|{},", ft - t, f.x, f.y, f.keys));
        t = ft;
    }
    s.push_str("-12345|0|0|4242,");
    s
}

/// Windows ticks for a Unix ms time.
fn ticks(ms: i64) -> i64 {
    ms * 10_000 + 621_355_968_000_000_000
}

fn snapshot(dir: &Path) -> Vec<(String, u64, std::time::SystemTime)> {
    let mut v = Vec::new();
    for e in walk(dir) {
        let m = std::fs::metadata(&e).unwrap();
        v.push((e.to_string_lossy().into_owned(), m.len(), m.modified().unwrap()));
    }
    v.sort();
    v
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[test]
fn stable_install_to_report() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("osu!");
    let song_dir = game.join("Songs").join("456 Artist - Title");
    std::fs::create_dir_all(&song_dir).unwrap();
    std::fs::create_dir_all(game.join("Data").join("r")).unwrap();
    let map_md5 = md5_hex(MAP.as_bytes());
    std::fs::write(song_dir.join("map.osu"), MAP).unwrap();
    std::fs::write(game.join("osu!.db"), ocoach_readers::osu_db::fixture::write_db(20250107, &[(&map_md5, 0)])).unwrap();

    // two plays an hour apart: one with a 100 and an overshoot miss, one clean
    let m = prepare(MAP.as_bytes(), Mods(0)).unwrap();
    let now = ocoach_core::util::now_ms();
    let f1 = ocoach_analysis::judge::tests_support::synth(
        &m,
        |i| if i == 2 { 50.0 } else { 0.0 },
        |i, p| if i == 6 { Pos::new(p.x - 60.0, p.y) } else { p },
    );
    let f2 = ocoach_analysis::judge::tests_support::synth(&m, |_| 0.0, |_, p| p);
    let r1 = ocoach_readers::osr::fixture::write_osr_for(
        &map_md5,
        "aaaa1111",
        &frames_text(&f1),
        [9, 1, 0, 0, 0, 1],
        6,
        0,
        ticks(now - 3_600_000),
    );
    let r2 = ocoach_readers::osr::fixture::write_osr_for(
        &map_md5,
        "bbbb2222",
        &frames_text(&f2),
        [11, 0, 0, 0, 0, 0],
        14,
        0,
        ticks(now - 60_000),
    );
    std::fs::write(game.join("Data").join("r").join(format!("{map_md5}-1.osr")), &r1).unwrap();
    std::fs::write(game.join("Data").join("r").join(format!("{map_md5}-2.osr")), &r2).unwrap();
    let before = snapshot(&game);

    let core =
        Core::open(Dirs::new(tmp.path().join("data"), tmp.path().join("cache")), Arc::new(NoEvents), Arc::new(MemorySecrets::default()))
            .unwrap();
    let inst = core.set_install_path(Client::Stable, &game.to_string_lossy()).unwrap();
    assert_eq!(inst.status, InstallStatus::Ok);

    let results = core.scan_all();
    let (_, r) = results.iter().find(|(c, _)| *c == Client::Stable).unwrap();
    let summary = r.as_ref().unwrap();
    assert_eq!((summary.maps, summary.scores, summary.replays_indexed), (1, 2, 2));
    core.assign_sessions().unwrap();

    // library + search
    assert_eq!(core.compute_missing_attrs(10).unwrap(), 1);
    let list = core.list_maps(&MapQuery { text: "ar>=9 artist".into(), ..Default::default() }).unwrap();
    assert_eq!(list.page.total, 1, "{:?}", list.query_errors);
    let ms = &list.page.items[0];
    assert!(ms.stars.unwrap() > 0.0);
    assert_eq!(ms.play_count, 2);
    assert!(ms.tags.iter().any(|t| t == "streams" || t == "jumps"), "{:?}", ms.tags);
    let bad = core.list_maps(&MapQuery { text: "stars>abc".into(), ..Default::default() }).unwrap();
    assert_eq!(bad.query_errors.len(), 1);

    let detail = core.get_map(&map_md5, Some("HR")).unwrap();
    assert!(detail.attrs.ar > 9.0, "HR raises AR");
    assert_eq!(detail.pp_table.len(), 5);
    assert_eq!(detail.scores.len(), 2);

    // scores + analysis
    let page = core.list_scores(&ScoreQuery::default()).unwrap();
    assert_eq!(page.total, 2);
    let first = page.items.iter().find(|s| s.misses == 1).unwrap().id.clone();
    let report = core.get_report(&first).unwrap();
    assert!(report.judged_match, "the judge reproduces osu!'s own counts");
    assert_eq!(report.counts.miss, 1);
    assert!(report.cause_summary.iter().any(|c| c.cause == Cause::Overshoot));
    assert!(report.if_fc_pp >= report.pp);
    assert_eq!(report.personal_rank, 2);
    let clean = page.items.iter().find(|s| s.misses == 0).unwrap().id.clone();
    let clean_report = core.get_report(&clean).unwrap();
    assert!(clean_report.judged_match);
    assert_eq!(clean_report.personal_rank, 1);

    // replay viewer data
    let meta = core.get_replay_meta(&first).unwrap();
    assert_eq!(meta.objects.len(), 11);
    let bin = core.get_replay_frames_bin(&first, Some(1000.0), Some(2000.0)).unwrap();
    assert_eq!(bin.len() % 16, 0);
    assert!(!bin.is_empty());
    let t0 = f32::from_le_bytes(bin[0..4].try_into().unwrap());
    assert!(t0 >= 1000.0);

    // heatmap over both plays
    let hm = core
        .get_heatmap(&HeatmapQuery { score_id: None, last_n: Some(10), min_jump_px: None, pattern: None, max_points: Some(100) })
        .unwrap();
    assert!(hm.points.len() >= 10, "{}", hm.points.len());

    // sessions: both plays within the 30-minute gap? no: an hour apart, so two sessions
    let sessions = core.list_sessions(0, now + 1).unwrap();
    assert_eq!(
        sessions.len(),
        2,
        "{:?} {:?}",
        sessions.iter().map(|s| (s.start_at, s.end_at, s.plays.len())).collect::<Vec<_>>(),
        core.list_scores(&ScoreQuery::default()).unwrap().items.iter().map(|s| s.played_at).collect::<Vec<_>>()
    );
    let streak = core.get_streak(0).unwrap();
    assert!(streak.current_days >= 1);
    let act = core.get_activity(7, 0).unwrap();
    assert_eq!(act.len(), 7);
    assert_eq!(act.iter().map(|d| d.plays).sum::<u32>(), 2);
    let week = core.get_weekly_report(now, 0).unwrap();
    assert!(week.plays >= 1);

    // coaching
    let prof = core.get_skill_profile().unwrap();
    assert_eq!(prof.plays_used, 2);
    assert!(prof.axes.iter().any(|a| a.axis == "accuracy"));
    let picks = core.search_by_skill(&SkillQuery { stars_min: Some(0.0), stars_max: Some(20.0), ..Default::default() }).unwrap();
    assert_eq!(picks.total, 1);
    assert!(picks.items[0].pp_ss.is_some());

    // covers: the fixture has no background, which is a clean NotFound
    assert_eq!(core.get_cover(&map_md5).unwrap_err().code, ErrorCode::NotFound);

    // a new replay dropped in Data/r is picked up by the import path
    let r3 = ocoach_readers::osr::fixture::write_osr_for(&map_md5, "cccc3333", &frames_text(&f2), [11, 0, 0, 0, 0, 0], 14, 0, ticks(now));
    let p3 = game.join("Data").join("r").join(format!("{map_md5}-3.osr"));
    std::fs::write(&p3, &r3).unwrap();
    let ready = core.import_replay_file(&p3).unwrap();
    assert_eq!(ready.misses, 0);
    assert_eq!(core.list_scores(&ScoreQuery::default()).unwrap().total, 3);
    std::fs::remove_file(&p3).unwrap();

    // nothing in the game folder changed
    assert_eq!(before, snapshot(&game), "O!Coach must never write to the game folder");
}
