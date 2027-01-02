use crate::domain::default_workflow::MAX_VERSION;
use crate::domain::graph_document::{GraphDocument, NodeKind, SCHEMA_VERSION};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};
use std::collections::{HashMap, HashSet, VecDeque};

type Error = PgTransactionError<BusinessError>;

const INSERT_REVISION: &str = "INSERT INTO workflow_graph_revisions(company_id,product,workflow,version,schema_version,graph_doc,created_by,created_at) \
 VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
 ON CONFLICT(company_id,product,workflow,version) DO NOTHING";
const REVISION_BY_KEY: &str = "SELECT company_id,product,workflow,schema_version,graph_doc::text AS graph_doc,created_by,created_at \
 FROM workflow_graph_revisions WHERE company_id=$1 AND product=$2 AND workflow=$3 AND version=$4";
const ACTIVE_BY_KEY: &str = "SELECT company_id,product,workflow,version,pointer_version,created_at,updated_at \
 FROM workflow_graph_active WHERE company_id=$1 AND product=$2 AND workflow=$3";
const ACTIVE_BY_KEY_FOR_UPDATE: &str = "SELECT company_id,product,workflow,version,pointer_version,created_at,updated_at \
 FROM workflow_graph_active WHERE company_id=$1 AND product=$2 AND workflow=$3 FOR UPDATE";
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
    if (1..MAX_VERSION).contains(&expected) {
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

pub struct ActivateArgs<'a> {
    pub company: &'a CompanyId,
    pub product: &'a str,
    pub workflow: &'a str,
    pub target_version: i64,
    pub expected_pointer: i64,
    pub now: i64,
}

struct StoredRevisionArgs<'a> {
    company: &'a CompanyId,
    product: &'a str,
    workflow: &'a str,
    version: i64,
    stored_company: &'a str,
    stored_product: &'a str,
    stored_workflow: &'a str,
    schema_version: i64,
    stored_doc: &'a str,
    created_by: &'a str,
    created_at: i64,
}

struct StoredPointerArgs<'a> {
    company: &'a CompanyId,
    product: &'a str,
    workflow: &'a str,
    stored_company: &'a str,
    stored_product: &'a str,
    stored_workflow: &'a str,
    version: i64,
    pointer_version: i64,
    created_at: i64,
    updated_at: i64,
}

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

fn bypassable(document: &GraphDocument, avoid: &str) -> bool {
    let Some(entry) = document.entry() else {
        return false;
    };
    if entry == avoid {
        return false;
    }
    let mut ends: HashSet<&str> = HashSet::new();
    for node in &document.nodes {
        if node.kind == NodeKind::End {
            ends.insert(node.id.as_str());
        }
    }
    let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in &document.edges {
        next.entry(edge.from.as_str())
            .or_default()
            .push(edge.to.as_str());
    }
    let mut seen: HashSet<&str> = HashSet::from([entry]);
    let mut queue: VecDeque<&str> = VecDeque::from([entry]);
    while let Some(current) = queue.pop_front() {
        if ends.contains(current) {
            return true;
        }
        if let Some(targets) = next.get(current) {
            for &target in targets {
                if target != avoid && seen.insert(target) {
                    queue.push_back(target);
                }
            }
        }
    }
    false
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
    if current.entry().is_none() {
        return Err(incompatible());
    }
    let mut guarded: Vec<&str> = Vec::new();
    for node in &current.nodes {
        let tightened = node.kind == NodeKind::Task
            && target.node(&node.id).map(|next| next.kind) == Some(NodeKind::Approval);
        if node.kind == NodeKind::Approval || started.contains(&node.id) || tightened {
            guarded.push(node.id.as_str());
        }
    }
    for id in guarded {
        if bypassable(target, id) && !bypassable(current, id) {
            return Err(incompatible());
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

fn revision_from_stored(args: StoredRevisionArgs<'_>) -> Result<GraphRevision, Error> {
    let StoredRevisionArgs {
        company,
        product,
        workflow,
        version,
        stored_company,
        stored_product,
        stored_workflow,
        schema_version,
        stored_doc,
        created_by,
        created_at,
    } = args;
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
    revision_from_stored(StoredRevisionArgs {
        company,
        product,
        workflow,
        version,
        stored_company: &stored_company,
        stored_product: &stored_product,
        stored_workflow: &stored_workflow,
        schema_version,
        stored_doc: &stored_doc,
        created_by: &created_by,
        created_at,
    })
}

fn pointer_from_stored(args: StoredPointerArgs<'_>) -> Result<GraphActivePointer, Error> {
    let StoredPointerArgs {
        company,
        product,
        workflow,
        stored_company,
        stored_product,
        stored_workflow,
        version,
        pointer_version,
        created_at,
        updated_at,
    } = args;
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
    pointer_from_stored(StoredPointerArgs {
        company,
        product,
        workflow,
        stored_company: &stored_company,
        stored_product: &stored_product,
        stored_workflow: &stored_workflow,
        version,
        pointer_version,
        created_at,
        updated_at,
    })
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
            return Err(conflict().into());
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

    async fn locked_active(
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
        let row = sqlx::query(ACTIVE_BY_KEY_FOR_UPDATE)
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
        args: ActivateArgs<'_>,
    ) -> Result<GraphActivePointer, Error> {
        let ActivateArgs {
            company,
            product,
            workflow,
            target_version,
            expected_pointer,
            now,
        } = args;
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
        let current = self
            .locked_active(connection, company, product, workflow)
            .await?;
        if expected_pointer == 0 {
            if current.is_some() {
                return Err(stale().into());
            }
            let stored = self
                .revision(connection, company, product, workflow, target_version)
                .await?;
            let _target = activatable(stored)?;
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
            let Some(current) = current else {
                return Err(stale().into());
            };
            require_pointer(&current, expected_pointer)?;
            let stored = self
                .revision(connection, company, product, workflow, target_version)
                .await?;
            let target = activatable(stored)?;
            let Some(previous) = self
                .revision(connection, company, product, workflow, current.version)
                .await?
            else {
                return Err(source_invalid().into());
            };
            let started =
                started_nodes(connection, company, product, workflow, current.version).await?;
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
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode, NodeKind};
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use serde_json::json;
    use sqlx::postgres::PgPool;
    use std::path::Path;
    use super::fixture;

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
    fn activation_rejects_edge_bypass_of_approval_and_started() {
        let current = approval_document();
        let mut condition = node("c", NodeKind::Condition);
        condition.config = Some(json!({ "conditionId": "route-1" }));
        let bypassed = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                condition,
                node("t", NodeKind::Task),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                edge("e3", "c", "ap"),
                edge("e4", "t", "e"),
                edge("e5", "ap", "e"),
            ],
        )
        .unwrap();
        let error = activation_compatible(&current, &bypassed, &HashSet::new()).unwrap_err();
        assert_eq!(error.code, "GRAPH_ACTIVE_INCOMPATIBLE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let mut condition = node("c", NodeKind::Condition);
        condition.config = Some(json!({ "conditionId": "route-1" }));
        let started_bypass = GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                condition,
                node("t", NodeKind::Task),
                node("ap", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                edge("e3", "c", "ap"),
                edge("e4", "t", "ap"),
                edge("e5", "ap", "e"),
            ],
        )
        .unwrap();
        assert_eq!(
            activation_compatible(&current, &started_bypass, &HashSet::new()),
            Ok(())
        );
        let started: HashSet<String> = HashSet::from(["t".to_owned()]);
        let error = activation_compatible(&current, &started_bypass, &started).unwrap_err();
        assert_eq!(error.code, "GRAPH_ACTIVE_INCOMPATIBLE");
        assert_eq!(error.kind, FailureKind::Conflict);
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
        let current = pointer_from_stored(StoredPointerArgs {
            company: &company(),
            product: "finance",
            workflow: "approve",
            stored_company: "company-1",
            stored_product: "finance",
            stored_workflow: "approve",
            version: 1,
            pointer_version: 1,
            created_at: 100,
            updated_at: 100,
        })
        .unwrap();
        assert_eq!(require_pointer(&current, 1), Ok(()));
        for expected in [0, 2] {
            let error = require_pointer(&current, expected).unwrap_err();
            assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let newer = pointer_from_stored(StoredPointerArgs {
            company: &company(),
            product: "finance",
            workflow: "approve",
            stored_company: "company-1",
            stored_product: "finance",
            stored_workflow: "approve",
            version: 3,
            pointer_version: 3,
            created_at: 100,
            updated_at: 300,
        })
        .unwrap();
        let error = require_pointer(&newer, 1).unwrap_err();
        assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
        assert_eq!(error.kind, FailureKind::Conflict);
        let applied = pointer_from_stored(StoredPointerArgs {
            company: &company(),
            product: "finance",
            workflow: "approve",
            stored_company: "company-1",
            stored_product: "finance",
            stored_workflow: "approve",
            version: 2,
            pointer_version: 2,
            created_at: 100,
            updated_at: 200,
        })
        .unwrap();
        assert_eq!(applied_pointer(&applied, 2, 1), Ok(()));
        let inserted = pointer_from_stored(StoredPointerArgs {
            company: &company(),
            product: "finance",
            workflow: "approve",
            stored_company: "company-1",
            stored_product: "finance",
            stored_workflow: "approve",
            version: 2,
            pointer_version: 1,
            created_at: 100,
            updated_at: 100,
        })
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
        let stored = revision_from_stored(StoredRevisionArgs {
            company: &company(),
            product: "finance",
            workflow: "approve",
            version: 2,
            stored_company: "company-1",
            stored_product: "finance",
            stored_workflow: "approve",
            schema_version: 1,
            stored_doc: &doc,
            created_by: "user-1",
            created_at: 100,
        })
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
                revision_from_stored(StoredRevisionArgs {
                    company: &company(),
                    product: "finance",
                    workflow: "approve",
                    version: 2,
                    stored_company,
                    stored_product,
                    stored_workflow,
                    schema_version: 1,
                    stored_doc: &doc,
                    created_by: "user-1",
                    created_at: 100,
                })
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
                revision_from_stored(StoredRevisionArgs {
                    company: &company(),
                    product: "finance",
                    workflow: "approve",
                    version: 2,
                    stored_company: "company-1",
                    stored_product: "finance",
                    stored_workflow: "approve",
                    schema_version,
                    stored_doc,
                    created_by,
                    created_at,
                })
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
            revision_from_stored(StoredRevisionArgs {
                company: &company(),
                product: "finance",
                workflow: "approve",
                version: 2,
                stored_company: "company-1",
                stored_product: "finance",
                stored_workflow: "approve",
                schema_version: 1,
                stored_doc: &serde_json::to_string(&bad).unwrap(),
                created_by: "user-1",
                created_at: 100,
            })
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
                revision_from_stored(StoredRevisionArgs {
                    company: &company(),
                    product: "finance",
                    workflow: "approve",
                    version: 2,
                    stored_company: "company-1",
                    stored_product: "finance",
                    stored_workflow: "approve",
                    schema_version: 1,
                    stored_doc: &doc,
                    created_by: "user-1",
                    created_at: 100,
                })
                .unwrap_err(),
            );
            assert_eq!(error.code, "GRAPH_REVISION_SOURCE_INVALID", "{amount}");
            assert_eq!(error.kind, FailureKind::Unavailable, "{amount}");
        }
    }

    #[test]
    fn stored_revision_accepts_exact_amount() {
        let doc = document_with_amount("0.1234567890123456");
        let stored = revision_from_stored(StoredRevisionArgs {
            company: &company(),
            product: "finance",
            workflow: "approve",
            version: 2,
            stored_company: "company-1",
            stored_product: "finance",
            stored_workflow: "approve",
            schema_version: 1,
            stored_doc: &doc,
            created_by: "user-1",
            created_at: 100,
        })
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
        let pointer = pointer_from_stored(StoredPointerArgs {
            company: &company(),
            product: "finance",
            workflow: "approve",
            stored_company: "company-1",
            stored_product: "finance",
            stored_workflow: "approve",
            version: 1,
            pointer_version: 5,
            created_at: 100,
            updated_at: 200,
        })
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
                pointer_from_stored(StoredPointerArgs {
                    company: &company(),
                    product: "finance",
                    workflow: "approve",
                    stored_company: "company-1",
                    stored_product: "finance",
                    stored_workflow: "approve",
                    version,
                    pointer_version,
                    created_at,
                    updated_at
                })
                .is_err()
            );
        }
        let error = business(
            pointer_from_stored(StoredPointerArgs {
                company: &company(),
                product: "finance",
                workflow: "approve",
                stored_company: "company-2",
                stored_product: "finance",
                stored_workflow: "approve",
                version: 2,
                pointer_version: 1,
                created_at: 100,
                updated_at: 100,
            })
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
            ACTIVE_BY_KEY_FOR_UPDATE
                .contains("WHERE company_id=$1 AND product=$2 AND workflow=$3"),
            "{ACTIVE_BY_KEY_FOR_UPDATE}"
        );
        assert!(
            ACTIVE_BY_KEY_FOR_UPDATE.ends_with("FOR UPDATE"),
            "{ACTIVE_BY_KEY_FOR_UPDATE}"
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
        assert_eq!(PgGraphRevisionStore::new(), PgGraphRevisionStore);
    }

    async fn migrate(pool: &DatabasePool) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
            .await
            .unwrap();
    }

    async fn race_publish(
        pool: PgPool,
        revision: GraphRevision,
        expected_pointer: i64,
        now: i64,
    ) -> (GraphRevision, Result<GraphActivePointer, String>) {
        let store = PgGraphRevisionStore::new();
        let mut connection = pool.acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        let outcome = match store.insert_revision(&mut tx, &revision).await {
            Ok(_) => {
                store
                    .activate(
                        &mut tx,
                        ActivateArgs {
                            company: &revision.company,
                            product: &revision.product,
                            workflow: &revision.workflow,
                            target_version: revision.version,
                            expected_pointer,
                            now,
                        },
                    )
                    .await
            }
            Err(error) => Err(error),
        };
        match outcome {
            Ok(pointer) => {
                tx.commit().await.unwrap();
                (revision, Ok(pointer))
            }
            Err(error) => {
                let code = match error {
                    Error::Business(error) => error.code.to_owned(),
                    Error::Persistence(_) => "PERSISTENCE".to_owned(),
                };
                tx.rollback().await.unwrap();
                (revision, Err(code))
            }
        }
    }

    #[tokio::test]
    async fn conflicting_publication_preserves_winner_revision_and_prior_active() {
        fixture::with_database(2, |pool| async move {
            migrate(&pool).await;
            let tenant = company();
            let store = PgGraphRevisionStore::new();
            let make = |version: i64, document: GraphDocument, at: i64| GraphRevision {
                company: tenant.clone(),
                product: "finance".into(),
                workflow: "approve".into(),
                version,
                document,
                created_by: user(),
                created_at: at,
            };
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                assert_eq!(
                    store
                        .insert_revision(&mut tx, &make(1, document(), 100))
                        .await
                        .unwrap(),
                    GraphRevisionInsert::Inserted
                );
                store
                    .activate(
                        &mut tx,
                        ActivateArgs {
                            company: &tenant,
                            product: "finance",
                            workflow: "approve",
                            target_version: 1,
                            expected_pointer: 0,
                            now: 100,
                        },
                    )
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            }
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                assert_eq!(
                    store
                        .insert_revision(&mut tx, &make(4, document(), 400))
                        .await
                        .unwrap(),
                    GraphRevisionInsert::Inserted
                );
                let error = business(
                    store
                        .activate(
                            &mut tx,
                            ActivateArgs {
                                company: &tenant,
                                product: "finance",
                                workflow: "approve",
                                target_version: 4,
                                expected_pointer: 9,
                                now: 400,
                            },
                        )
                        .await
                        .unwrap_err(),
                );
                assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
                assert_eq!(error.kind, FailureKind::Conflict);
                tx.rollback().await.unwrap();
            }
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                assert_eq!(
                    store
                        .revision(&mut tx, &tenant, "finance", "approve", 4)
                        .await
                        .unwrap(),
                    None
                );
                assert_eq!(
                    store
                        .active(&mut tx, &tenant, "finance", "approve")
                        .await
                        .unwrap()
                        .unwrap()
                        .version,
                    1
                );
                tx.rollback().await.unwrap();
            }
            let ours = make(3, document(), 300);
            let theirs = make(3, approval_document(), 300);
            let first = tokio::spawn(race_publish(pool.raw().clone(), ours, 1, 300));
            let second = tokio::spawn(race_publish(pool.raw().clone(), theirs, 1, 300));
            let results = vec![first.await.unwrap(), second.await.unwrap()];
            let mut winner: Option<(GraphRevision, GraphActivePointer)> = None;
            let mut codes = Vec::new();
            for (revision, outcome) in results {
                match outcome {
                    Ok(pointer) => winner = Some((revision, pointer)),
                    Err(code) => codes.push(code),
                }
            }
            assert_eq!(codes, vec!["GRAPH_REVISION_CONFLICT".to_owned()]);
            let (winner_revision, winner_pointer) = winner.unwrap();
            assert_eq!(winner_pointer.version, 3);
            assert_eq!(winner_pointer.pointer_version, 2);
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            assert_eq!(
                store
                    .revision(&mut tx, &tenant, "finance", "approve", 3)
                    .await
                    .unwrap(),
                Some(winner_revision)
            );
            assert_eq!(
                store
                    .active(&mut tx, &tenant, "finance", "approve")
                    .await
                    .unwrap(),
                Some(winner_pointer)
            );
            assert_eq!(
                store
                    .revision(&mut tx, &tenant, "finance", "approve", 4)
                    .await
                    .unwrap(),
                None
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn stale_pointer_precedes_missing_and_cross_owner_target() {
        fixture::with_database(1, |pool| async move {
            migrate(&pool).await;
            let tenant = company();
            let other = CompanyId::new("company-2").unwrap();
            let store = PgGraphRevisionStore::new();
            let make = |company: CompanyId, version: i64, at: i64| GraphRevision {
                company,
                product: "finance".into(),
                workflow: "approve".into(),
                version,
                document: document(),
                created_by: user(),
                created_at: at,
            };
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                assert_eq!(
                    store
                        .insert_revision(&mut tx, &make(tenant.clone(), 1, 100))
                        .await
                        .unwrap(),
                    GraphRevisionInsert::Inserted
                );
                assert_eq!(
                    store
                        .insert_revision(&mut tx, &make(tenant.clone(), 2, 200))
                        .await
                        .unwrap(),
                    GraphRevisionInsert::Inserted
                );
                assert_eq!(
                    store
                        .insert_revision(&mut tx, &make(other.clone(), 7, 100))
                        .await
                        .unwrap(),
                    GraphRevisionInsert::Inserted
                );
                store
                    .activate(
                        &mut tx,
                        ActivateArgs {
                            company: &tenant,
                            product: "finance",
                            workflow: "approve",
                            target_version: 1,
                            expected_pointer: 0,
                            now: 100,
                        },
                    )
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            }
            for (target_version, expected_pointer) in [(99, 9), (7, 9), (99, 0)] {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                let error = business(
                    store
                        .activate(
                            &mut tx,
                            ActivateArgs {
                                company: &tenant,
                                product: "finance",
                                workflow: "approve",
                                target_version,
                                expected_pointer,
                                now: 300,
                            },
                        )
                        .await
                        .unwrap_err(),
                );
                assert_eq!(error.code, "GRAPH_ACTIVE_STALE", "{target_version}");
                assert_eq!(error.kind, FailureKind::Conflict, "{target_version}");
                tx.rollback().await.unwrap();
            }
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                let pointer = store
                    .activate(
                        &mut tx,
                        ActivateArgs {
                            company: &tenant,
                            product: "finance",
                            workflow: "approve",
                            target_version: 2,
                            expected_pointer: 1,
                            now: 300,
                        },
                    )
                    .await
                    .unwrap();
                assert_eq!(pointer.version, 2);
                assert_eq!(pointer.pointer_version, 2);
                tx.commit().await.unwrap();
            }
        })
        .await;
    }

    #[tokio::test]
    async fn concurrent_publish_and_rollback_guard_pointer_and_payload() {
        fixture::with_database(2, |pool| async move {
            migrate(&pool).await;
            let tenant = company();
            let store = PgGraphRevisionStore::new();
            let make = |version: i64, document: GraphDocument, at: i64| GraphRevision {
                company: tenant.clone(),
                product: "finance".into(),
                workflow: "approve".into(),
                version,
                document,
                created_by: user(),
                created_at: at,
            };
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                assert_eq!(
                    store
                        .insert_revision(&mut tx, &make(1, document(), 100))
                        .await
                        .unwrap(),
                    GraphRevisionInsert::Inserted
                );
                store
                    .activate(
                        &mut tx,
                        ActivateArgs {
                            company: &tenant,
                            product: "finance",
                            workflow: "approve",
                            target_version: 1,
                            expected_pointer: 0,
                            now: 100,
                        },
                    )
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            }
            let first = tokio::spawn(race_publish(
                pool.raw().clone(),
                make(2, document(), 200),
                1,
                300,
            ));
            let second = tokio::spawn(race_publish(
                pool.raw().clone(),
                make(3, document(), 300),
                1,
                300,
            ));
            let results = vec![first.await.unwrap(), second.await.unwrap()];
            let mut winner: Option<(GraphRevision, GraphActivePointer)> = None;
            let mut loser_version = 0;
            let mut codes = Vec::new();
            for (revision, outcome) in results {
                match outcome {
                    Ok(pointer) => winner = Some((revision, pointer)),
                    Err(code) => {
                        loser_version = revision.version;
                        codes.push(code);
                    }
                }
            }
            assert_eq!(codes, vec!["GRAPH_ACTIVE_STALE".to_owned()]);
            let (winner_revision, winner_pointer) = winner.unwrap();
            assert_eq!(winner_pointer.version, winner_revision.version);
            assert_eq!(winner_pointer.pointer_version, 2);
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                assert_eq!(
                    store
                        .revision(&mut tx, &tenant, "finance", "approve", loser_version)
                        .await
                        .unwrap(),
                    None
                );
                assert_eq!(
                    store
                        .active(&mut tx, &tenant, "finance", "approve")
                        .await
                        .unwrap(),
                    Some(winner_pointer.clone())
                );
                tx.rollback().await.unwrap();
            }
            let first = tokio::spawn(race_publish(
                pool.raw().clone(),
                make(1, document(), 100),
                2,
                400,
            ));
            let second = tokio::spawn(race_publish(
                pool.raw().clone(),
                make(1, document(), 100),
                2,
                400,
            ));
            let results = vec![first.await.unwrap(), second.await.unwrap()];
            let mut codes = Vec::new();
            let mut rolled: Option<GraphActivePointer> = None;
            for (_, outcome) in results {
                match outcome {
                    Ok(pointer) => rolled = Some(pointer),
                    Err(code) => codes.push(code),
                }
            }
            assert_eq!(codes, vec!["GRAPH_ACTIVE_STALE".to_owned()]);
            let rolled = rolled.unwrap();
            assert_eq!(rolled.version, 1);
            assert_eq!(rolled.pointer_version, 3);
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                let error = business(
                    store
                        .activate(
                            &mut tx,
                            ActivateArgs {
                                company: &tenant,
                                product: "finance",
                                workflow: "approve",
                                target_version: winner_revision.version,
                                expected_pointer: 2,
                                now: 500,
                            },
                        )
                        .await
                        .unwrap_err(),
                );
                assert_eq!(error.code, "GRAPH_ACTIVE_STALE");
                assert_eq!(error.kind, FailureKind::Conflict);
                tx.rollback().await.unwrap();
            }
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                let mut replacement = winner_revision.clone();
                replacement.document = approval_document();
                let error = business(
                    store
                        .insert_revision(&mut tx, &replacement)
                        .await
                        .unwrap_err(),
                );
                assert_eq!(error.code, "GRAPH_REVISION_CONFLICT");
                assert_eq!(error.kind, FailureKind::Conflict);
                tx.rollback().await.unwrap();
            }
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                assert_eq!(
                    store
                        .insert_revision(&mut tx, &winner_revision)
                        .await
                        .unwrap(),
                    GraphRevisionInsert::Replayed
                );
                assert_eq!(
                    store
                        .revision(
                            &mut tx,
                            &tenant,
                            "finance",
                            "approve",
                            winner_revision.version,
                        )
                        .await
                        .unwrap(),
                    Some(winner_revision)
                );
                assert_eq!(
                    store
                        .active(&mut tx, &tenant, "finance", "approve")
                        .await
                        .unwrap(),
                    Some(rolled)
                );
                tx.rollback().await.unwrap();
            }
        })
        .await;
    }
}
