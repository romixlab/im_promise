# im_promise

Async calls for immediate mode UIs: a handle read each frame, the work on a runtime, the answer wakes a frame.

```rust,ignore
// Once, where the app starts:
let runtime = im_promise::Runtime::tokio(handle, im_promise::Wake::egui(&ctx), im_promise::Settings::default());

// An API client returns promises from its methods:
fn read_temperature(&self) -> Promise<f32, Error> {
    Promise::call(&self.runtime, Spec::read("temperature"), {
        let link = self.link.clone();
        move || {
            let link = link.clone();
            async move { link.read_temperature().await }
        }
    })
}

// Each frame:
match self.temperature.state() {
    State::Empty => {}
    State::Waiting(waiting) => { ui.spinner(); }
    State::Done(value) => { ui.label(format!("{value:.1} °C")); }
    State::Failed(failure) => {
        ui.label(failure.to_string());
        if ui.button("Retry").clicked() {
            self.temperature.retry();
        }
    }
}
```

## Status squares

A small square per promise, coloured by its state (idle, waiting, done, failed), next to what it loads. The hover says
the call's name, time, tries and progress, and an error with its sources.

```rust,ignore
#[derive(im_promise::Statuses)]
struct Panel {
    temperature: Promise<f32, Error>,
    jobs: Vec<Promise<Job, Error>>,
    #[status(skip)]
    ping: Promise<(), Error>,
    title: String,
}

self.temperature.status_ui(ui); // one square
self.status_ui(ui);             // a square for each promise of the panel, in a row
self.status_grid(ui);           // a line each: square, path (`jobs[2]`), state in words
```

An error type must be a `std::error::Error`; a promise with another one is left out with `#[status(skip)]`.

## Features

| Feature | Adds |
|---|---|
| `tokio` | `Runtime::tokio` |
| `egui` | `Wake::egui`, the status squares |
| `derive` | `#[derive(Statuses)]` |
| `logweaver` | a span per call, retries, slow calls and blocking polls flagged |
| `test-support` | `Runtime::manual`: tasks and the clock stepped by hand |

On `wasm32-unknown-unknown`, `Runtime::web` is always there.

## Dependencies

`futures-core` and `web-time`; the rest only with their features. No C is built.
