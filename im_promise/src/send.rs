//! `Send` where threads exist: natively a call's future moves between a runtime's threads, on the web it never does.

#[cfg(not(target_arch = "wasm32"))]
mod bounds {
    use std::pin::Pin;

    /// `Send` natively, no bound on the web: a call's future runs on another thread only where threads exist.
    ///
    /// On the web a promise is `Send` in type only: using it on another thread than the one that made it panics.
    pub trait MaybeSend: Send {}

    impl<T: Send + ?Sized> MaybeSend for T {}

    /// A boxed future a backend runs.
    pub(crate) type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

    /// A boxed stream a [`crate::Follow`] drains.
    pub(crate) type BoxStream<T> = Pin<Box<dyn futures_core::Stream<Item = T> + Send + 'static>>;

    /// What makes a call's future, again for each try.
    pub(crate) type Make<T, E> = Box<dyn FnMut(&crate::Progress) -> BoxFuture<Result<T, E>> + Send>;

    /// What opens a followed stream, again for each restart.
    pub(crate) type Open<T> = Box<dyn FnMut() -> BoxStream<T> + Send>;

    /// Holds `made`, a [`Make`] or an [`Open`], for a handle: it is `Send` as it is.
    pub(crate) fn held<T>(made: T) -> T {
        made
    }
}

#[cfg(target_arch = "wasm32")]
mod bounds {
    use send_wrapper::SendWrapper;
    use std::pin::Pin;

    /// `Send` natively, no bound on the web: a call's future runs on another thread only where threads exist.
    ///
    /// On the web a promise is `Send` in type only: using it on another thread than the one that made it panics.
    pub trait MaybeSend {}

    impl<T: ?Sized> MaybeSend for T {}

    /// A boxed future a backend runs.
    pub(crate) type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + 'static>>;

    /// A boxed stream a [`crate::Follow`] drains.
    pub(crate) type BoxStream<T> = Pin<Box<dyn futures_core::Stream<Item = T> + 'static>>;

    /// What makes a call's future, again for each try.
    pub(crate) type Make<T, E> =
        SendWrapper<Box<dyn FnMut(&crate::Progress) -> BoxFuture<Result<T, E>>>>;

    /// What opens a followed stream, again for each restart.
    pub(crate) type Open<T> = SendWrapper<Box<dyn FnMut() -> BoxStream<T>>>;

    /// Holds `made`, a [`Make`] or an [`Open`], for a handle: `Send`, and used on this thread only.
    pub(crate) fn held<T>(made: T) -> SendWrapper<T> {
        SendWrapper::new(made)
    }
}

pub use bounds::MaybeSend;
pub(crate) use bounds::{BoxFuture, BoxStream, Make, Open, held};

// The handles are `Send` on every target, so a widget that holds one is too: checked wherever the crate compiles.
const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<crate::Promise<(), ()>>();
    assert_send::<crate::Follow<()>>();
};

/// Boxes `future` for a backend.
pub(crate) fn boxed<F>(future: F) -> BoxFuture<F::Output>
where
    F: Future + MaybeSend + 'static,
{
    Box::pin(future)
}
