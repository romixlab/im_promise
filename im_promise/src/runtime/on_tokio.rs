//! The tokio backend: tasks on a runtime's handle, its timer, its clock (paused in tests).

use std::time::Duration;

use tokio::runtime::Handle;
use tokio::time::Instant;

use super::{Backend, Runtime, Settings};
use crate::send::BoxFuture;
use crate::wake::Wake;

struct Tokio {
    handle: Handle,
    start: Instant,
}

impl Backend for Tokio {
    fn spawn(&self, task: BoxFuture<()>) {
        // Detached: the task ends by itself or when its promise drops; a runtime shut down drops it, and its
        // promise then reads `Failure::Lost`.
        drop(self.handle.spawn(task));
    }

    fn sleep(&self, after: Duration) -> BoxFuture<()> {
        // Made on first poll, inside the runtime: tokio's timer needs its context, and a call may be made outside it.
        Box::pin(async move { tokio::time::sleep(after).await })
    }

    fn now(&self) -> Duration {
        let _entered = self.handle.enter();
        Instant::now().saturating_duration_since(self.start)
    }
}

impl Runtime {
    /// Runs calls on the tokio runtime of `handle`, which needs its timer enabled (`enable_time`).
    pub fn tokio(handle: Handle, wake: Wake, settings: Settings) -> Self {
        let start = {
            let _entered = handle.enter();
            Instant::now()
        };
        Self::new(Tokio { handle, start }, wake, settings)
    }
}
