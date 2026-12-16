//! Shutdown helpers. A dropped sender counts as shutdown.

use std::time::Duration;

use tokio::sync::watch;

/// Resolves once shutdown is `true` or the sender is gone.
pub(crate) async fn shutdown_signal(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            return;
        }
    }
}

/// Sleep for `d`; returns `true` if shutdown came first.
pub(crate) async fn sleep_or_shutdown(d: Duration, rx: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        () = tokio::time::sleep(d) => *rx.borrow(),
        () = shutdown_signal(rx) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sleep_returns_early_on_shutdown() {
        let (tx, mut rx) = watch::channel(false);
        let t =
            tokio::spawn(async move { sleep_or_shutdown(Duration::from_secs(60), &mut rx).await });
        tx.send(true).expect("send");
        let r = tokio::time::timeout(Duration::from_secs(5), t)
            .await
            .expect("prompt")
            .expect("join");
        assert!(r);
    }

    #[tokio::test]
    async fn sleep_completes_without_shutdown() {
        let (_tx, mut rx) = watch::channel(false);
        assert!(!sleep_or_shutdown(Duration::from_millis(10), &mut rx).await);
    }

    #[tokio::test]
    async fn dropped_sender_is_shutdown() {
        let (tx, mut rx) = watch::channel(false);
        drop(tx);
        tokio::time::timeout(Duration::from_secs(5), shutdown_signal(&mut rx))
            .await
            .expect("prompt");
    }
}
