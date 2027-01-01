use std::future::Future;
use std::time::Duration;

/// Cancel an in-flight recording-scoped async operation as soon as it goes stale.
/// Owned futures/JoinSets then drop, instead of waiting out every network timeout.
pub(crate) async fn wait_while_current<T>(
    work: impl Future<Output = T>,
    current: impl Fn() -> bool,
) -> Option<T> {
    if !current() {
        return None;
    }
    tokio::pin!(work);
    let mut check = tokio::time::interval(Duration::from_millis(200));
    loop {
        tokio::select! {
            biased;
            _ = check.tick() => {
                if !current() {
                    return None;
                }
            }
            value = &mut work => return current().then_some(value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn stale_request_drops_pending_work() {
        let current = Arc::new(AtomicBool::new(true));
        let flag = current.clone();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (mut dropped, hold) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            wait_while_current(
                async move {
                    started.send(()).unwrap();
                    let _ = hold.await;
                },
                || flag.load(Ordering::SeqCst),
            )
            .await
        });
        ready.await.unwrap();
        current.store(false, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(2), async {
            assert!(task.await.unwrap().is_none());
            dropped.closed().await;
        })
        .await
        .unwrap();
        assert_eq!(wait_while_current(async { 42 }, || true).await, Some(42));
    }
}
