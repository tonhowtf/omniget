use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

#[derive(Debug, Clone, Copy)]
pub struct BlockingError;

impl BlockingError {
    pub fn is_panic(&self) -> bool {
        true
    }
}

impl std::fmt::Display for BlockingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("blocking task panicked or was cancelled")
    }
}

impl std::error::Error for BlockingError {}

pub struct BlockingHandle<R>(tokio::sync::oneshot::Receiver<R>);

impl<R> BlockingHandle<R> {
    #[inline]
    pub fn from_rx(rx: tokio::sync::oneshot::Receiver<R>) -> Self {
        Self(rx)
    }
}

impl<R> Future for BlockingHandle<R> {
    type Output = Result<R, BlockingError>;

    #[inline]
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(cx).map_err(|_| BlockingError)
    }
}

// WHY: tokio::task::spawn_blocking monomorphizes ~230 tokio::runtime::task symbols per closure
// (7.1 MB of __text across ~280 call sites). Type-erasing the closure once keeps a single
// BlockingTask instantiation across the entire workspace.
#[inline(never)]
fn dispatch_boxed(f: Box<dyn FnOnce() + Send + 'static>) {
    tokio::task::spawn_blocking(f);
}

pub fn spawn_blocking<F, R>(f: F) -> BlockingHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    dispatch_boxed(Box::new(move || {
        let _ = tx.send(f());
    }));
    BlockingHandle(rx)
}
