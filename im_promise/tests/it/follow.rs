use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use futures_core::Stream;
use im_promise::{Follow, FollowEnd, Settings};

use crate::Bench;

/// A stream the test feeds by hand.
#[derive(Clone, Default)]
struct Feed {
    inner: Arc<Mutex<FeedInner>>,
}

#[derive(Default)]
struct FeedInner {
    items: Vec<u32>,
    ended: bool,
    waker: Option<Waker>,
    dropped: bool,
}

impl Feed {
    fn push(&self, items: impl IntoIterator<Item = u32>) {
        let mut inner = self
            .inner
            .lock()
            .expect("the test does not panic holding it");
        inner.items.extend(items);
        if let Some(waker) = inner.waker.take() {
            waker.wake();
        }
    }

    fn end(&self) {
        let mut inner = self
            .inner
            .lock()
            .expect("the test does not panic holding it");
        inner.ended = true;
        if let Some(waker) = inner.waker.take() {
            waker.wake();
        }
    }

    fn dropped(&self) -> bool {
        self.inner
            .lock()
            .expect("the test does not panic holding it")
            .dropped
    }
}

struct FeedStream(Feed);

impl Stream for FeedStream {
    type Item = u32;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<u32>> {
        let mut inner = self
            .0
            .inner
            .lock()
            .expect("the test does not panic holding it");
        if !inner.items.is_empty() {
            return Poll::Ready(Some(inner.items.remove(0)));
        }
        if inner.ended {
            return Poll::Ready(None);
        }
        inner.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

impl Drop for FeedStream {
    fn drop(&mut self) {
        self.0
            .inner
            .lock()
            .expect("the test does not panic holding it")
            .dropped = true;
    }
}

fn follow(bench: &Bench, feed: &Feed) -> Follow<u32> {
    let feed = feed.clone();
    Follow::spawn(&bench.runtime, "changes", move || FeedStream(feed.clone()))
}

#[test]
fn items_arrive_in_order_and_wake() {
    let bench = Bench::default();
    let feed = Feed::default();
    let mut changes = follow(&bench, &feed);
    bench.manual.settle();
    assert!(!changes.has_items());
    feed.push([1, 2, 3]);
    bench.manual.settle();
    assert_eq!(bench.wakes(), 1, "a batch wakes once");
    assert_eq!(changes.take(2), [1, 2]);
    assert_eq!(changes.take(10), [3]);
    feed.end();
    bench.manual.settle();
    assert_eq!(changes.ended(), Some(FollowEnd::Ended));
    assert_eq!(bench.runtime.in_flight().len(), 0);
}

#[test]
fn a_full_queue_counts_a_gap() {
    let bench = Bench::new(Settings {
        follow_queue_max: 2,
        ..Settings::default()
    });
    let feed = Feed::default();
    let mut changes = follow(&bench, &feed);
    feed.push([1, 2, 3, 4, 5]);
    bench.manual.settle();
    assert_eq!(changes.gap(), Some(3));
    assert_eq!(changes.gap(), None, "a gap is told once");
    assert_eq!(changes.take(10), [1, 2]);
}

#[test]
fn dropping_stops_the_stream_and_restart_opens_it_anew() {
    let bench = Bench::default();
    let first = Feed::default();
    let mut changes = follow(&bench, &first);
    bench.manual.settle();
    changes.restart();
    bench.manual.settle();
    assert!(first.dropped(), "restart drops the old stream");
    assert_eq!(bench.runtime.in_flight().len(), 1);
    drop(changes);
    bench.manual.settle();
    assert_eq!(bench.runtime.in_flight().len(), 0);
}

#[test]
fn too_many_follows_are_refused() {
    let bench = Bench::new(Settings {
        follows_max: 1,
        ..Settings::default()
    });
    let feed = Feed::default();
    let _first = follow(&bench, &feed);
    let second = follow(&bench, &feed);
    assert!(matches!(second.ended(), Some(FollowEnd::Full(_))));
}
