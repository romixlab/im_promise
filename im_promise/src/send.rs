//! `Send` where threads exist: natively a call's future moves between a runtime's threads, on the web it never does.

#[cfg(not(target_arch = "wasm32"))]
mod bounds {
    use std::pin::Pin;

    /// `Send` natively, no bound on the web: a call's future runs on another thread only where threads exist.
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
}

#[cfg(target_arch = "wasm32")]
mod bounds {
    use std::pin::Pin;

    /// `Send` natively, no bound on the web: a call's future runs on another thread only where threads exist.
    pub trait MaybeSend {}

    impl<T: ?Sized> MaybeSend for T {}

    /// A boxed future a backend runs.
    pub(crate) type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + 'static>>;

    /// A boxed stream a [`crate::Follow`] drains.
    pub(crate) type BoxStream<T> = Pin<Box<dyn futures_core::Stream<Item = T> + 'static>>;

    /// What makes a call's future, again for each try.
    pub(crate) type Make<T, E> = Box<dyn FnMut(&crate::Progress) -> BoxFuture<Result<T, E>>>;

    /// What opens a followed stream, again for each restart.
    pub(crate) type Open<T> = Box<dyn FnMut() -> BoxStream<T>>;
}

pub use bounds::MaybeSend;
pub(crate) use bounds::{BoxFuture, BoxStream, Make, Open};

/// Boxes `future` for a backend.
pub(crate) fn boxed<F>(future: F) -> BoxFuture<F::Output>
where
    F: Future + MaybeSend + 'static,
{
    Box::pin(future)
}
