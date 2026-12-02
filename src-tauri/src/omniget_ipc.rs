#[inline(never)]
fn dispatch_tauri_blocking(f: Box<dyn FnOnce() + Send + 'static>) {
    tauri::async_runtime::spawn_blocking(f);
}

pub fn spawn_blocking<F, R>(f: F) -> omniget_core::core::blocking::BlockingHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    dispatch_tauri_blocking(Box::new(move || {
        let _ = tx.send(f());
    }));
    omniget_core::core::blocking::BlockingHandle::from_rx(rx)
}

pub mod ipc {
    use std::future::Future;
    use std::pin::Pin;
    use tauri::Runtime;

    pub use tauri::ipc::{
        CommandArg, CommandItem, InvokeError, InvokeMessage, InvokeResponseBody, IpcResponse,
    };

    pub struct Invoke<R: Runtime> {
        pub message: InvokeMessage<R>,
        pub resolver: InvokeResolver<R>,
        pub acl: Option<Vec<tauri_utils::acl::resolved::ResolvedCommand>>,
    }

    pub fn wrap_handler<R, F>(
        dispatch: F,
    ) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static
    where
        R: Runtime,
        F: Fn(Invoke<R>) -> bool + Send + Sync + 'static,
    {
        move |invoke: tauri::ipc::Invoke<R>| {
            dispatch(Invoke {
                message: invoke.message,
                resolver: InvokeResolver(invoke.resolver),
                acl: invoke.acl,
            })
        }
    }

    pub struct InvokeResolver<R: Runtime>(pub tauri::ipc::InvokeResolver<R>);

    impl<R: Runtime> InvokeResolver<R> {
        #[inline(always)]
        pub fn respond_async_serialized<F>(self, task: F)
        where
            F: Future<Output = Result<InvokeResponseBody, InvokeError>> + Send + 'static,
        {
            // WHY: Tauri 2.12 disables Box::pin dynamic dispatch for async commands in release,
            // monomorphizing ~74 tokio::runtime::task symbols per command (~71k symbols across ~960 commands).
            // Erasing the future once here restores single-instantiation task spawning in release builds.
            self.respond_async_serialized_dyn(Box::pin(task))
        }

        #[inline(never)]
        fn respond_async_serialized_dyn(
            self,
            task: Pin<
                Box<dyn Future<Output = Result<InvokeResponseBody, InvokeError>> + Send + 'static>,
            >,
        ) {
            self.0.respond_async_serialized(task)
        }

        #[inline(always)]
        pub fn respond<T: IpcResponse>(self, value: Result<T, InvokeError>) {
            self.0.respond(value)
        }

        #[inline(always)]
        pub fn invoke_error(self, error: InvokeError) {
            self.0.invoke_error(error)
        }
    }

    #[allow(dead_code)]
    pub mod private {
        use super::InvokeResolver;
        use tauri::ipc::{InvokeError, InvokeResponseBody, IpcResponse};
        use tauri::Runtime;

        pub use tauri::ipc::private::{FutureKind, ResultFutureKind};

        pub struct ResponseTag;

        pub trait ResponseKind {
            #[inline(always)]
            fn blocking_kind(&self) -> ResponseTag {
                ResponseTag
            }

            #[inline(always)]
            fn async_kind(&self) -> ResponseTag {
                ResponseTag
            }
        }

        impl<T: IpcResponse> ResponseKind for &T {}

        impl ResponseTag {
            #[inline(always)]
            pub fn block<R, T>(self, value: T, resolver: InvokeResolver<R>)
            where
                R: Runtime,
                T: IpcResponse,
            {
                resolver.respond(Ok(value))
            }

            #[inline(always)]
            pub async fn future<T>(self, value: T) -> Result<InvokeResponseBody, InvokeError>
            where
                T: IpcResponse,
            {
                Ok(value.body()?)
            }
        }

        pub struct ResultTag;

        pub trait ResultKind {
            #[inline(always)]
            fn blocking_kind(&self) -> ResultTag {
                ResultTag
            }

            #[inline(always)]
            fn async_kind(&self) -> ResultTag {
                ResultTag
            }
        }

        impl<T: IpcResponse, E: Into<InvokeError>> ResultKind for Result<T, E> {}

        impl ResultTag {
            #[inline(always)]
            pub fn block<R, T, E>(self, value: Result<T, E>, resolver: InvokeResolver<R>)
            where
                R: Runtime,
                T: IpcResponse,
                E: Into<InvokeError>,
            {
                resolver.respond(value.map_err(Into::into))
            }

            #[inline(always)]
            pub async fn future<T, E>(
                self,
                value: Result<T, E>,
            ) -> Result<InvokeResponseBody, InvokeError>
            where
                T: IpcResponse,
                E: Into<InvokeError>,
            {
                Ok(value.map_err(Into::into)?.body()?)
            }
        }
    }
}
