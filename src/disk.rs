//! One background thread for profile writes. Encrypting and flushing a file
//! can take tens of milliseconds, which must never stall the window.
use std::{
    sync::{
        Mutex, OnceLock,
        mpsc::{Sender, channel},
    },
    thread::JoinHandle,
};

type Job = Box<dyn FnOnce() + Send>;
type Worker = (Sender<Job>, JoinHandle<()>);

fn worker() -> &'static Mutex<Option<Worker>> {
    static WORKER: OnceLock<Mutex<Option<Worker>>> = OnceLock::new();
    WORKER.get_or_init(Default::default)
}

/// Jobs run in the order they were queued.
pub fn queue(job: impl FnOnce() + Send + 'static) {
    let mut slot = worker().lock().unwrap_or_else(|e| e.into_inner());
    let (sender, _) = slot.get_or_insert_with(|| {
        let (sender, receiver) = channel::<Job>();
        (
            sender,
            std::thread::spawn(move || {
                for job in receiver {
                    job();
                }
            }),
        )
    });
    let _ = sender.send(Box::new(job));
}

/// Wait for everything queued so far, before the process exits.
pub fn finish() {
    let taken = worker().lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((sender, thread)) = taken {
        drop(sender);
        let _ = thread.join();
    }
}

#[test]
fn finish_waits_for_queued_jobs_in_order() {
    let (tx, rx) = channel();
    for i in 0..5 {
        let tx = tx.clone();
        queue(move || tx.send(i).unwrap());
    }
    finish();
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
}
