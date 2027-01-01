//! Cooperative cancellation.
//!
//! A turn can run for minutes (a build, a download, forty model calls) and a
//! phone user must be able to stop it without killing the process and losing the
//! session. Cancellation is a flag both the agent loop and the tool executor
//! watch: the loop checks it between stream chunks and between tool calls, and a
//! foreground `terminal` command races it, so a stuck command dies with the
//! turn.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// A future that resolves once the token is cancelled. Polling beats a
    /// notify dependency here: the interval is short and the cost is a relaxed
    /// atomic load.
    pub async fn wait(&self) {
        while !self.is_cancelled() {
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_token_is_not_cancelled() {
        let token = CancelToken::new();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled());
    }

    #[test]
    fn clones_share_the_flag() {
        let token = CancelToken::new();
        let clone = token.clone();
        clone.cancel();
        assert!(token.is_cancelled(), "the loop and the UI share one flag");
    }

    #[tokio::test]
    async fn wait_returns_after_a_cancel() {
        let token = CancelToken::new();
        let waiter = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            waiter.cancel();
        });
        let started = std::time::Instant::now();
        token.wait().await;
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}
