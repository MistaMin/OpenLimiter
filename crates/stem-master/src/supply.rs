//! A way to hand the module the song from a thread that does not hold it: an ARA document's
//! listener, for one, runs on the host's main thread without the module.

use crate::worker::{Shared, Worker};
use crate::StemMaster;
use std::sync::atomic::Ordering::Release;
use std::sync::{Arc, Mutex, Weak};

/// Where [`StemMaster::supply`] puts the song, reachable without the module. Clones share it, and
/// it follows the module's timeline through every `prepare`. Any thread but the audio thread
/// (it locks), while the module lives; once the module is gone it takes nothing.
#[derive(Clone, Default)]
pub struct Door(Arc<Mutex<Inbox>>);

#[derive(Default)]
struct Inbox {
    shared: Weak<Shared>,
    generation: u64,
}

impl Door {
    /// The module analyses whole pages of this many samples, counted from timeline position 0.
    /// A stretch handed over with the silence around it up to its pages' edges has stems to its
    /// first and last sample.
    pub const PAGE: usize = crate::PAGE;

    /// The module's timeline from now on (a new one or none).
    pub(crate) fn open(&self, worker: Option<&Worker>) {
        let shared = worker.map_or_else(Weak::new, |worker| Arc::downgrade(&worker.shared));
        if let Ok(mut inbox) = self.0.lock() {
            if !inbox.shared.ptr_eq(&shared) {
                inbox.shared = shared;
                inbox.generation += 1;
            }
        }
    }

    /// Counts the module's timelines: it rises when `prepare` starts an empty one (a new sample
    /// rate), after which nothing handed over before is there any more. 0 before the first.
    pub fn generation(&self) -> u64 {
        self.0.lock().map_or(0, |inbox| inbox.generation)
    }

    /// What [`StemMaster::supply`] does, from any thread but the audio thread: `left` and `right`
    /// are the module's input from timeline `position` on, at the prepared sample rate. False
    /// before `prepare` and once the module is gone.
    pub fn supply(&self, position: u64, left: &[f32], right: &[f32]) -> bool {
        let Some(shared) = self.0.lock().ok().and_then(|inbox| inbox.shared.upgrade()) else { return false };
        let frames = left.iter().zip(right).map(|(l, r)| [*l, *r]).collect();
        let pushed = shared.supplied.lock().map(|mut inbox| {
            inbox.push((position, frames));
            shared.supplies.fetch_add(1, Release);
        }).is_ok();
        pushed
    }

    /// A feed hands an edit over in more than one stretch: `true` before the first, `false` after
    /// the last (or when it stops). Meanwhile the module does not report ready. Any thread but the
    /// audio thread.
    pub fn handing(&self, on: bool) {
        if let Some(shared) = self.0.lock().ok().and_then(|inbox| inbox.shared.upgrade()) {
            shared.handing.store(on, Release);
        }
    }

    /// The module's `VIEW_STATE` value as its worker last set it (one of the `STATE_*` values),
    /// without the module; `None` before `prepare` and once the module is gone.
    pub fn state(&self) -> Option<u32> {
        self.0.lock().ok().and_then(|inbox| inbox.shared.upgrade()).map(|shared| crate::worker::reported_state(&shared))
    }
}

impl StemMaster {
    /// The [`Door`] to this module's timeline. Main thread.
    pub fn door(&self) -> Door {
        self.door.clone()
    }
}
