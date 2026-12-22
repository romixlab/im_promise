//! The walk over a value's promises and follows, by hand and derived.

use std::collections::HashMap;
use std::io;
use std::time::Duration;

use futures_core::Stream;
use im_promise::{Backoff, Follow, Path, Promise, Settings, Spec, Statuses};

use crate::Bench;

type Read = Promise<u32, io::Error>;

/// Never gives an item, never ends.
pub(crate) struct Quiet;

impl Stream for Quiet {
    type Item = u32;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<u32>> {
        std::task::Poll::Pending
    }
}

#[derive(Debug)]
struct Outer(io::Error);

impl std::fmt::Display for Outer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("reading the config")
    }
}

impl std::error::Error for Outer {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

fn done(name: &'static str) -> Read {
    Promise::done(1, name)
}

/// `path: name: state` of each promise in `value`, as walked.
fn walked(value: &mut (impl Statuses + ?Sized)) -> Vec<String> {
    let mut lines = Vec::new();
    value.for_each_status(&Path::ROOT, &mut |path, status| {
        lines.push(format!("{path}: {}: {}", status.name, status.phase));
    });
    lines
}

fn details(value: &mut impl Statuses) -> String {
    let mut text = String::new();
    value.for_each_status(&Path::ROOT, &mut |path, status| text = status.details(path));
    text
}

#[derive(Statuses)]
struct Host {
    ping: Read,
    /// No promise: left out.
    address: String,
}

fn host(name: &'static str) -> Host {
    Host {
        ping: done(name),
        address: name.to_owned(),
    }
}

#[derive(Statuses)]
struct Pair(Read, u8);

#[derive(Statuses)]
struct Nested<S: Statuses> {
    inner: S,
}

#[derive(Statuses)]
struct Panel {
    // written without the word Promise
    alias: Read,
    direct: Promise<u32, io::Error>,
    follow: Follow<u32>,
    array: [Promise<u32, io::Error>; 2],
    list: Vec<Promise<u32, io::Error>>,
    some: Option<Promise<u32, io::Error>>,
    none: Option<Promise<u32, io::Error>>,
    hosts: HashMap<&'static str, Host>,
    pair: Pair,
    #[status(rename = "shown as")]
    renamed: Promise<u32, io::Error>,
    #[status(skip)]
    hidden: Promise<u32, String>,
    title: String,
}

#[test]
fn a_derived_struct_walks_every_promise_in_field_order() {
    let bench = Bench::default();
    let mut panel = Panel {
        alias: done("a"),
        direct: Promise::empty("b"),
        follow: Follow::spawn(&bench.runtime, "c", || Quiet),
        array: [done("d"), done("e")],
        list: vec![done("f")],
        some: Some(done("g")),
        none: None,
        hosts: ["h3", "h1", "h2"].map(|name| (name, host(name))).into(),
        pair: Pair(done("i"), 0),
        renamed: done("j"),
        hidden: Promise::empty("k"),
        title: "Hosts".to_owned(),
    };
    assert_eq!(
        walked(&mut panel),
        [
            "alias: a: done",
            "direct: b: idle",
            "follow: c: open 0 ms",
            "array[0]: d: done",
            "array[1]: e: done",
            "list[0]: f: done",
            "some: g: done",
            "hosts[h1].ping: h1: done",
            "hosts[h2].ping: h2: done",
            "hosts[h3].ping: h3: done",
            "pair.0: i: done",
            "shown as: j: done",
        ]
    );
    assert_eq!(panel.pair.1, 0);
    assert_eq!(panel.title, "Hosts");
    assert!(panel.hidden.is_empty());
}

#[test]
fn a_generic_field_is_walked_when_its_bound_says_so() {
    let mut nested = Nested {
        inner: vec![done("a")],
    };
    assert_eq!(walked(&mut nested), ["inner[0]: a: done"]);
}

#[test]
fn an_ended_call_tells_its_time_and_tries() {
    let bench = Bench::new(Settings {
        backoff: Backoff {
            jitter: false,
            ..Backoff::default()
        },
        ..Settings::default()
    });
    let mut tries = 0;
    let mut read: Read = Promise::call(&bench.runtime, Spec::read("read"), move || {
        tries += 1;
        let answer = if tries < 2 {
            Err(io::ErrorKind::TimedOut.into())
        } else {
            Ok(1)
        };
        async move { answer }
    });
    bench.manual.settle();
    assert_eq!(
        walked(&mut read),
        [": read: waiting 0 ms, try 1 failed, next in 250 ms"]
    );
    bench.manual.advance(Duration::from_millis(250));
    bench.manual.settle();
    // the time stands still once the call ended
    bench.manual.advance(Duration::from_secs(60));
    assert_eq!(walked(&mut read), [": read: done in 250 ms, 2 tries"]);
    assert_eq!(read.ready_if_unseen(), Some(&1), "a walk sees no value");
}

#[test]
fn details_name_the_place_and_every_source() {
    let error = Outer(io::Error::other("the disk is gone"));
    let mut load: Promise<u32, Outer> = Promise::error(error, "load");
    assert_eq!(
        details(&mut load),
        "load\nfailed: reading the config\nCaused by: the disk is gone"
    );
    assert_eq!(details(&mut vec![done("load")]), "[0] (load)\ndone");
}

#[test]
fn a_refused_call_and_stream_say_why_once() {
    let bench = Bench::new(Settings {
        calls_max: 0,
        follows_max: 0,
        ..Settings::default()
    });
    let mut read: Read = Promise::call(&bench.runtime, Spec::read("read"), || async { Ok(1) });
    assert_eq!(
        details(&mut read),
        "read\nfailed: 0 calls are already running"
    );
    let mut follow = Follow::spawn(&bench.runtime, "changes", || Quiet);
    assert_eq!(
        details(&mut follow),
        "changes\nfailed: 0 streams are already followed"
    );
}
