use std::future::pending;
use std::sync::mpsc;

use im_promise::{Failure, Promise, Runtime, Settings, Spec, State, Wake};

use crate::Oops;

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_time()
        .build()
        .expect("a tokio runtime starts")
}

#[test]
fn the_answer_wakes_a_thread_that_never_polls() {
    let tokio = runtime();
    let (woken, wakes) = mpsc::sync_channel::<()>(4);
    let wake = Wake::from_fn(move || {
        woken.try_send(()).ok();
    });
    let runtime = Runtime::tokio(tokio.handle().clone(), wake, Settings::default());
    let mut answer: Promise<std::thread::ThreadId, Oops> =
        Promise::call(&runtime, Spec::read("thread"), || async {
            Ok(std::thread::current().id())
        });
    wakes.recv().expect("the answer wakes");
    let ran_on = *answer.ready().expect("answered when woken");
    assert_ne!(
        ran_on,
        std::thread::current().id(),
        "the call ran on the runtime"
    );
}

#[test]
fn a_runtime_shut_down_leaves_lost() {
    let tokio = runtime();
    let runtime = Runtime::tokio(tokio.handle().clone(), Wake::None, Settings::default());
    let mut call: Promise<(), Oops> = Promise::call(&runtime, Spec::command("forever"), pending);
    drop(tokio);
    assert!(matches!(call.state(), State::Failed(Failure::Lost)));
}

#[test]
fn a_call_made_outside_the_runtime_times_out_on_its_timer() {
    let tokio = runtime();
    let (woken, wakes) = mpsc::sync_channel::<()>(8);
    let wake = Wake::from_fn(move || {
        woken.try_send(()).ok();
    });
    let runtime = Runtime::tokio(tokio.handle().clone(), wake, Settings::default());
    let mut call: Promise<(), Oops> = Promise::call(
        &runtime,
        Spec::command("forever").timeout(std::time::Duration::from_millis(10)),
        pending,
    );
    wakes.recv().expect("the timeout wakes");
    assert!(matches!(
        call.state(),
        State::Failed(Failure::TimedOut { .. })
    ));
}
