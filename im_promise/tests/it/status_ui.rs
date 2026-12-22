//! The status squares in real egui frames: hover, the grid's words, the look.

use std::io;
use std::time::Duration;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use im_promise::{Follow, Promise, Settings, Spec, Statuses, Unit};

use crate::Bench;
use crate::status::Quiet;

#[derive(Statuses)]
struct Panel {
    idle: Promise<u32, io::Error>,
    waiting: Promise<u32, io::Error>,
    done: Promise<u32, io::Error>,
    failed: Promise<u32, io::Error>,
    jobs: Vec<Promise<u32, io::Error>>,
    changes: Follow<u32>,
}

/// Every state at once, 3 s after the calls began.
fn panel(bench: &Bench) -> Panel {
    let panel = Panel {
        idle: Promise::empty("idle"),
        waiting: Promise::call_with(&bench.runtime, Spec::command("load"), |progress| {
            progress.set(3, Some(12), Unit::Items);
            std::future::pending()
        }),
        done: Promise::call(&bench.runtime, Spec::command("save"), || async { Ok(1) }),
        failed: Promise::call(&bench.runtime, Spec::command("connect"), || async {
            Err(io::Error::other("the host refused"))
        }),
        jobs: (0..3).map(|_| Promise::done(1, "job")).collect(),
        changes: Follow::spawn(&bench.runtime, "changes", || Quiet),
    };
    bench.manual.settle();
    bench.manual.advance(Duration::from_secs(3));
    bench.manual.settle();
    panel
}

#[test]
fn a_square_tells_its_details_on_hover() {
    let bench = Bench::new(Settings::default());
    let mut panel = panel(&bench);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(300.0, 200.0))
        .build_ui(move |ui| {
            panel.failed.status_ui(ui);
        });
    let details = "connect\nfailed after 0 ms: the host refused";
    let square = harness.get_by_label(details);
    assert_eq!(harness.query_all_by_label(details).count(), 1);
    square.hover();
    harness.run();
    // the square and its tooltip
    assert_eq!(harness.query_all_by_label(details).count(), 2);
}

#[test]
fn a_time_on_hover_moves_without_a_wake() {
    let bench = Bench::new(Settings::default());
    let mut panel = panel(&bench);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(300.0, 200.0))
        .build_ui(move |ui| {
            panel.waiting.status_ui(ui);
        });
    harness.step();
    let delay = |harness: &Harness<'_>| {
        harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    assert_eq!(delay(&harness), Duration::MAX, "a square alone is still");
    harness
        .get_by_label_contains("waiting 3.0 s, 3 of 12")
        .hover();
    for _ in 0..8 {
        harness.step();
    }
    assert!(delay(&harness) <= Duration::from_millis(250));
}

#[test]
fn a_struct_draws_a_square_or_a_line_each() {
    let bench = Bench::new(Settings::default());
    let mut panel = panel(&bench);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(420.0, 260.0))
        .build_ui(move |ui| {
            ui.horizontal(|ui| {
                ui.label("Row");
                panel.status_ui(ui);
                ui.label("after it");
            });
            ui.separator();
            panel.status_grid(ui);
        });
    harness.step();
    assert_eq!(
        harness.query_all_by_label_contains("jobs[1] (job)").count(),
        2
    );
    harness.get_by_label("jobs[1]");
    harness.get_by_label("waiting 3.0 s, 3 of 12");
    harness.get_by_label("open 3.0 s");
    harness.snapshot("status_panel");
}
