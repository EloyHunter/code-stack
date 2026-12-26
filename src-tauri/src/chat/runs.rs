use crate::agent_cli::Run;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

const STOPPED: &str = "The reply was stopped.";

#[derive(Default, Clone)]
pub(crate) struct Runs(Arc<Mutex<Slots>>);

#[derive(Default)]
struct Slots {
    active: Option<Active>,
    // Stop may be scheduled before the corresponding asynchronous send starts.
    cancelled: VecDeque<String>,
    closing: bool,
}

struct Active {
    request: String,
    scope: String,
    run: Arc<Run>,
}

pub(super) struct Lease {
    slots: Runs,
    pub run: Arc<Run>,
}

impl Runs {
    fn lock(&self) -> MutexGuard<'_, Slots> {
        self.0.lock().unwrap_or_else(|err| err.into_inner())
    }

    pub(super) fn start(&self, scope: &str, request: &str) -> Result<Lease, String> {
        let mut slots = self.lock();
        if slots.closing || slots.cancelled.iter().any(|id| id == request) {
            return Err(STOPPED.into());
        }
        if slots.active.is_some() {
            return Err("A reply is already running.".into());
        }
        let run = Arc::new(Run::default());
        slots.active = Some(Active {
            request: request.into(),
            scope: scope.into(),
            run: run.clone(),
        });
        Ok(Lease {
            slots: self.clone(),
            run,
        })
    }

    pub fn cancel(&self, request: &str) {
        let mut slots = self.lock();
        if let Some(active) = slots
            .active
            .as_ref()
            .filter(|active| active.request == request)
        {
            active.run.cancel();
        }
        if slots.cancelled.len() >= 64 {
            slots.cancelled.pop_front();
        }
        slots.cancelled.push_back(request.into());
    }

    pub fn observe_scope(&self, scope: &str) {
        let slots = self.lock();
        if let Some(active) = slots.active.as_ref().filter(|active| active.scope != scope) {
            active.run.cancel();
        }
    }

    pub fn shutdown(&self) {
        let mut slots = self.lock();
        slots.closing = true;
        if let Some(active) = &slots.active {
            active.run.cancel();
        }
    }
}

impl Lease {
    pub fn check(&self) -> Result<(), String> {
        if self.run.cancelled() {
            Err(STOPPED.into())
        } else {
            Ok(())
        }
    }

    // Linearize a successful commit with Stop and application shutdown.
    pub fn commit<T>(&self, commit: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let _slots = self.slots.lock();
        self.check()?;
        commit()
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.slots.lock().active = None;
    }
}
