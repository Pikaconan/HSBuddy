//! Local benchmark. Only synthetic events and this process's test window are used.
use hearthlens_lib::{
    card_db::CardDb,
    game_state::GameState,
    models::{Deck, DeckCardEntry},
    parser::parse_power_line,
    recorder::RecorderManager,
};
use serde_json::json;
use std::time::{Duration, Instant};

fn feed(gs: &mut GameState, db: &CardDb, line: &str) {
    let event = parse_power_line(&format!(
        "D 12:00:00.001 GameState.DebugPrintPower() - {line}"
    ))
    .unwrap();
    gs.apply_event(event, db, &[]);
}

fn deal(gs: &mut GameState, db: &CardDb, ids: &[String], hand: usize) {
    for event in [
        "CREATE_GAME",
        "GameEntity EntityID=1",
        "Player EntityID=2 PlayerID=1",
        "Player EntityID=3 PlayerID=2",
        "TAG_CHANGE Entity=GameEntity tag=STEP value=BEGIN_MULLIGAN",
    ] {
        feed(gs, db, event);
    }
    for (i, card) in ids.iter().enumerate() {
        feed(
            gs,
            db,
            &format!("FULL_ENTITY - Creating ID={} CardID={card}", 20 + i),
        );
        feed(gs, db, "    tag=CONTROLLER value=1");
        feed(gs, db, "    tag=ZONE value=DECK");
        if i < hand {
            feed(
                gs,
                db,
                &format!("TAG_CHANGE Entity={} tag=ZONE value=HAND", 20 + i),
            );
        }
    }
}

#[cfg(windows)]
#[path = "support/metrics.rs"]
mod metrics;

#[cfg(windows)]
mod win {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    use windows::{
        core::{w, HSTRING},
        Win32::UI::WindowsAndMessaging::*,
    };

    // No desktop or game capture. Paint a changing, off-screen 720p test window
    // on its own thread so the WGC message loop stays responsive.
    pub fn source(stop: Arc<AtomicBool>) -> (isize, std::thread::JoinHandle<()>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || unsafe {
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("HearthLens fixture"),
                WS_POPUP | WS_VISIBLE,
                -24000,
                -24000,
                1280,
                720,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            tx.send(window.0 as isize).unwrap();
            let mut msg = MSG::default();
            let mut i = 0;
            while !stop.load(Ordering::Relaxed) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                SetWindowTextW(window, &HSTRING::from(format!("Frame {i}"))).unwrap();
                i += 1;
                std::thread::sleep(std::time::Duration::from_millis(16));
            }
            DestroyWindow(window).unwrap();
        });
        (rx.recv().unwrap(), worker)
    }
}

#[cfg(windows)]
fn main() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let enabled = std::env::args().any(|arg| arg == "--record");
    let target = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
    let db = CardDb::new(target.clone(), "zhCN");
    let mut cards: Vec<_> = db.iter_cards().filter(|c| c.collectible).collect();
    cards.sort_by_key(|c| c.dbf_id);
    let ids: Vec<_> = cards[..15]
        .iter()
        .cycle()
        .take(30)
        .map(|c| c.card_id.clone())
        .collect();
    let deck = Deck {
        id: "fixture".into(),
        name: "Fixture".into(),
        format: 2,
        hero_class: "MAGE".into(),
        deck_code: String::new(),
        created_at: 0,
        updated_at: 0,
        hsguru_deck_id: None,
        hsguru_archetype: None,
        cards: cards[..15]
            .iter()
            .map(|c| DeckCardEntry {
                dbf_id: c.dbf_id,
                count: 2,
                sideboard_owner: None,
            })
            .collect(),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (hwnd, worker) = win::source(stop.clone());
    let mut recorder = RecorderManager::default();
    let output = target.join(format!("fixture-{}.mp4", uuid::Uuid::new_v4()));
    if enabled {
        recorder
            .start(
                hwnd,
                std::process::id(),
                output.clone(),
                "native60",
                "h264",
                "PLAYING",
            )
            .unwrap();
    }
    let mut gs = GameState::default();
    gs.set_active_deck(Some(deck.clone()));
    let initial = gs.snapshot(&db);
    let summary = gs.summary();
    let mut last = summary.clone();
    let mut samples = vec![];
    let mut scenarios = vec![];
    std::thread::sleep(Duration::from_millis(500));
    for scene in ["mulligan", "dense", "idle", "reconnect"] {
        let mut frames = Vec::new();
        let mut summaries = Vec::new();
        let mut times = vec![];
        let begin = Instant::now();
        let (cpu, mut peak) = metrics::metrics();
        let count = if scene == "idle" { 3 } else { 25 };
        for i in 0..count {
            match (scene, i) {
                ("mulligan", 0) => deal(&mut gs, &db, &ids, 4),
                ("mulligan", _) => feed(
                    &mut gs,
                    &db,
                    &format!("TAG_CHANGE Entity=20 tag=ZONE_POSITION value={}", i % 4 + 1),
                ),
                ("dense", 0) => feed(
                    &mut gs,
                    &db,
                    "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
                ),
                ("dense", _) => {
                    feed(
                        &mut gs,
                        &db,
                        &format!("TAG_CHANGE Entity={} tag=ZONE value=PLAY", i + 19),
                    );
                    feed(
                        &mut gs,
                        &db,
                        &format!("TAG_CHANGE Entity={} tag=ZONE value=HAND", i + 23),
                    );
                }
                ("reconnect", 0) => gs.set_scene("RESET".into()),
                ("reconnect", 1) => gs.set_scene("LOGIN".into()),
                ("reconnect", 2) => {
                    gs.set_scene("GAMEPLAY".into());
                    deal(&mut gs, &db, &ids, 6);
                    feed(
                        &mut gs,
                        &db,
                        "TAG_CHANGE Entity=GameEntity tag=STEP value=MAIN_READY",
                    );
                }
                ("reconnect", 24) => {
                    feed(&mut gs, &db, "TAG_CHANGE Entity=2 tag=PLAYSTATE value=WON");
                    gs.set_scene("HUB".into());
                }
                ("reconnect", _) => feed(
                    &mut gs,
                    &db,
                    &format!("TAG_CHANGE Entity=20 tag=COST value={}", i % 5),
                ),
                _ => {}
            }
            // Repeat pure computation for a useful percentile even for the 1 Hz timer.
            for _ in 0..40 {
                let start = Instant::now();
                let snap = std::hint::black_box(gs.snapshot(&db));
                times.push(start.elapsed().as_nanos());
                drop(snap);
            }
            let snap = gs.snapshot(&db);
            last.publish_change(&snap, |s| {
                summaries.push(s.clone());
                Ok::<_, ()>(())
            })
            .unwrap();
            assert_eq!(last, gs.summary());
            frames.push(snap);
            peak = peak.max(metrics::metrics().1);
            let deadline = Duration::from_millis((i + 1) * 3000 / count);
            std::thread::sleep(deadline.saturating_sub(begin.elapsed()));
        }
        times.sort_unstable();
        let cpu_pct = (metrics::metrics().0 - cpu) * 100.0 / begin.elapsed().as_secs_f64();
        println!(
            "{scene} p95={:.1}us cpu={cpu_pct:.2}% rss={:.1}MiB",
            times[times.len() * 95 / 100] as f64 / 1000.0,
            peak as f64 / 1048576.0
        );
        samples.push((scene, frames, summaries));
    }
    if enabled {
        println!("frames: {:?}", recorder.fps_metrics());
        let finished = recorder.stop().unwrap().unwrap();
        println!("synthetic video: {} bytes", finished.file_size_bytes);
        std::fs::remove_file(output).unwrap();
    }
    stop.store(true, Ordering::Relaxed);
    worker.join().unwrap();
    for (name, frames, summaries) in samples {
        scenarios.push(json!({"name":name, "frames": frames, "summaries": summaries}));
    }
    let data = json!({"initial":initial, "summary":summary, "deck":deck, "scenarios":scenarios});
    std::fs::write(
        target.join("game-updates.json"),
        serde_json::to_vec(&data).unwrap(),
    )
    .unwrap();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This benchmark needs Windows.");
}
