use eframe::egui;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, TryRecvError, sync_channel},
};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct Wake {
    ctx: egui::Context,
    active: Arc<AtomicBool>,
}

impl Wake {
    pub fn new(ctx: egui::Context) -> Self {
        Self {
            ctx,
            active: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }

    pub fn active_flag(&self) -> Arc<AtomicBool> {
        self.active.clone()
    }

    pub fn notify(&self) {
        if self.active.load(Ordering::Relaxed) {
            self.ctx.request_repaint();
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub title: String,
    pub detail: String,
    pub fraction: Option<f32>,
}

pub(super) struct Reporter {
    latest: Arc<Mutex<Snapshot>>,
    wake: Wake,
    last_wake: Instant,
}

impl Reporter {
    pub fn update(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        fraction: Option<f32>,
    ) {
        if let Ok(mut latest) = self.latest.lock() {
            *latest = Snapshot {
                title: title.into(),
                detail: detail.into(),
                fraction: fraction
                    .filter(|value| value.is_finite())
                    .map(|value| value.clamp(0.0, 1.0)),
            };
        }
        // Large downloads replace one snapshot, rather than queueing one event per chunk.
        if self.last_wake.elapsed() >= Duration::from_millis(120) {
            self.last_wake = Instant::now();
            self.wake.notify();
        }
    }

    pub fn install(&mut self, progress: &saturn_launcher::install::Progress) {
        let amount = if progress.bytes_total > 0 {
            format!(
                "{} / {}",
                bytes(progress.bytes_done),
                bytes(progress.bytes_total)
            )
        } else if progress.total > 0 {
            format!("{} / {} files", progress.done, progress.total)
        } else {
            String::new()
        };
        let detail = if amount.is_empty() {
            progress.current.clone()
        } else {
            format!("{amount}  ·  {}", progress.current)
        };
        let fraction = if progress.bytes_total > 0 {
            Some(progress.bytes_done as f32 / progress.bytes_total as f32)
        } else if progress.total > 0 {
            Some(progress.fraction())
        } else {
            None
        };
        self.update(progress.stage.label(), detail, fraction);
    }
}

pub(super) struct Job<T> {
    result: Receiver<Result<T, String>>,
    latest: Arc<Mutex<Snapshot>>,
}

impl<T: Send + 'static> Job<T> {
    pub fn spawn(
        wake: Wake,
        title: impl Into<String>,
        work: impl FnOnce(&mut Reporter) -> Result<T, String> + Send + 'static,
    ) -> Self {
        let latest = Arc::new(Mutex::new(Snapshot {
            title: title.into(),
            ..Snapshot::default()
        }));
        let (sender, result) = sync_channel(1);
        let progress = latest.clone();
        std::thread::spawn(move || {
            let mut reporter = Reporter {
                latest: progress,
                wake: wake.clone(),
                last_wake: Instant::now(),
            };
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&mut reporter)))
                    .unwrap_or_else(|_| {
                        Err("The background task stopped unexpectedly. Please retry.".into())
                    });
            let _ = sender.send(result);
            // Completion always wakes once, including error delivery after a panic.
            wake.ctx.request_repaint();
        });
        Self { result, latest }
    }

    pub fn poll(&self) -> Option<Result<T, String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(
                "The background task stopped unexpectedly. Please retry.".into(),
            )),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.latest
            .lock()
            .map(|value| value.clone())
            .unwrap_or_default()
    }
}

pub(super) fn bytes(value: u64) -> String {
    if value >= 1_073_741_824 {
        format!("{:.1} GB", value as f64 / 1_073_741_824.0)
    } else if value >= 1_048_576 {
        format!("{:.1} MB", value as f64 / 1_048_576.0)
    } else {
        format!("{} KB", value / 1024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_labels_are_compact() {
        assert_eq!(bytes(1024), "1 KB");
        assert_eq!(bytes(1_572_864), "1.5 MB");
        assert_eq!(bytes(1_073_741_824), "1.0 GB");
    }

    #[test]
    fn progress_is_coalesced_and_bounded() {
        let latest = Arc::new(Mutex::new(Snapshot::default()));
        let wake = Wake::new(egui::Context::default());
        wake.set_active(false);
        let mut reporter = Reporter {
            latest: latest.clone(),
            wake,
            last_wake: Instant::now(),
        };
        for index in 0..10_000 {
            reporter.update(
                "Downloading",
                index.to_string(),
                Some(index as f32 / 10_000.0),
            );
        }
        let snapshot = latest.lock().unwrap();
        assert_eq!(snapshot.detail, "9999");
        assert!(snapshot.fraction.unwrap() < 1.0);
    }

    #[test]
    fn invalid_progress_never_reaches_the_painter() {
        let latest = Arc::new(Mutex::new(Snapshot::default()));
        let wake = Wake::new(egui::Context::default());
        wake.set_active(false);
        let mut reporter = Reporter {
            latest: latest.clone(),
            wake,
            last_wake: Instant::now(),
        };
        reporter.update("Downloading", "", Some(f32::NAN));
        assert!(latest.lock().unwrap().fraction.is_none());
        reporter.update("Downloading", "", Some(1.5));
        assert_eq!(latest.lock().unwrap().fraction, Some(1.0));
    }
}
