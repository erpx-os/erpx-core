use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_document::{GraphDocument, NodeKind, SCHEMA_VERSION};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};
use std::collections::HashSet;

type Error = PgTransactionError<BusinessError>;

const INSERT_REVISION: &str = "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
 ON CONFLICT(company_id,product,workflow,version) DO NOTHING";
const REVISION_BY_KEY: &str = "SELECT company_id,product,workflow,schema_version,graph_doc::text AS graph_doc,created_by,created_at \
 FROM workflow_graph_revisions WHERE company_id=$1 AND product=$2 AND workflow=$3 AND version=$4";
const ACTIVE_BY_KEY: &str = "SELECT company_id,product,workflow,version,pointer_version,created_at,updated_at \
 FROM workflow_graph_active WHERE company_id=$1 AND product=$2 AND workflow=$3";
const INSERT_ACTIVE: &str = "INSERT INTO workflow_graph_active(company_id,product,workflow,version,pointer_version,created_at,updated_at) \
 VALUES($1,$2,$3,$4,1,$5,$5) ON CONFLICT(company_id,product,workflow) DO NOTHING";
const SWAP_ACTIVE: &str = "UPDATE workflow_graph_active SET version=$4,pointer_version=pointer_version+1,updated_at=$5 \
 WHERE company_id=$1 AND product=$2 AND workflow=$3 AND pointer_version=$6 AND version=$7 AND updated_at<=$5";
const STARTED_NODES: &str = "SELECT node_id FROM ( \
 SELECT cursor_node AS node_id FROM workflow_graph_runs WHERE company_id=$1 AND product=$2 AND workflow=$3 AND version=$4 \
 AND cursor_node IS NOT NULL AND status NOT IN ('completed','failed','cancelled') \
 UNION \
 SELECT s.node_id AS node_id FROM workflow_graph_run_steps s \
 INNER JOIN workflow_graph_runs r ON r.company_id=s.company_id AND r.product=s.product AND r.workflow=s.workflow AND r.run_key=s.run_key \
 WHERE s.company_id=$1 AND s.product=$2 AND s.workflow=$3 AND r.version=$4 AND r.status NOT IN ('completed','failed','cancelled')) started";

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_REVISION_INVALID",
        "A scoped graph revision with a positive version and time is required.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_REVISION_CONFLICT",
        "A different graph revision already exists at this version.",
    )
}

fn stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_ACTIVE_STALE",
        "The active graph pointer changed; reload it and retry.",
    )
}

fn incompatible() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_ACTIVE_INCOMPATIBLE",
        "The target graph revision changes a started approval or in-flight step.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_REVISION_NOT_FOUND",
        "The graph revision does not exist in this scope.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_REVISION_SOURCE_INVALID",
        "The stored graph revision is invalid.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_version(version: i64) -> bool {
    (1..=MAX_VERSION).contains(&version)
}

fn next_pointer(expected: i64) -> Result<i64, BusinessError> {
    if expected >= 1 && expected < MAX_VERSION {
        Ok(expected + 1)
    } else {
        Err(invalid())
    }
}

fn require_pointer(current: &GraphActivePointer, expected: i64) -> Result<(), BusinessError> {
    if current.pointer_version == expected {
        Ok(())
    } else {
        Err(stale())
    }
}

fn applied_pointer(
    pointer: &GraphActivePointer,
    target: i64,
    expected: i64,
) -> Result<(), BusinessError> {
    let want = if expected == 0 {
        1
    } else {
        next_pointer(expected)?
    };
    if pointer.version == target && pointer.pointer_version == want {
        Ok(())
    } else {
        Err(stale())
    }
}

fn require_transaction(connection: &PgConnection) -> Result<(), Error> {
    if connection.is_in_transaction() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "GRAPH_REVISION_TRANSACTION_REQUIRED",
            "A caller transaction is required.",
        )
        .into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphRevision {
    pub company: CompanyId,
    pub product: String,
    pub workflow: String,
    pub version: i64,
    pub document: GraphDocument,
    pub created_by: UserId,
    pub created_at: i64,
}

impl GraphRevision {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if valid_id(&self.product)
            && valid_id(&self.workflow)
            && valid_version(self.version)
            && self.created_at > 0
        {
            self.document.validate()
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphActivePointer {
    pub product: String,
    pub workflow: String,
    pub version: i64,
    pub pointer_version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

impl GraphActivePointer {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if valid_id(&self.product)
            && valid_id(&self.workflow)
            && valid_version(self.version)
            && valid_version(self.pointer_version)
            && self.created_at > 0
            && self.updated_at >= self.created_at
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphRevisionInsert {
    Inserted,
    Replayed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgGraphRevisionStore;

impl PgGraphRevisionStore {
    pub const fn new() -> Self {
        Self
    }
}

fn stored_document(text: &str) -> Result<GraphDocument, BusinessError> {
    GraphDocument::parse(text).map_err(|_| source_invalid())
}

fn activatable(stored: Option<GraphRevision>) -> Result<GraphRevision, BusinessError> {
    stored.ok_or_else(not_found)
}

fn activation_compatible(
    current: &GraphDocument,
    target: &GraphDocument,
    started: &HashSet<String>,
) -> Result<(), BusinessError> {
    if current.entry() != target.entry() {
        return Err(incompatible());
    }
    for node in &current.nodes {
        let protected = started.contains(&node.id);
        match target.node(&node.id) {
            Some(next) => {
                let tightened = node.kind == NodeKind::Task && next.kind == NodeKind::Approval;
                if next.kind != node.kind && (protected || !tightened) {
                    return Err(incompatible());
                }
            }
            None => {
                if protected || node.kind == NodeKind::Approval {
                    return Err(incompatible());
                }
            }
        }
    }
    Ok(())
}

async fn started_nodes(
    connection: &mut PgConnection,
    company: &CompanyId,
    product: &str,
    workflow: &str,
    version: i64,
) -> Result<HashSet<String>, Error> {
    let rows = sqlx::query(STARTED_NODES)
        .bind(company.as_str())
        .bind(product)
        .bind(workflow)
        .bind(version)
        .fetch_all(&mut *connection)
        .await?;
    let mut started = HashSet::new();
    for row in &rows {
        let node_id: String = row.try_get("node_id")?;
        if !valid_id(&node_id) {
            return Err(source_invalid().into());
        }
        started.insert(node_id);
    }
    Ok(started)
}

fn same_revision(stored: &GraphRevision, proposed: &GraphRevision) -> bool {
    stored.company == proposed.company
        && stored.product == proposed.product
        && stored.workflow == proposed.workflow
        && stored.version == proposed.version
        && stored.document == proposed.document
        && stored.created_by == proposed.created_by
        && stored.created_at == proposed.created_at
}

fn revision_from_stored(
    company: &CompanyId,
    product: &str,
    workflow: &str,
    version: i64,
    stored_company: &str,
    stored_product: &str,
    stored_workflow: &str,
    schema_version: i64,
    stored_doc: &str,
    created_by: &str,
    created_at: i64,
) -> Result<GraphRevision, Error> {
    if stored_company != company.as_str()
        || stored_product != product
        || stored_workflow != workflow
    {
        return Err(source_invalid().into());
    }
    if schema_version != i64::from(SCHEMA_VERSION) || !valid_version(version) || created_at <= 0 {
        return Err(source_invalid().into());
    }
    let revision = GraphRevision {
        company: company.clone(),
        product: product.to_owned(),
        workflow: workflow.to_owned(),
        version,
        document: stored_document(stored_doc)?,
        created_by: UserId::new(created_by.to_owned()).map_err(|_| source_invalid())?,
        created_at,
    };
    revision.validate().map_err(|_| source_invalid())?;
    Ok(revision)
}

fn revision_from_row(
    company: &CompanyId,
    product: &str,
    workflow: &str,
    version: i64,
    row: &PgRow,
) -> Result<GraphRevision, Error> {
    let stored_company: String = row.try_get("company_id")?;
    let stored_product: String = row.try_get("product")?;
    let stored_workflow: String = row.try_get("workflow")?;
    let schema_version: i64 = row.try_get("schema_version")?;
    let stored_doc: String = row.try_get("graph_doc")?;
    let created_by: String = row.try_get("created_by")?;
    let created_at: i64 = row.try_get("created_at")?;
    revision_from_stored(
        company,
        product,
        workflow,
        version,
        &stored_company,
        &stored_product,
        &stored_workflow,
        schema_version,
        &stored_doc,
        &created_by,
        created_at,
    )
}

fn pointer_from_stored(
    company: &CompanyId,
    product: &str,
    workflow: &str,
    stored_company: &str,
    stored_product: &str,
    stored_workflow: &str,
    version: i64,
    pointer_version: i64,
    created_at: i64,
    updated_at: i64,
) -> Result<GraphActivePointer, Error> {
    if stored_company != company.as_str()
        || stored_product != product
        || stored_workflow != workflow
    {
        return Err(source_invalid().into());
    }
    let pointer = GraphActivePointer {
        product: product.to_owned(),
        workflow: workflow.to_owned(),
        version,
        pointer_version,
        created_at,
        updated_at,
    };
    pointer.validate().map_err(|_| source_invalid())?;
    Ok(pointer)
}

fn pointer_from_row(
    company: &CompanyId,
    product: &str,
    workflow: &str,
    row: &PgRow,
) -> Result<GraphActivePointer, Error> {
    let stored_company: String = row.try_get("company_id")?;
    let stored_product: String = row.try_get("product")?;
    let stored_workflow: String = row.try_get("workflow")?;
    let version: i64 = row.try_get("version")?;
    let pointer_version: i64 = row.try_get("pointer_version")?;
    let created_at: i64 = row.try_get("created_at")?;
    let updated_at: i64 = row.try_get("updated_at")?;
    pointer_from_stored(
        company,
        product,
        workflow,
        &stored_company,
        &stored_product,
        &stored_workflow,
        version,
        pointer_version,
        created_at,
        updated_at,
    )
}

impl PgGraphRevisionStore {
    pub async fn insert_revision(
        &self,
        connection: &mut PgConnection,
        revision: &GraphRevision,
    ) -> Result<GraphRevisionInsert, Error> {
        require_transaction(connection)?;
        revision.validate()?;
        let encoded = revision.document.encode()?;
        let stored_doc: Value = serde_json::from_str(&encoded).map_err(|_| invalid())?;
        let result = sqlx::query(INSERT_REVISION)
            .bind(revision.company.as_str())
            .bind(&revision.product)
            .bind(&revision.workflow)
            .bind(revision.version)
            .bind(i64::from(SCHEMA_VERSION))
            .bind(stored_doc)
            .bind(revision.created_by.as_str())
            .bind(revision.created_at)
            .execute(&mut *connection)
            .await?;
        if result.rows_affected() == 1 {
            return Ok(GraphRevisionInsert::Inserted);
        }
        let row = sqlx::query(REVISION_BY_KEY)
            .bind(revision.company.as_str())
            .bind(&revision.product)
            .bind(&revision.workflow)
            .bind(revision.version)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(row) = row else {
            return Err(source_invalid().into());
        };
        let existing = revision_from_row(
            &revision.company,
            &revision.product,
            &revision.workflow,
            revision.version,
            &row,
        )?;
        if same_revision(&existing, revision) {
            Ok(GraphRevisionInsert::Replayed)
        } else {
            Err(conflict().into())
        }
    }

    pub async fn revision(
        &self,
        connection: &mut PgConnection,
        company: &CompanyId,
        product: &str,
        workflow: &str,
        version: i64,
    ) -> Result<Option<GraphRevision>, Error> {
        require_transaction(connection)?;
        if !valid_id(product) || !valid_id(workflow) || !valid_version(version) {
            return Err(invalid().into());
        }
        let row = sqlx::query(REVISION_BY_KEY)
            .bind(company.as_str())
            .bind(product)
            .bind(workflow)
            .bind(version)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        revision_from_row(company, product, workflow, version, &row).map(Some)
    }

    pub async fn active(
        &self,
        connection: &mut PgConnection,
        company: &CompanyId,
        product: &str,
        workflow: &str,
    ) -> Result<Option<GraphActivePointer>, Error> {
        require_transaction(connection)?;
        if !valid_id(product) || !valid_id(workflow) {
            return Err(invalid().into());
        }
        let row = sqlx::query(ACTIVE_BY_KEY)
            .bind(company.as_str())
            .bind(product)
            .bind(workflow)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        pointer_from_row(company, product, workflow, &row).map(Some)
    }

    pub async fn activate(
        &self,
        connection: &mut PgConnection,
        company: &CompanyId,
        product: &str,
        workflow: &str,
        target_version: i64,
        expected_pointer: i64,
        now: i64,
    ) -> Result<GraphActivePointer, Error> {
        require_transaction(connection)?;
        if !valid_id(product)
            || !valid_id(workflow)
            || !valid_version(target_version)
            || now <= 0
            || expected_pointer < 0
        {
            return Err(invalid().into());
        }
        if expected_pointer > 0 {
            next_pointer(expected_pointer)?;
        }
        let stored = self
            .revision(connection, company, product, workflow, target_version)
            .await?;
        let target = activatable(stored)?;
        if expected_pointer == 0 {
            let result = sqlx::query(INSERT_ACTIVE)
                .bind(company.as_str())
                .bind(product)
                .bind(workflow)
                .bind(target_version)
                .bind(now)
                .execute(&mut *connection)
                .await?;
            if result.rows_affected() != 1 {
                return Err(stale().into());
            }
        } else {
            let Some(current) = self.active(connection, company, product, workflow).await? else {
                return Err(stale().into());
            };
            require_pointer(&current, expected_pointer)?;
            let Some(previous) = self
                .revision(connection, company, product, workflow, current.version)
                .await?
            else {
                return Err(source_invalid().into());
            };
            let started = started_nodes(
                connection,
                company,
                product,
                workflow,
                current.version,
            )
            .await?;
            activation_compatible(&previous.document, &target.document, &started)?;
            let result = sqlx::query(SWAP_ACTIVE)
                .bind(company.as_str())
                .bind(product)
                .bind(workflow)
                .bind(target_version)
                .bind(now)
                .bind(expected_pointer)
                .bind(current.version)
                .execute(&mut *connection)
                .await?;
            if result.rows_affected() != 1 {
                return Err(stale().into());
            }
        }
        let Some(pointer) = self.active(connection, company, product, workflow).await? else {
            return Err(source_invalid().into());
        };
        applied_pointer(&pointer, target_version, expected_pointer)?;
        Ok(pointer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode, NodeKind};
    use serde_json::json;

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn user() -> UserId {
        UserId::new("user-1").unwrap()
    }

    fn node(id: &str, kind: NodeKind) -> GraphNode {
        GraphNode {
            id: id.into(),
            kind,
            label: None,
            config: None,
        }
    }

    fn edge(id: &str, from: &str, to: &str) -> GraphEdge {
        GraphEdge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind: EdgeKind::Next,
            label: None,
            config: None,
        }
    }

    fn document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![edge("e1", "s", "t"), edge("e2", "t", "e")],
        )
        .unwrap()
    }

    fn approval_document() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "ap"),
                edge("e3", "ap", "e"),
            ],
        )
        .unwrap()
    }

    fn revision() -> GraphRevision {
        GraphRevision {
            company: company(),
            product: "finance".into(),
            workflow: "approve".into(),
            version: 2,
            document: document(),
            created_by: user(),
            created_at: 100,
        }
    }

    fn business(error: Error) -> BusinessError {
        match error {
            Error::Business(error) => error,
            Error::Persistence(error) => panic!("expected business error, got {error:?}"),
        }
    }

    #[test]
    fn revision_validation_accepts_valid_revision() {
        assert_eq!(revision().validate(), Ok(()));
    }

    #[test]
    fn revision_validation_rejects_bad_scope_version_and_time() {
        for value in [
            {
                let mut value = revision();
                value.product = String::new();
                value
            },
            {
                let mut value = revision();
                value.workflow = "bad\u{1}id".into();
                value
            },
            {
                let mut value = revision();
                value.version = 0;
                value
            },
            {
                let mut value = revision();
                value.version = MAX_VERSION + 1;
                value
            },
            {
                let mut value = revision();
                value.created_at = 0;
                value
            },
        ] {
            let error = value.validate().unwrap_err();
            assert_eq!(error.code, "GRAPH_REVISION_INVALID");
        }
    }

    #[test]
    fn revision_validation_propagates_document_errors() {
        let mut value = revision();
        value.document.schema_version = 2;
        assert_eq!(
            value.validate().unwrap_err().code,
            "GRAPH_VERSION_UNSUPPORTED"
        );
        let mut value = revision();
        value.document.nodes.push(node("t", NodeKind::Task));
        assert_eq!(value.validate().unwrap_err().code, "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn exact_replay_requires_same_document_creator_and_time() {
        let stored = revision();
        assert!(same_revision(&stored, &revision()));
        let mut other_doc = revision();
        other_doc.document.nodes[1].label = Some("Review".into());
        assert!(!same_revision(&stored, &other_doc));
        let mut other_by = revision();
        other_by.created_by = UserId::new("user-2").unwrap();
        assert!(!same_revision(&stored, &other_by));
        let mut other_at = revision();
        other_at.created_at = 101;
        assert!(!same_revision(&stored, &other_at));
    }

    #[test]
    fn exact_replay_rejects_different_identity() {
        let stored = revision();
        assert!(same_revision(&stored, &revision()));
        for value in [
            {
                let mut value = revision();
                value.company = CompanyId::new("company-2").unwrap();
                value
            },
            {
                let mut value = revision();
                value.product = "people".into();
                value
            },
            {
                let mut value = revision();
                value.workflow = "review".into();
                value
            },
            {
                let mut value = revision();
                value.version = 3;
                value
            },
        ] {
            assert!(!same_revision(&stored, &value));
        }
    }

    #[test]
    fn activation_allows_same_insertion_and_task_tightening() {
        let current = approval_document();
        assert_eq!(
            activation_compatible(&current, &approval_document(), &HashSet::new()),
            Ok(())
        );
        let inserted = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("ap2", NodeKind::Approval),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "ap2"),
                edge("e3", "ap2", "ap"),
                edge("e4", "ap", "e"),
            ],
        )
        .unwrap();
        assert_eq!(
            activation_compatible(&current, &inserted, &HashSet::new()),
            Ok(())
        );
        let tightened = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Approval),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "ap"),
                edge("e3", "ap", "e"),
            ],
        )
        .unwrap();
        assert_eq!(
            activation_compatible(&current, &tightened, &HashSet::new()),
            Ok(())
        );
    }

    #[test]
    fn activation_rejects_relaxed_or_removed_approval() {
        let current = approval_document();
        let relaxed = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("ap", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "ap"),
                edge("e3", "ap", "e"),
            ],
        )
        .unwrap();
        let removed = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![edge("e1", "s", "t"), edge("e2", "t", "e")],
        )
        .unwrap();
        for target in [relaxed, removed] {
            let error = activation_compatible(&current, &target, &HashSet::new()).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTIVE_INCOMPATIBLE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn activation_rejects_start_change_and_inflight_kind_change() {
        let current = approval_document();
        let restarted = GraphDocument::new(
            vec![
                node("s2", NodeKind::Start),
                node("t", NodeKind::Task),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s2", "t"),
                edge("e2", "t", "ap"),
                edge("e3", "ap", "e"),
            ],
        )
        .unwrap();
        let flipped = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::Task),
                node("f", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "ap"),
                edge("e3", "ap", "e"),
                edge("e4", "e", "f"),
            ],
        )
        .unwrap();
        for target in [restarted, flipped] {
            let error = activation_compatible(&current, &target, &HashSet::new()).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTIVE_INCOMPATIBLE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn activation_rejects_started_removal_and_tightening() {
        let current = approval_document();
        let started: HashSet<String> = HashSet::from(["t".to_owned()]);
        let without_t = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![edge("e1", "s", "ap"), edge("e2", "ap", "e")],
        )
        .unwrap();
        assert_eq!(
            activation_compatible(&current, &without_t, &HashSet::new()),
            Ok(())
        );
        let tightened = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Approval),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "ap"),
                edge("e3", "ap", "e"),
            ],
        )
        .unwrap();
        assert_eq!(
            activation_compatible(&current, &tightened, &HashSet::new()),
            Ok(())
        );
        for target in [&without_t, &tightened] {
            let error = activation_compatible(&current, target, &started).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTIVE_INCOMPATIBLE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn next_pointer_advances_within_bounds_only() {
        assert_eq!(next_pointer(1), Ok(2));
        assert_eq!(next_pointer(MAX_VERSION - 1), Ok(MAX_VERSION));
        for expected in [0, -1, MAX_VERSION] {
            assert_eq!(
                next_pointer(expected).unwrap_err().code,
                "GRAPH_REVISION_INVALID"
            );
        }
    }

    #[test]
    fn stale_second_publisher_cannot_pass_pointer_gate() {
        let current = pointer_from_stored(
            &company(),
            "finance",
            "approve",
            "company-1",
            "finance",
            "approve",
            1,
            1,
            100,
            100,
        )
        .unwrap();
        assert_eq!(require_pointer(&current, 1), Ok(()));
        for expected in [0, 2] {
            let error = require_pointer(&current, expected).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let newer = pointer_from_stored(
            &company(),
            "finance",
            "approve",
            "company-1",
            "finance",
            "approve",
            3,
            3,
            100,
            300,
        )
        .unwrap();
        let error = require_pointer(&newer, 1).unwrap_err();
        assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let applied = pointer_from_stored(
            &company(),
            "finance",
            "approve",
            "company-1",
            "finance",
            "approve",
            2,
            2,
            100,
            200,
        )
        .unwrap();
        assert_eq!(applied_pointer(&applied, 2, 1), Ok(()));
        let inserted = pointer_from_stored(
            &company(),
            "finance",
            "approve",
            "company-1",
            "finance",
            "approve",
            2,
            1,
            100,
            100,
        )
        .unwrap();
        assert_eq!(applied_pointer(&inserted, 2, 0), Ok(()));
        for (pointer, target, expected) in [(&newer, 2, 1), (&applied, 2, 0), (&current, 2, 1)] {
            let error = applied_pointer(pointer, target, expected).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn stored_revision_maps_exactly() {
        let doc = serde_json::to_string(&document()).unwrap();
        let stored = revision_from_stored(
            &company(),
            "finance",
            "approve",
            2,
            "company-1",
            "finance",
            "approve",
            1,
            &doc,
            "user-1",
            100,
        )
        .unwrap();
        assert_eq!(stored, revision());
    }

    #[test]
    fn stored_revision_from_another_scope_fails_closed() {
        let doc = serde_json::to_string(&document()).unwrap();
        for (stored_company, stored_product, stored_workflow) in [
            ("company-2", "finance", "approve"),
            ("company-1", "people", "approve"),
            ("company-1", "finance", "review"),
        ] {
            let error = business(
                revision_from_stored(
                    &company(),
                    "finance",
                    "approve",
                    2,
                    stored_company,
                    stored_product,
                    stored_workflow,
                    1,
                    &doc,
                    "user-1",
                    100,
                )
                .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[test]
    fn stored_revision_with_bad_facts_fails_closed() {
        let doc = serde_json::to_string(&document()).unwrap();
        let bad_doc =
            serde_json::to_string(&json!({"schemaVersion": 1, "nodes": [], "edges": []})).unwrap();
        for (schema_version, created_by, created_at, stored_doc) in [
            (2, "user-1", 100, &doc),
            (1, "", 100, &doc),
            (1, "user-1", 0, &doc),
            (1, "user-1", 100, &bad_doc),
        ] {
            let error = business(
                revision_from_stored(
                    &company(),
                    "finance",
                    "approve",
                    2,
                    "company-1",
                    "finance",
                    "approve",
                    schema_version,
                    stored_doc,
                    created_by,
                    created_at,
                )
                .unwrap_err(),
            );
            assert_eq!(
                error.code, "GRAPH_REVISION_SOURCE_INVALID",
                "{schema_version} {created_by:?} {created_at}"
            );
        }
    }

    #[test]
    fn activate_rejects_invalid_stored_document() {
        let mut bad = document();
        bad.edges.pop();
        let error = business(
            revision_from_stored(
                &company(),
                "finance",
                "approve",
                2,
                "company-1",
                "finance",
                "approve",
                1,
                &serde_json::to_string(&bad).unwrap(),
                "user-1",
                100,
            )
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    fn document_with_amount(amount: &str) -> String {
        "{\"schemaVersion\":1,\"nodes\":[{\"id\":\"s\",\"kind\":\"start\"},{\"id\":\"t\",\"kind\":\"task\",\"config\":{\"amount\":AMOUNT}},{\"id\":\"e\",\"kind\":\"end\"}],\"edges\":[{\"id\":\"e1\",\"from\":\"s\",\"to\":\"t\",\"kind\":\"next\"},{\"id\":\"e2\",\"from\":\"t\",\"to\":\"e\",\"kind\":\"next\"}]}"
            .replace("AMOUNT", amount)
    }

    #[test]
    fn stored_revision_rejects_high_precision_amounts() {
        for amount in ["0.1234567890123456789", "1e-400"] {
            let doc = document_with_amount(amount);
            let error = business(
                revision_from_stored(
                    &company(),
                    "finance",
                    "approve",
                    2,
                    "company-1",
                    "finance",
                    "approve",
                    1,
                    &doc,
                    "user-1",
                    100,
                )
                .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID", "{amount}");
            assert_eq!(error.kind, FailureKind::Unavailable, "{amount}");
        }
    }

    #[test]
    fn stored_revision_accepts_exact_amount() {
        let doc = document_with_amount("0.1234567890123456");
        let stored = revision_from_stored(
            &company(),
            "finance",
            "approve",
            2,
            "company-1",
            "finance",
            "approve",
            1,
            &doc,
            "user-1",
            100,
        )
        .unwrap();
        assert_eq!(stored.version, 2);
    }

    #[test]
    fn activate_gate_requires_present_valid_revision() {
        assert_eq!(activatable(Some(revision())).unwrap(), revision());
        assert_eq!(
            activatable(None).unwrap_err().code,
            "GRAPH_REVISION_NOT_FOUND"
        );
    }

    #[test]
    fn pointer_allows_rollback_to_older_version() {
        let pointer = pointer_from_stored(
            &company(),
            "finance",
            "approve",
            "company-1",
            "finance",
            "approve",
            1,
            5,
            100,
            200,
        )
        .unwrap();
        assert_eq!(pointer.version, 1);
        assert_eq!(pointer.pointer_version, 5);
        assert_eq!(pointer.validate(), Ok(()));
    }

    #[test]
    fn pointer_rejects_invalid_facts_and_other_scope() {
        for (version, pointer_version, created_at, updated_at) in [
            (0, 1, 100, 100),
            (2, 0, 100, 100),
            (2, 1, 0, 100),
            (2, 1, 200, 100),
        ] {
            assert!(
                pointer_from_stored(
                    &company(),
                    "finance",
                    "approve",
                    "company-1",
                    "finance",
                    "approve",
                    version,
                    pointer_version,
                    created_at,
                    updated_at,
                )
                .is_err()
            );
        }
        let error = business(
            pointer_from_stored(
                &company(),
                "finance",
                "approve",
                "company-2",
                "finance",
                "approve",
                2,
                1,
                100,
                100,
            )
            .unwrap_err(),
        );
        assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID");
    }

    #[test]
    fn sql_is_scoped_and_pointer_cas_bound() {
        assert!(
            REVISION_BY_KEY
                .contains("WHERE company_id=$1 AND product=$2 AND workflow=$3 AND version=$4"),
            "{REVISION_BY_KEY}"
        );
        assert!(
            REVISION_BY_KEY.contains("graph_doc::text AS graph_doc"),
            "{REVISION_BY_KEY}"
        );
        assert!(
            ACTIVE_BY_KEY.contains("WHERE company_id=$1 AND product=$2 AND workflow=$3"),
            "{ACTIVE_BY_KEY}"
        );
        assert!(
            INSERT_REVISION.contains("ON CONFLICT(company_id,product,workflow,version) DO NOTHING"),
            "{INSERT_REVISION}"
        );
        assert!(
            INSERT_ACTIVE.contains("VALUES($1,$2,$3,$4,1,$5,$5)"),
            "{INSERT_ACTIVE}"
        );
        assert!(
            INSERT_ACTIVE.contains("ON CONFLICT(company_id,product,workflow) DO NOTHING"),
            "{INSERT_ACTIVE}"
        );
        assert!(
            SWAP_ACTIVE.contains("pointer_version=pointer_version+1"),
            "{SWAP_ACTIVE}"
        );
        assert!(SWAP_ACTIVE.contains("pointer_version=$6"), "{SWAP_ACTIVE}");
        assert!(SWAP_ACTIVE.contains("AND version=$7"), "{SWAP_ACTIVE}");
        assert!(SWAP_ACTIVE.contains("company_id=$1"), "{SWAP_ACTIVE}");
        assert!(SWAP_ACTIVE.contains("updated_at<=$5"), "{SWAP_ACTIVE}");
        assert!(
            STARTED_NODES.contains("workflow_graph_runs"),
            "{STARTED_NODES}"
        );
        assert!(
            STARTED_NODES.contains("cursor_node AS node_id"),
            "{STARTED_NODES}"
        );
        assert!(
            STARTED_NODES.contains("workflow_graph_run_steps s"),
            "{STARTED_NODES}"
        );
        assert!(STARTED_NODES.contains("r.version=$4"), "{STARTED_NODES}");
        assert!(
            STARTED_NODES.contains("status NOT IN ('completed','failed','cancelled')"),
            "{STARTED_NODES}"
        );
    }

    #[test]
    fn store_constructs_as_default() {
        assert_eq!(PgGraphRevisionStore::new(), PgGraphRevisionStore::default());
    }
}
