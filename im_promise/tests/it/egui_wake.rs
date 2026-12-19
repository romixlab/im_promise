use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use im_promise::{Promise, Runtime, Settings, Spec, Wake};

use crate::Oops;

#[test]
fn the_answer_asks_egui_for_a_frame() {
    let ctx = egui::Context::default();
    let repaints = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&repaints);
    ctx.set_request_repaint_callback(move |_| {
        counted.fetch_add(1, Ordering::Relaxed);
    });
    let (runtime, manual) = Runtime::manual(Wake::egui(&ctx), Settings::default());
    let mut answer: Promise<u32, Oops> =
        Promise::call(&runtime, Spec::read("answer"), || async { Ok(5) });
    let before = repaints.load(Ordering::Relaxed);
    manual.settle();
    assert!(
        repaints.load(Ordering::Relaxed) > before,
        "the answer asked for a frame"
    );
    assert_eq!(answer.ready(), Some(&5));
}
