//! Everything one plugin instance shares between its threads. Each
//! instance owns its own (never a static or global), so two instances
//! never share parameters, capture, analysis or state.
//!
//! * The audio thread touches only `params` (atomics), `ring` (lock-free
//!   producer side) and `telemetry` (atomics).
//! * `extra` (routes and preferences) is behind a mutex that only
//!   non-real-time threads (main/UI, editor) ever lock.

use crate::capture::CaptureRing;
use crate::modulation::Route;
use crate::rt::{SharedParams, Telemetry};
use crate::state::{PluginState, Prefs};
use crate::worker::FeatureMailbox;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Non-parameter state: modulation routes and local preferences.
#[derive(Clone, Debug, PartialEq)]
pub struct Extra {
    pub routes: Vec<Route>,
    pub prefs: Prefs,
}

#[derive(Debug)]
pub struct InstanceShared {
    pub params: SharedParams,
    pub ring: CaptureRing,
    pub telemetry: Telemetry,
    pub mailbox: FeatureMailbox,
    extra: Mutex<Extra>,
    extra_revision: AtomicU64,
}

impl InstanceShared {
    /// A new instance with the default state. Allocates (non-real-time).
    pub fn new() -> Arc<InstanceShared> {
        let s = PluginState::default();
        Arc::new(InstanceShared {
            params: SharedParams::new(&s.params),
            ring: CaptureRing::new(),
            telemetry: Telemetry::default(),
            mailbox: FeatureMailbox::default(),
            extra: Mutex::new(Extra { routes: s.routes, prefs: s.prefs }),
            extra_revision: AtomicU64::new(0),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Extra> {
        self.extra.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn extra(&self) -> Extra {
        self.lock().clone()
    }

    /// Changes routes or preferences (editor). Returns the new revision.
    pub fn update_extra(&self, f: impl FnOnce(&mut Extra)) -> u64 {
        let mut e = self.lock();
        f(&mut e);
        self.extra_revision.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn extra_revision(&self) -> u64 {
        self.extra_revision.load(Ordering::Acquire)
    }

    /// The complete current state (what hosts save).
    pub fn state(&self) -> PluginState {
        let e = self.lock();
        PluginState { params: self.params.snapshot(), routes: e.routes.clone(), prefs: e.prefs }
    }

    /// Replaces the whole state. The caller validated it as a whole first
    /// (`PluginState::from_bytes`), so nothing is half applied.
    pub fn apply_state(&self, s: &PluginState) {
        let mut e = self.lock();
        e.routes = s.routes.clone();
        e.prefs = s.prefs;
        self.params.set_all(&s.params);
        self.extra_revision.fetch_add(1, Ordering::AcqRel);
    }
}
