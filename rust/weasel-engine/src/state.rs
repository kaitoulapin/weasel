//! One owner for all engine state. Native presentation never owns these values.

use rime_api::{Traits, errors::Result};

use crate::{EnginePolicy, Presentation, SessionEngine, SessionRegistry, stop_service};

pub struct EngineState {
    pub engine: SessionEngine<'static>,
    pub registry: SessionRegistry,
    pub policy: EnginePolicy,
    pub presentation: Presentation,
}

impl EngineState {
    pub fn prepare(traits: Traits, pid: u32) -> Result<Self> {
        Ok(Self {
            engine: SessionEngine::prepare(traits)?,
            registry: SessionRegistry::new(pid),
            policy: EnginePolicy::default(),
            presentation: Presentation::default(),
        })
    }
}

impl Drop for EngineState {
    fn drop(&mut self) {
        // Retire logical sessions before releasing the process-wide runtime.
        stop_service(&mut self.engine, &mut self.registry);
    }
}
