use std::sync::atomic::{AtomicBool, Ordering};

/// Held until the blocking work ends, even if the caller stops awaiting it.
pub(super) struct ConversionPermit<'a>(&'a AtomicBool);

impl<'a> ConversionPermit<'a> {
    pub(super) fn acquire(busy: &'a AtomicBool) -> Result<Self, String> {
        busy.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map(|_| Self(busy))
            .map_err(|_| "Another conversion is already in progress.".to_owned())
    }
}

impl Drop for ConversionPermit<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn refuses_overlap_and_releases_when_worker_exits() {
        let busy = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let permit = ConversionPermit::acquire(&busy).unwrap();
            let (send, receive) = mpsc::channel();
            let worker = scope.spawn(move || {
                let _permit = permit;
                receive.recv().unwrap();
            });
            assert!(ConversionPermit::acquire(&busy).is_err());
            send.send(()).unwrap();
            worker.join().unwrap();
        });
        assert!(ConversionPermit::acquire(&busy).is_ok());
    }

    #[test]
    fn panic_drops_permit() {
        let busy = AtomicBool::new(false);
        assert!(std::panic::catch_unwind(|| {
            let _permit = ConversionPermit::acquire(&busy).unwrap();
            panic!("simulated worker failure");
        })
        .is_err());
        assert!(ConversionPermit::acquire(&busy).is_ok());
    }
}
