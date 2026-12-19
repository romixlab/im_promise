//! The web backend: tasks on the browser's event loop, `setTimeout` for timers.

use std::time::Duration;

use web_time::Instant;

use super::{Backend, Runtime, Settings};
use crate::send::BoxFuture;
use crate::wake::Wake;

struct Web {
    start: Instant,
}

impl Backend for Web {
    fn spawn(&self, task: BoxFuture<()>) {
        wasm_bindgen_futures::spawn_local(task);
    }

    fn sleep(&self, after: Duration) -> BoxFuture<()> {
        Box::pin(gloo_timers::future::sleep(after))
    }

    fn now(&self) -> Duration {
        self.start.elapsed()
    }
}

impl Runtime {
    /// Runs calls on the browser's event loop.
    pub fn web(wake: Wake, settings: Settings) -> Self {
        Self::new(
            Web {
                start: Instant::now(),
            },
            wake,
            settings,
        )
    }
}
