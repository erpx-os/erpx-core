use super::{
    FieldSharingError, PgFieldSharing, detach_pair_not_found, map_successor_proof, record_id,
    stored_invalid,
};
use crate::domain::field_sharing::{
    CentralCopyRetention, FieldRevocationTombstone, FieldSharingKey, InstallationPair, PairState,
    RevocationScope, revocation_tombstone_invalid, validate_revocation_tombstones,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

const SKEW_MS: i64 = 300_000;

fn revocation_register_unsupported() -> FieldSharingError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_REVOCATION_UNSUPPORTED",
        "This repository cannot load field revocation tombstones.",
    )
    .into()
}

fn is_unsupported(error: &sqlx::Error) -> bool {
    matches!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("42P01" | "42703")
    )
}

fn scope_name(scope: &RevocationScope) -> &'static str {
    match scope {
        RevocationScope::Pair => "pair",
        RevocationScope::App { .. } => "app",
        RevocationScope::Field { .. } => "field",
    }
}

fn parse_scope(
    scope: &str,
    app_id: &str,
    module_id: &str,
    record_type: &str,
    field_id: &str,
    field_version: i64,
) -> Result<(RevocationScope, Option<i64>), FieldSharingError> {
    match scope {
        "pair"
            if app_id.is_empty()
                && module_id.is_empty()
                && record_type.is_empty()
                && field_id.is_empty()
                && field_version == 0 =>
        {
            Ok((RevocationScope::Pair, None))
        }
        "app"
            if !app_id.is_empty()
                && module_id.is_empty()
                && record_type.is_empty()
                && field_id.is_empty()
                && field_version > 0 =>
        {
            Ok((
                RevocationScope::App {
                    app_id: app_id.to_owned(),
                },
                Some(field_version),
            ))
        }
        "field"
            if !app_id.is_empty()
                && !record_type.is_empty()
                && !field_id.is_empty()
                && field_version > 0 =>
        {
            Ok((
                RevocationScope::Field {
                    key: FieldSharingKey {
                        app_id: app_id.to_owned(),
                        module_id: module_id.to_owned(),
                        record_type: record_type.to_owned(),
                        field_id: field_id.to_owned(),
                    },
                },
                Some(field_version),
            ))
        }
        _ => Err(stored_invalid()),
    }
}

fn stored_columns(
    tombstone: &FieldRevocationTombstone,
) -> (&'static str, String, String, String, String, i64) {
    let (app_id, module_id, record_type, field_id) = match &tombstone.scope {
        RevocationScope::Pair => (String::new(), String::new(), String::new(), String::new()),
        RevocationScope::App { app_id } => {
            (app_id.clone(), String::new(), String::new(), String::new())
        }
        RevocationScope::Field { key } => (
            key.app_id.clone(),
            key.module_id.clone(),
            key.record_type.clone(),
            key.field_id.clone(),
        ),
    };
    (
        scope_name(&tombstone.scope),
        app_id,
        module_id,
        record_type,
        field_id,
        tombstone.field_version.unwrap_or(0),
    )
}

fn map_tombstone(
    row: &sqlx::postgres::PgRow,
) -> Result<FieldRevocationTombstone, FieldSharingError> {
    let (scope, field_version) = parse_scope(
        &row.try_get::<String, _>("scope")?,
        &row.try_get::<String, _>("app_id")?,
        &row.try_get::<String, _>("module_id")?,
        &row.try_get::<String, _>("record_type")?,
        &row.try_get::<String, _>("field_id")?,
        row.try_get("field_version")?,
    )?;
    let retention = CentralCopyRetention::parse(&row.try_get::<String, _>("retention")?)
        .ok_or_else(stored_invalid)?;
    let tombstone = FieldRevocationTombstone {
        pair_id: record_id(row, "pair_id")?,
        scope,
        grant_revision: row.try_get("grant_revision")?,
        field_version,
        revoked_at: row.try_get("revoked_at")?,
        approver_person_id: row.try_get("approver_person_id")?,
        reason: row.try_get("reason")?,
        retention,
        evidence_under_hold: row.try_get("evidence_under_hold")?,
    };
    tombstone.validate()?;
    Ok(tombstone)
}

fn terminal_binding_valid(stored: &InstallationPair, incoming: &InstallationPair) -> bool {
    let legal = matches!(
        (stored.state, incoming.state),
        (
            PairState::Proposed | PairState::Active | PairState::Suspended,
            PairState::Revoked
        ) | (
            PairState::Active | PairState::Suspended,
            PairState::Detached
        )
    );
    legal
        && stored.version.checked_add(1) == Some(incoming.version)
        && incoming.grant_revision == stored.grant_revision
        && incoming.agreement_ref == stored.agreement_ref
        && incoming.peer_fingerprint == stored.peer_fingerprint
        && incoming.peer_approver_person_id == stored.peer_approver_person_id
        && incoming
            .terminal_at
            .is_some_and(|at| at > 0 && at >= stored.proposed_at)
}

pub(crate) fn terminal_tombstone(
    incoming: &InstallationPair,
    approver_person_id: &str,
) -> Result<FieldRevocationTombstone, FieldSharingError> {
    let reason = match incoming.state {
        PairState::Revoked => "pair-revoked",
        PairState::Detached => "pair-detached",
        _ => return Err(revocation_tombstone_invalid().into()),
    };
    let Some(terminal_at) = incoming.terminal_at.filter(|at| *at > 0) else {
        return Err(revocation_tombstone_invalid().into());
    };
    Ok(FieldRevocationTombstone::for_pair(
        incoming,
        approver_person_id,
        reason,
        terminal_at,
        CentralCopyRetention::Retain,
        true,
    )?)
}

fn reconcile_retry(
    stored: &FieldRevocationTombstone,
    incoming: &FieldRevocationTombstone,
) -> Result<FieldRevocationTombstone, FieldSharingError> {
    if stored != incoming {
        return Err(revocation_tombstone_invalid().into());
    }
    Ok(stored.clone())
}

impl PgFieldSharing<'_> {
    pub(crate) async fn require_terminal_tombstone_evidence(
        &mut self,
        stored: &InstallationPair,
        incoming: &InstallationPair,
    ) -> Result<String, FieldSharingError> {
        if !terminal_binding_valid(stored, incoming) {
            return Err(revocation_tombstone_invalid().into());
        }
        let terminal_at = incoming.terminal_at.unwrap_or(0);
        let now = sqlx::query_scalar::<_, i64>(
            "SELECT floor(extract(epoch from clock_timestamp())*1000)::bigint",
        )
        .fetch_one(&mut *self.connection)
        .await?;
        if terminal_at > now.saturating_add(SKEW_MS) {
            return Err(revocation_tombstone_invalid().into());
        }
        match incoming.state {
            PairState::Detached => {
                let fetched = sqlx::query(
                    "SELECT pair_version,agreement_ref,grant_revision,branch_approver_person_id,\
                     branch_approver_user_id,centre_approver_person_id,centre_approver_user_id,\
                     replacement_sign_in_approved,verified_at,manifest_ref,rollback_plan_ref \
                     FROM installation_pair_detach_successor_proofs WHERE pair_id=$1",
                )
                .bind(stored.id.as_str())
                .fetch_optional(&mut *self.connection)
                .await;
                let row = match fetched {
                    Ok(Some(row)) => row,
                    Ok(None) => return Err(revocation_tombstone_invalid().into()),
                    Err(error) if is_unsupported(&error) => {
                        return Err(revocation_register_unsupported());
                    }
                    Err(error) => return Err(error.into()),
                };
                let proof = map_successor_proof(&row, stored)?;
                if proof.verified_at > terminal_at
                    || terminal_at.saturating_sub(proof.verified_at) > 86_400_000
                {
                    return Err(revocation_tombstone_invalid().into());
                }
                Ok(proof.centre_approver_person_id)
            }
            _ => match &stored.peer_approver_person_id {
                Some(peer) if !peer.is_empty() => Ok(peer.clone()),
                Some(_) => Err(revocation_tombstone_invalid().into()),
                None if stored.state == PairState::Proposed => {
                    let initiator = stored.initiator_person_id.clone();
                    if initiator.is_empty() {
                        Err(revocation_tombstone_invalid().into())
                    } else {
                        Ok(initiator)
                    }
                }
                None => Err(revocation_tombstone_invalid().into()),
            },
        }
    }

    pub(crate) async fn load_persisted_revocation_tombstones(
        &mut self,
        pair_id: &str,
    ) -> Result<Vec<FieldRevocationTombstone>, FieldSharingError> {
        self.ready().await?;
        let Some(pair) = Self::fetch_pair(&mut *self.connection, pair_id, false).await? else {
            return Err(detach_pair_not_found());
        };
        let fetched = sqlx::query(
            "SELECT pair_id,scope,app_id,module_id,record_type,field_id,grant_revision,\
             field_version,revoked_at,approver_person_id,reason,retention,evidence_under_hold \
             FROM installation_pair_field_revocations WHERE pair_id=$1 \
             ORDER BY revoked_at,scope,app_id,module_id,record_type,field_id,field_version",
        )
        .bind(pair_id)
        .fetch_all(&mut *self.connection)
        .await;
        let rows = match fetched {
            Ok(rows) => rows,
            Err(error) if is_unsupported(&error) => {
                return Err(revocation_register_unsupported());
            }
            Err(error) => return Err(error.into()),
        };
        let mut tombstones = Vec::with_capacity(rows.len());
        for row in &rows {
            let tombstone = map_tombstone(row)?;
            if tombstone.pair_id != pair.id {
                return Err(stored_invalid());
            }
            tombstones.push(tombstone);
        }
        validate_revocation_tombstones(&tombstones)?;
        Ok(tombstones)
    }

    async fn load_conflict_tombstone(
        &mut self,
        pair_id: &str,
        scope: &str,
        app_id: &str,
        module_id: &str,
        record_type: &str,
        field_id: &str,
        field_version: i64,
    ) -> Result<Option<FieldRevocationTombstone>, FieldSharingError> {
        let fetched = sqlx::query(
            "SELECT pair_id,scope,app_id,module_id,record_type,field_id,grant_revision,\
             field_version,revoked_at,approver_person_id,reason,retention,evidence_under_hold \
             FROM installation_pair_field_revocations \
             WHERE pair_id=$1 AND scope=$2 AND app_id=$3 AND module_id=$4 AND record_type=$5 \
             AND field_id=$6 AND field_version=$7 FOR UPDATE",
        )
        .bind(pair_id)
        .bind(scope)
        .bind(app_id)
        .bind(module_id)
        .bind(record_type)
        .bind(field_id)
        .bind(field_version)
        .fetch_optional(&mut *self.connection)
        .await;
        let row = match fetched {
            Ok(row) => row,
            Err(error) if is_unsupported(&error) => {
                return Err(revocation_register_unsupported());
            }
            Err(error) => return Err(error.into()),
        };
        row.as_ref().map(map_tombstone).transpose()
    }

    pub(crate) async fn record_revocation_tombstone(
        &mut self,
        tombstone: &FieldRevocationTombstone,
    ) -> Result<FieldRevocationTombstone, FieldSharingError> {
        self.ready().await?;
        tombstone.validate()?;
        let Some(pair) =
            Self::fetch_pair(&mut *self.connection, tombstone.pair_id.as_str(), true).await?
        else {
            return Err(detach_pair_not_found());
        };
        let (scope, app_id, module_id, record_type, field_id, field_version) =
            stored_columns(tombstone);
        if let Some(stored) = self
            .load_conflict_tombstone(
                pair.id.as_str(),
                scope,
                &app_id,
                &module_id,
                &record_type,
                &field_id,
                field_version,
            )
            .await?
        {
            return reconcile_retry(&stored, tombstone);
        }
        let now = sqlx::query_scalar::<_, i64>(
            "SELECT floor(extract(epoch from clock_timestamp())*1000)::bigint",
        )
        .fetch_one(&mut *self.connection)
        .await?;
        if tombstone.revoked_at > now.saturating_add(SKEW_MS) {
            return Err(revocation_tombstone_invalid().into());
        }
        let basis: bool = match &tombstone.scope {
            RevocationScope::Pair => {
                let bound = pair.state.is_terminal()
                    && tombstone.grant_revision == pair.grant_revision
                    && pair.terminal_at == Some(tombstone.revoked_at);
                if !bound {
                    false
                } else if pair.state == PairState::Detached {
                    let fetched = sqlx::query(
                        "SELECT pair_version,agreement_ref,grant_revision,centre_approver_person_id \
                         FROM installation_pair_detach_successor_proofs WHERE pair_id=$1",
                    )
                    .bind(pair.id.as_str())
                    .fetch_optional(&mut *self.connection)
                    .await;
                    match fetched {
                        Ok(Some(row)) => {
                            let proof_version: i64 = row.try_get("pair_version")?;
                            row.try_get::<String, _>("grant_revision")? == pair.grant_revision
                                && row.try_get::<String, _>("agreement_ref")? == pair.agreement_ref
                                && row.try_get::<String, _>("centre_approver_person_id")?
                                    == tombstone.approver_person_id
                                && proof_version.checked_add(1) == Some(pair.version)
                        }
                        Ok(None) => false,
                        Err(error) if is_unsupported(&error) => {
                            return Err(revocation_register_unsupported());
                        }
                        Err(error) => return Err(error.into()),
                    }
                } else {
                    match pair.peer_approver_person_id.as_deref() {
                        Some(peer) => peer == tombstone.approver_person_id,
                        None => tombstone.approver_person_id == pair.initiator_person_id,
                    }
                }
            }
            RevocationScope::App { app_id } => {
                let rows = sqlx::query(
                    "SELECT approver_person_id,effective_at FROM installation_pair_field_sharing \
                     WHERE pair_id=$1 AND app_id=$2 AND version=$3 AND grant_revision=$4",
                )
                .bind(pair.id.as_str())
                .bind(app_id)
                .bind(tombstone.field_version.unwrap_or(0))
                .bind(&tombstone.grant_revision)
                .fetch_all(&mut *self.connection)
                .await?;
                let mut bound = false;
                for row in &rows {
                    let approver: String = row.try_get("approver_person_id")?;
                    let effective: i64 = row.try_get("effective_at")?;
                    if approver == tombstone.approver_person_id && tombstone.revoked_at >= effective
                    {
                        bound = true;
                        break;
                    }
                }
                bound
            }
            RevocationScope::Field { key } => {
                let row = sqlx::query(
                    "SELECT approver_person_id,effective_at FROM installation_pair_field_sharing \
                     WHERE pair_id=$1 AND app_id=$2 AND module_id=$3 AND record_type=$4 \
                     AND field_id=$5 AND version=$6 AND grant_revision=$7",
                )
                .bind(pair.id.as_str())
                .bind(&key.app_id)
                .bind(&key.module_id)
                .bind(&key.record_type)
                .bind(&key.field_id)
                .bind(tombstone.field_version.unwrap_or(0))
                .bind(&tombstone.grant_revision)
                .fetch_optional(&mut *self.connection)
                .await?;
                match row {
                    Some(row) => {
                        let approver: String = row.try_get("approver_person_id")?;
                        let effective: i64 = row.try_get("effective_at")?;
                        approver == tombstone.approver_person_id
                            && tombstone.revoked_at >= effective
                    }
                    None => false,
                }
            }
        };
        if !basis {
            return Err(revocation_tombstone_invalid().into());
        }
        let inserted = sqlx::query(
            "INSERT INTO installation_pair_field_revocations(pair_id,scope,app_id,module_id,\
             record_type,field_id,grant_revision,field_version,revoked_at,approver_person_id,\
             reason,retention,evidence_under_hold,created_at,updated_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,\
             floor(extract(epoch from clock_timestamp())*1000)::bigint,\
             floor(extract(epoch from clock_timestamp())*1000)::bigint) \
             ON CONFLICT(pair_id,scope,app_id,module_id,record_type,field_id,field_version) \
             DO NOTHING",
        )
        .bind(pair.id.as_str())
        .bind(scope)
        .bind(&app_id)
        .bind(&module_id)
        .bind(&record_type)
        .bind(&field_id)
        .bind(&tombstone.grant_revision)
        .bind(field_version)
        .bind(tombstone.revoked_at)
        .bind(&tombstone.approver_person_id)
        .bind(&tombstone.reason)
        .bind(tombstone.retention.as_str())
        .bind(tombstone.evidence_under_hold)
        .execute(&mut *self.connection)
        .await;
        let written = match inserted {
            Ok(result) => result,
            Err(error) if is_unsupported(&error) => {
                return Err(revocation_register_unsupported());
            }
            Err(error) => return Err(error.into()),
        };
        if written.rows_affected() == 1 {
            return Ok(tombstone.clone());
        }
        let Some(stored) = self
            .load_conflict_tombstone(
                pair.id.as_str(),
                scope,
                &app_id,
                &module_id,
                &record_type,
                &field_id,
                field_version,
            )
            .await?
        else {
            return Err(stored_invalid());
        };
        reconcile_retry(&stored, tombstone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::RecordId;

    fn code(error: &FieldSharingError) -> String {
        match error {
            FieldSharingError::Business(error) => error.code.to_owned(),
            FieldSharingError::Persistence(_) => "PERSISTENCE".to_owned(),
        }
    }

    #[test]
    fn parse_scope_accepts_only_well_formed_sentinel_shapes() {
        assert_eq!(
            parse_scope("pair", "", "", "", "", 0).unwrap(),
            (RevocationScope::Pair, None)
        );
        assert_eq!(
            parse_scope("app", "crm", "", "", "", 2).unwrap(),
            (
                RevocationScope::App {
                    app_id: "crm".to_owned()
                },
                Some(2)
            )
        );
        assert_eq!(
            parse_scope("field", "crm", "", "customer", "phone", 1).unwrap(),
            (
                RevocationScope::Field {
                    key: FieldSharingKey {
                        app_id: "crm".to_owned(),
                        module_id: String::new(),
                        record_type: "customer".to_owned(),
                        field_id: "phone".to_owned(),
                    }
                },
                Some(1)
            )
        );
        for (scope, app, module, record, field, version) in [
            ("pair", "crm", "", "", "", 0),
            ("pair", "", "", "", "", 1),
            ("app", "", "", "", "", 1),
            ("app", "crm", "crm", "", "", 1),
            ("app", "crm", "", "", "", 0),
            ("field", "crm", "", "", "phone", 1),
            ("field", "crm", "", "customer", "", 1),
            ("field", "crm", "", "customer", "phone", 0),
            ("unknown", "", "", "", "", 0),
        ] {
            assert_eq!(
                code(&parse_scope(scope, app, module, record, field, version).unwrap_err()),
                "FIELD_SHARING_STORED_INVALID"
            );
        }
    }

    #[test]
    fn stored_columns_round_trip_through_parse_scope() {
        let tombstone = FieldRevocationTombstone {
            pair_id: RecordId::new("pair-1").unwrap(),
            scope: RevocationScope::Field {
                key: FieldSharingKey {
                    app_id: "crm".to_owned(),
                    module_id: "crm".to_owned(),
                    record_type: "customer".to_owned(),
                    field_id: "phone".to_owned(),
                },
            },
            grant_revision: "a".repeat(64),
            field_version: Some(3),
            revoked_at: 300,
            approver_person_id: "person-peer".to_owned(),
            reason: "withdrawn".to_owned(),
            retention: CentralCopyRetention::Retain,
            evidence_under_hold: false,
        };
        let (scope, app, module, record, field, version) = stored_columns(&tombstone);
        assert_eq!(scope, "field");
        assert_eq!(
            parse_scope(scope, &app, &module, &record, &field, version).unwrap(),
            (tombstone.scope.clone(), tombstone.field_version)
        );
    }

    fn pair(state: PairState, version: i64) -> InstallationPair {
        use crate::domain::field_sharing::InstallationId;
        use erpx_platform_shared_server::public::{CompanyId, HoldingId, UserId};
        InstallationPair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("inst-a").unwrap(),
            peer_installation_id: InstallationId::new("inst-b").unwrap(),
            peer_fingerprint: "b".repeat(64),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: "a".repeat(64),
            state,
            version,
            initiator_person_id: "person-init".to_owned(),
            initiator_user_id: UserId::new("user-init").unwrap(),
            peer_approver_person_id: Some("person-peer".to_owned()),
            peer_approver_user_id: Some(UserId::new("user-peer").unwrap()),
            proposed_at: 100,
            effective_at: Some(200),
            expires_at: None,
            decided_at: Some(200),
            terminal_at: None,
        }
    }

    #[test]
    fn terminal_binding_accepts_only_bound_terminal_transitions() {
        let stored = pair(PairState::Active, 2);
        let mut revoked = stored.clone();
        revoked.state = PairState::Revoked;
        revoked.version = 3;
        revoked.terminal_at = Some(500);
        assert!(terminal_binding_valid(&stored, &revoked));
        let mut detached = stored.clone();
        detached.state = PairState::Detached;
        detached.version = 3;
        detached.terminal_at = Some(500);
        assert!(terminal_binding_valid(&stored, &detached));
        let mut rewritten = revoked.clone();
        rewritten.grant_revision = "c".repeat(64);
        assert!(!terminal_binding_valid(&stored, &rewritten));
        let mut skipped = revoked.clone();
        skipped.version = 4;
        assert!(!terminal_binding_valid(&stored, &skipped));
        let mut backdated = revoked.clone();
        backdated.terminal_at = Some(50);
        assert!(!terminal_binding_valid(&stored, &backdated));
        let mut missing = revoked.clone();
        missing.terminal_at = None;
        assert!(!terminal_binding_valid(&stored, &missing));
        let proposed = pair(PairState::Proposed, 1);
        let mut proposed_detach = proposed.clone();
        proposed_detach.state = PairState::Detached;
        proposed_detach.version = 2;
        proposed_detach.terminal_at = Some(500);
        assert!(!terminal_binding_valid(&proposed, &proposed_detach));
        let mut peer_rewritten = revoked.clone();
        peer_rewritten.peer_approver_person_id = Some("person-other".to_owned());
        assert!(!terminal_binding_valid(&stored, &peer_rewritten));
        let mut proposed_never_approved = pair(PairState::Proposed, 1);
        proposed_never_approved.peer_approver_person_id = None;
        proposed_never_approved.peer_approver_user_id = None;
        let mut proposed_revoked = proposed_never_approved.clone();
        proposed_revoked.state = PairState::Revoked;
        proposed_revoked.version = 2;
        proposed_revoked.terminal_at = Some(500);
        assert!(terminal_binding_valid(
            &proposed_never_approved,
            &proposed_revoked
        ));
        let mut proposed_peer_rewritten = proposed_revoked.clone();
        proposed_peer_rewritten.peer_approver_person_id = Some("person-other".to_owned());
        assert!(!terminal_binding_valid(
            &proposed_never_approved,
            &proposed_peer_rewritten
        ));
    }

    #[test]
    fn terminal_tombstone_retains_evidence_under_hold_for_terminal_transitions() {
        let stored = pair(PairState::Active, 2);
        let mut revoked = stored.clone();
        revoked.state = PairState::Revoked;
        revoked.version = 3;
        revoked.terminal_at = Some(500);
        let tombstone = terminal_tombstone(&revoked, "person-peer").unwrap();
        assert_eq!(tombstone.scope, RevocationScope::Pair);
        assert_eq!(tombstone.field_version, None);
        assert_eq!(tombstone.grant_revision, stored.grant_revision);
        assert_eq!(tombstone.revoked_at, 500);
        assert_eq!(tombstone.approver_person_id, "person-peer");
        assert_eq!(tombstone.reason, "pair-revoked");
        assert_eq!(tombstone.retention, CentralCopyRetention::Retain);
        assert!(tombstone.evidence_under_hold);
        let mut detached = stored.clone();
        detached.state = PairState::Detached;
        detached.version = 3;
        detached.terminal_at = Some(600);
        let tombstone = terminal_tombstone(&detached, "person-centre").unwrap();
        assert_eq!(tombstone.reason, "pair-detached");
        assert_eq!(tombstone.revoked_at, 600);
        assert!(matches!(
            terminal_tombstone(&stored, "person-peer"),
            Err(error) if code(&error) == "FIELD_REVOCATION_INVALID"
        ));
        let mut proposed_revoked = pair(PairState::Proposed, 1);
        proposed_revoked.peer_approver_person_id = None;
        proposed_revoked.peer_approver_user_id = None;
        proposed_revoked.state = PairState::Revoked;
        proposed_revoked.version = 2;
        proposed_revoked.terminal_at = Some(500);
        let tombstone = terminal_tombstone(&proposed_revoked, "person-init").unwrap();
        assert_eq!(tombstone.approver_person_id, "person-init");
        assert_eq!(tombstone.reason, "pair-revoked");
    }

    #[test]
    fn retry_preserves_stored_retention_and_rejects_divergent_retry() {
        let stored = FieldRevocationTombstone {
            pair_id: RecordId::new("pair-1").unwrap(),
            scope: RevocationScope::Field {
                key: FieldSharingKey {
                    app_id: "crm".to_owned(),
                    module_id: "crm".to_owned(),
                    record_type: "customer".to_owned(),
                    field_id: "phone".to_owned(),
                },
            },
            grant_revision: "a".repeat(64),
            field_version: Some(1),
            revoked_at: 300,
            approver_person_id: "person-peer".to_owned(),
            reason: "field-exception".to_owned(),
            retention: CentralCopyRetention::RevokeCentralCopy,
            evidence_under_hold: false,
        };
        assert_eq!(reconcile_retry(&stored, &stored.clone()).unwrap(), stored);
        let mut defaulted = stored.clone();
        defaulted.retention = CentralCopyRetention::Retain;
        defaulted.evidence_under_hold = true;
        assert_eq!(
            code(&reconcile_retry(&stored, &defaulted).unwrap_err()),
            "FIELD_REVOCATION_INVALID"
        );
        let mut newer = stored.clone();
        newer.grant_revision = "b".repeat(64);
        assert_eq!(
            code(&reconcile_retry(&stored, &newer).unwrap_err()),
            "FIELD_REVOCATION_INVALID"
        );
    }
}
