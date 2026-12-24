use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use bevy::prelude::Resource;

const FINAL_WAIT: Duration = Duration::from_secs(1);

#[derive(Resource, Clone)]
pub(crate) struct ShutdownHandle(Arc<Shared>);

struct Shared {
    state: Mutex<State>,
}

struct State {
    job: Option<Box<dyn FnOnce() + Send>>,
    done: Option<mpsc::Receiver<()>>,
}

impl ShutdownHandle {
    pub(crate) fn new(job: impl FnOnce() + Send + 'static) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                job: Some(Box::new(job)),
                done: None,
            }),
        }))
    }

    /// Start flushing while Bevy closes its window and tears down its renderer.
    pub(crate) fn begin(&self) {
        self.0.begin();
    }
}

impl Shared {
    fn begin(&self) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let Some(job) = state.job.take() else {
            return;
        };
        let (sender, receiver) = mpsc::channel();
        if std::thread::Builder::new()
            .name("crosswinds-telemetry-shutdown".into())
            .spawn(move || {
                job();
                let _ = sender.send(());
            })
            .is_ok()
        {
            state.done = Some(receiver);
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.begin();
        if let Ok(state) = self.state.get_mut()
            && let Some(receiver) = state.done.take()
        {
            let _ = receiver.recv_timeout(FINAL_WAIT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn starts_shutdown_once_and_bounds_the_final_wait() {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let handle = ShutdownHandle::new(move || {
            started_tx.send(()).unwrap();
            let _ = release_rx.recv();
        });
        handle.begin();
        handle.begin();
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let before = Instant::now();
        drop(handle);
        assert!(before.elapsed() < Duration::from_secs(2));
        release_tx.send(()).unwrap();
    }
}
