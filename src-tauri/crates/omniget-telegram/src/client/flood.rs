use std::fmt::Display;
use std::future::Future;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::api::parse_flood_wait;

pub const SILENT_SECS: u32 = 15;
const LONGEST_SECS: u64 = 300;
const MAX_WAITS: u32 = 3;

pub async fn pause(secs: u64, cancel: &CancellationToken) -> bool {
    tracing::warn!("[tg-flood] Telegram asked to wait {}s", secs);
    super::events::emit(
        "telegram-flood-wait",
        serde_json::json!({ "seconds": secs + 1 }),
    );
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(secs + 1)) => true,
        _ = cancel.cancelled() => false,
    }
}

pub async fn patiently<T, E, F, Fut>(mut call: F) -> Result<T, E>
where
    E: Display,
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let mut waits = 0;
    loop {
        let error = match call().await {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        match parse_flood_wait(&error.to_string()) {
            Some(secs) if secs <= LONGEST_SECS && waits < MAX_WAITS => {
                waits += 1;
                pause(secs, &CancellationToken::new()).await;
            }
            _ => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[tokio::test(start_paused = true)]
    async fn a_thirty_second_wait_is_respected_and_the_call_goes_on_alone() {
        let started = tokio::time::Instant::now();
        let calls = Cell::new(0);
        let got = patiently(|| {
            calls.set(calls.get() + 1);
            let first = calls.get() == 1;
            async move {
                if first {
                    Err("rpc error 420: FLOOD_WAIT caused by auth.sendCode (value: 30)")
                } else {
                    Ok("sent")
                }
            }
        })
        .await;
        assert_eq!(got, Ok("sent"));
        assert_eq!(calls.get(), 2);
        assert_eq!(started.elapsed().as_secs(), 31);
    }

    #[tokio::test(start_paused = true)]
    async fn a_wait_of_hours_and_other_errors_come_back_at_once() {
        for error in [
            "rpc error 420: FLOOD_WAIT (value: 7200)",
            "rpc error 400: PHONE_NUMBER_INVALID",
        ] {
            let started = tokio::time::Instant::now();
            let calls = Cell::new(0);
            let got: Result<(), _> = patiently(|| {
                calls.set(calls.get() + 1);
                async move { Err(error) }
            })
            .await;
            assert_eq!(got, Err(error));
            assert_eq!(calls.get(), 1);
            assert_eq!(started.elapsed().as_secs(), 0);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn cancelling_ends_the_wait() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(!pause(30, &cancel).await);
    }
}
