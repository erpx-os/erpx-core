use crate::application::branch_offline::{
    BranchOfflineFuture, BranchWorkQueue, BranchWorkQueueRead, HeadOfficePolicyRead,
};
use crate::domain::branch_offline::{OfflinePolicy, QueuedWork, RevokedField, WorkOutcome};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

struct State {
    works: BTreeMap<String, QueuedWork>,
    outcomes: BTreeMap<String, WorkOutcome>,
    current: Vec<OfflinePolicy>,
    revoked: Vec<RevokedField>,
}

#[derive(Clone)]
pub struct SimulationBranchOffline {
    state: Arc<Mutex<State>>,
}

impl SimulationBranchOffline {
    pub fn new(current: Vec<OfflinePolicy>, revoked: Vec<RevokedField>) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                works: BTreeMap::new(),
                outcomes: BTreeMap::new(),
                current,
                revoked,
            })),
        }
    }

    pub fn queue_port(&self) -> SimulationBranchQueue {
        SimulationBranchQueue {
            state: self.state.clone(),
        }
    }

    pub fn queue_read_port(&self) -> SimulationBranchQueueRead {
        SimulationBranchQueueRead {
            state: self.state.clone(),
        }
    }

    pub fn policy_port(&self) -> SimulationHeadOfficePolicies {
        SimulationHeadOfficePolicies {
            state: self.state.clone(),
        }
    }

    pub fn change_head_office_policies(
        &self,
        current: Vec<OfflinePolicy>,
        revoked: Vec<RevokedField>,
    ) {
        let mut state = self.lock();
        state.current = current;
        state.revoked = revoked;
    }

    pub fn outcome(&self, work_id: &str) -> Option<WorkOutcome> {
        self.lock().outcomes.get(work_id).cloned()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("simulation state poisoned")
    }
}

pub struct SimulationBranchQueue {
    state: Arc<Mutex<State>>,
}

impl BranchWorkQueue for SimulationBranchQueue {
    type Error = BusinessError;

    fn enqueue<'a>(
        &'a mut self,
        work: &'a QueuedWork,
    ) -> BranchOfflineFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut state = self.state.lock().expect("simulation state poisoned");
            match state.works.get(&work.work_id) {
                Some(existing) if existing == work => Ok(false),
                Some(_) => Err(idempotency_conflict()),
                None => {
                    state.works.insert(work.work_id.clone(), work.clone());
                    Ok(true)
                }
            }
        })
    }

    fn record_outcome<'a>(
        &'a mut self,
        outcome: &'a WorkOutcome,
    ) -> BranchOfflineFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let mut state = self.state.lock().expect("simulation state poisoned");
            state
                .outcomes
                .insert(outcome.work_id.clone(), outcome.clone());
            Ok(())
        })
    }

    fn outcome<'a>(
        &'a mut self,
        work_id: &'a str,
    ) -> BranchOfflineFuture<'a, Option<WorkOutcome>, Self::Error> {
        Box::pin(async move {
            Ok(self
                .state
                .lock()
                .expect("simulation state poisoned")
                .outcomes
                .get(work_id)
                .cloned())
        })
    }
}

pub struct SimulationBranchQueueRead {
    state: Arc<Mutex<State>>,
}

impl BranchWorkQueueRead for SimulationBranchQueueRead {
    type Error = BusinessError;

    fn load_queued<'a>(
        &'a mut self,
        _branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<QueuedWork>, Self::Error> {
        Box::pin(async move {
            let state = self.state.lock().expect("simulation state poisoned");
            Ok(state
                .works
                .values()
                .filter(|work| !state.outcomes.contains_key(&work.work_id))
                .cloned()
                .collect())
        })
    }
}

pub struct SimulationHeadOfficePolicies {
    state: Arc<Mutex<State>>,
}

impl HeadOfficePolicyRead for SimulationHeadOfficePolicies {
    type Error = BusinessError;

    fn current<'a>(
        &'a mut self,
        _branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<OfflinePolicy>, Self::Error> {
        Box::pin(async move {
            Ok(self
                .state
                .lock()
                .expect("simulation state poisoned")
                .current
                .clone())
        })
    }

    fn revoked<'a>(
        &'a mut self,
        _branch_id: &'a str,
    ) -> BranchOfflineFuture<'a, Vec<RevokedField>, Self::Error> {
        Box::pin(async move {
            Ok(self
                .state
                .lock()
                .expect("simulation state poisoned")
                .revoked
                .clone())
        })
    }
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command was already queued with a different payload.",
    )
}
