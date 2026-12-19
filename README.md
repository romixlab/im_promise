# im_promise

[![crates.io](https://img.shields.io/crates/v/im_promise.svg)](https://crates.io/crates/im_promise)
[![docs.rs](https://docs.rs/im_promise/badge.svg)](https://docs.rs/im_promise)
[![spirit_level](.github/spl-badge.svg)](https://spl.vhrd.tech/tiers/small/)

Async calls for immediate mode UIs. A frame holds a `Promise<T, E>` and reads it without waiting; the call's future
runs on a runtime (tokio, or the browser's event loop on wasm32), and its answer asks the UI for a frame. The UI
thread never polls a future, so a slow call never stalls a frame.

- Retry per call: reads retry transient errors with backoff, commands run once, a timeout per try, a Retry for the
  person.
- Dropping the handle cancels the work. A full runtime refuses at once instead of queueing.
- `Follow<T>` drains a stream into a bounded queue the frame takes from.
- Progress, in-flight list, and with the `logweaver` feature a span per call with slow calls flagged.

See [im_promise/README.md](im_promise/README.md) for usage.

## License

MIT or Apache-2.0, at your option.
