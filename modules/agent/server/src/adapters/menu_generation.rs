use crate::adapters::guided_intake_ports::{AiProviderFunding, AiProviderSnapshot};
use crate::application::supplementary_menu::{MenuGenerationFunding, MenuProviderSnapshot};
use crate::domain::quota::FundingSource;

pub fn is_simulation_snapshot(snapshot: &AiProviderSnapshot) -> bool {
    snapshot
        .deployment_digest
        .as_deref()
        .is_some_and(|digest| digest.starts_with("simulation:"))
}

pub fn menu_snapshot_id(snapshot: &AiProviderSnapshot) -> String {
    match &snapshot.connection_id {
        Some(connection_id) => format!(
            "conn:{connection_id}:r{}:s{}",
            snapshot.revision, snapshot.settings_version
        ),
        None => format!(
            "deployment:{}",
            snapshot
                .deployment_digest
                .as_deref()
                .unwrap_or(&snapshot.model)
        ),
    }
}

pub fn menu_provider_snapshot(
    snapshot: &AiProviderSnapshot,
    provider: String,
) -> MenuProviderSnapshot {
    let funding = if is_simulation_snapshot(snapshot) {
        MenuGenerationFunding::Simulation
    } else if snapshot.funding_source == AiProviderFunding::Local {
        MenuGenerationFunding::Local
    } else {
        match snapshot.billable_funding() {
            FundingSource::Erpx => MenuGenerationFunding::Erpx,
            FundingSource::Byok => MenuGenerationFunding::Byok,
            FundingSource::Local => MenuGenerationFunding::Local,
        }
    };
    MenuProviderSnapshot {
        snapshot_id: menu_snapshot_id(snapshot),
        company_id: snapshot.company_id.clone(),
        funding,
        provider,
        model: snapshot.model.clone(),
        connection_id: snapshot.connection_id.clone(),
        revision: snapshot.revision,
        settings_version: snapshot.settings_version,
        deployment_digest: snapshot.deployment_digest.clone(),
    }
}
