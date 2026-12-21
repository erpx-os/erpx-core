use crate::graph_resume::{authorize_execution, ExecutionAuthority};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore};
use erpx_workflow_server::public::graph_subflow::{
    GraphSubflowScope, GraphSubflowTransition, PgGraphSubflowStore, SubflowContract,
    SubflowInvocation, SubflowStack,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::{collections::BTreeMap, fmt};

type Error = PgTransactionError<BusinessError>;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_CMD_INVALID",
        "A subflow command with an exact scope, fenced lease, pinned version, actor approval, and key is required.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "GRAPH_SUBFLOW_CMD_SCOPE_MISMATCH",
        "The subflow command is outside the exact graph run scope.",
    )
}

fn pin_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_CMD_PIN_MISMATCH",
        "Provide the exact pinned workflow id, version, and digest for this graph run scope.",
    )
}

fn fence_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_SUBFLOW_CMD_FENCE_STALE",
        "The caller does not hold the current graph run lease fence.",
    )
}

fn run_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "GRAPH_SUBFLOW_CMD_RUN_NOT_FOUND",
        "The graph run does not exist in this scope.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_SUBFLOW_CMD_SOURCE_INVALID",
        "The stored graph run does not match the exact command scope.",
    )
}

fn privilege_increase() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_PRIVILEGE_INCREASE",
        "A subflow cannot run with more privilege than its contract allows.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn ok_token(value: &str) -> bool {
    (16..=200).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubflowLease {
    pub owner_token: String,
    pub lease_fence: i64,
}

fn check_common(
    scope: &GraphRunScope,
    lease: &SubflowLease,
    pinned_version: i64,
    authority: &ExecutionAuthority,
    root_contract: &SubflowContract,
    now: i64,
) -> Result<GraphSubflowScope, BusinessError> {
    scope.validate()?;
    if !ok_token(&lease.owner_token) || lease.lease_fence < 1 || pinned_version < 1 || now <= 0 {
        return Err(invalid());
    }
    authorize_execution(authority, scope, now)?;
    if root_contract.tenant_id() != scope.company.as_str()
        || root_contract.workflow_id() != scope.workflow
    {
        return Err(scope_mismatch());
    }
    if i64::try_from(root_contract.version()).ok() != Some(pinned_version) {
        return Err(pin_mismatch());
    }
    Ok(GraphSubflowScope {
        company: scope.company.clone(),
        product: scope.product.clone(),
        workflow: scope.workflow.clone(),
        run_key: scope.run_key.clone(),
    })
}

async fn check_run(
    runs: &PgGraphRunStore,
    connection: &mut PgConnection,
    scope: &GraphRunScope,
    lease: &SubflowLease,
    pinned_version: i64,
) -> Result<(), Error> {
    let run = runs
        .load(connection, scope)
        .await?
        .ok_or_else(|| Error::from(run_not_found()))?;
    if run.company != scope.company
        || run.product != scope.product
        || run.workflow != scope.workflow
        || run.run_key != scope.run_key
    {
        return Err(source_invalid().into());
    }
    if run.version != pinned_version {
        return Err(pin_mismatch().into());
    }
    if run.lease_fence != lease.lease_fence {
        return Err(fence_stale().into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct InvokeSubflowCommand {
    pub scope: GraphRunScope,
    pub lease: SubflowLease,
    pub pinned_version: i64,
    pub authority: ExecutionAuthority,
    pub root_contract: SubflowContract,
    pub encoded_stack: String,
    pub key: String,
    pub contract: SubflowContract,
    pub invocation: SubflowInvocation,
    pub values: BTreeMap<String, Value>,
}

impl InvokeSubflowCommand {
    pub fn validate(&self, now: i64) -> Result<GraphSubflowScope, BusinessError> {
        if !ok_id(&self.key) {
            return Err(invalid());
        }
        let scope = check_common(
            &self.scope,
            &self.lease,
            self.pinned_version,
            &self.authority,
            &self.root_contract,
            now,
        )?;
        if self.invocation.workflow_id != self.contract.workflow_id()
            || self.invocation.version != self.contract.version()
            || self.invocation.digest != self.contract.digest()
        {
            return Err(pin_mismatch());
        }
        if self.invocation.tenant_id != self.scope.company.as_str()
            || self.contract.tenant_id() != self.scope.company.as_str()
        {
            return Err(scope_mismatch());
        }
        if self.invocation.privilege > self.contract.max_privilege() {
            return Err(privilege_increase());
        }
        let stack = SubflowStack::parse(&self.encoded_stack)?;
        stack.invoke(
            stack.revision(),
            &self.key,
            &self.contract,
            &self.invocation,
            &self.values,
        )?;
        Ok(scope)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompleteSubflowCommand {
    pub scope: GraphRunScope,
    pub lease: SubflowLease,
    pub pinned_version: i64,
    pub authority: ExecutionAuthority,
    pub root_contract: SubflowContract,
    pub encoded_stack: String,
    pub key: String,
    pub contract: SubflowContract,
    pub outputs: BTreeMap<String, Value>,
}

impl CompleteSubflowCommand {
    pub fn validate(&self, now: i64) -> Result<GraphSubflowScope, BusinessError> {
        if !ok_id(&self.key) {
            return Err(invalid());
        }
        let scope = check_common(
            &self.scope,
            &self.lease,
            self.pinned_version,
            &self.authority,
            &self.root_contract,
            now,
        )?;
        if self.contract.tenant_id() != self.scope.company.as_str() {
            return Err(scope_mismatch());
        }
        Ok(scope)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadSubflowStackCommand {
    pub scope: GraphRunScope,
    pub lease: SubflowLease,
    pub pinned_version: i64,
    pub authority: ExecutionAuthority,
    pub root_contract: SubflowContract,
}

impl LoadSubflowStackCommand {
    pub fn validate(&self, now: i64) -> Result<GraphSubflowScope, BusinessError> {
        check_common(
            &self.scope,
            &self.lease,
            self.pinned_version,
            &self.authority,
            &self.root_contract,
            now,
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct InvokeSubflowResult {
    pub stack: SubflowStack,
    pub transition: GraphSubflowTransition,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompleteSubflowResult {
    pub stack: SubflowStack,
    pub outputs: BTreeMap<String, Value>,
    pub transition: GraphSubflowTransition,
}

#[derive(Clone, PartialEq)]
pub struct LoadSubflowStackResult {
    pub stack: Option<SubflowStack>,
}

impl fmt::Debug for LoadSubflowStackResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let stack = match &self.stack {
            Some(stack) => format!(
                "<present revision={} depth={}>",
                stack.revision(),
                stack.depth()
            ),
            None => "<absent>".to_owned(),
        };
        formatter
            .debug_struct("LoadSubflowStackResult")
            .field("stack", &stack)
            .finish()
    }
}

pub struct PgGraphSubflowCommands {
    unit: PgUnitOfWork,
    runs: PgGraphRunStore,
    subflows: PgGraphSubflowStore,
}

impl PgGraphSubflowCommands {
    pub fn new(unit: PgUnitOfWork) -> Self {
        Self {
            unit,
            runs: PgGraphRunStore::new(),
            subflows: PgGraphSubflowStore::new(),
        }
    }

    pub async fn invoke(
        &self,
        command: InvokeSubflowCommand,
        now: i64,
    ) -> Result<InvokeSubflowResult, Error> {
        let subflow_scope = command.validate(now)?;
        let runs = self.runs;
        let subflows = self.subflows;
        self.unit
            .run(TransactionOptions::default(), move |connection| {
                let command = command.clone();
                let subflow_scope = subflow_scope.clone();
                Box::pin(async move {
                    check_run(
                        &runs,
                        connection,
                        &command.scope,
                        &command.lease,
                        command.pinned_version,
                    )
                    .await?;
                    let (stack, transition) = subflows
                        .invoke_persisted(
                            connection,
                            &subflow_scope,
                            &command.lease.owner_token,
                            &command.root_contract,
                            &command.encoded_stack,
                            &command.key,
                            &command.contract,
                            &command.invocation,
                            &command.values,
                            now,
                        )
                        .await?;
                    Ok(InvokeSubflowResult { stack, transition })
                })
            })
            .await
    }

    pub async fn complete(
        &self,
        command: CompleteSubflowCommand,
        now: i64,
    ) -> Result<CompleteSubflowResult, Error> {
        let subflow_scope = command.validate(now)?;
        let runs = self.runs;
        let subflows = self.subflows;
        self.unit
            .run(TransactionOptions::default(), move |connection| {
                let command = command.clone();
                let subflow_scope = subflow_scope.clone();
                Box::pin(async move {
                    check_run(
                        &runs,
                        connection,
                        &command.scope,
                        &command.lease,
                        command.pinned_version,
                    )
                    .await?;
                    let (stack, outputs, transition) = subflows
                        .complete_persisted(
                            connection,
                            &subflow_scope,
                            &command.lease.owner_token,
                            &command.root_contract,
                            &command.encoded_stack,
                            &command.key,
                            &command.contract,
                            &command.outputs,
                            now,
                        )
                        .await?;
                    Ok(CompleteSubflowResult {
                        stack,
                        outputs,
                        transition,
                    })
                })
            })
            .await
    }

    pub async fn load_stack(
        &self,
        command: LoadSubflowStackCommand,
        now: i64,
    ) -> Result<LoadSubflowStackResult, Error> {
        let subflow_scope = command.validate(now)?;
        let runs = self.runs;
        let subflows = self.subflows;
        self.unit
            .run(TransactionOptions::default(), move |connection| {
                let command = command.clone();
                let subflow_scope = subflow_scope.clone();
                Box::pin(async move {
                    check_run(
                        &runs,
                        connection,
                        &command.scope,
                        &command.lease,
                        command.pinned_version,
                    )
                    .await?;
                    let stack = subflows
                        .load_persisted_stack(
                            connection,
                            &subflow_scope,
                            &command.lease.owner_token,
                            &command.root_contract,
                            now,
                        )
                        .await?;
                    Ok(LoadSubflowStackResult { stack })
                })
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_resume::EXECUTE_PERMISSION;
    use erpx_platform_shared_server::public::CompanyId;
    use erpx_workflow_server::public::graph_subflow::{
        InputBinding, OutputBinding, Port, Privilege, ValueKind,
    };
    use serde_json::json;

    const NOW: i64 = 1_000;

    fn dig(c: char) -> String {
        c.to_string().repeat(64)
    }

    fn scope() -> GraphRunScope {
        GraphRunScope {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-key-1".to_owned(),
        }
    }

    fn authority() -> ExecutionAuthority {
        ExecutionAuthority {
            actor: "user-1".to_owned(),
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".to_owned(),
            workflows: vec!["approve".to_owned()],
            permissions: vec![EXECUTE_PERMISSION.to_owned()],
            expires_at: 2_000,
        }
    }

    fn port(name: &str) -> Port {
        Port::new(name, ValueKind::Text, true).unwrap()
    }

    fn root_contract() -> SubflowContract {
        SubflowContract::new(
            "approve",
            1,
            &dig('a'),
            "company-1",
            Privilege::Administrator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap()
    }

    fn child_contract() -> SubflowContract {
        SubflowContract::new(
            "child",
            1,
            &dig('b'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap()
    }

    fn invocation() -> SubflowInvocation {
        SubflowInvocation {
            workflow_id: "child".to_owned(),
            version: 1,
            digest: dig('b'),
            tenant_id: "company-1".to_owned(),
            privilege: Privilege::Operator,
            caller_node: "s".to_owned(),
            input_bindings: vec![InputBinding {
                from: "title".to_owned(),
                to: "title".to_owned(),
            }],
            output_bindings: vec![OutputBinding {
                from: "result".to_owned(),
                to: "outcome".to_owned(),
            }],
        }
    }

    fn lease() -> SubflowLease {
        SubflowLease {
            owner_token: "owner-1-token-0001".to_owned(),
            lease_fence: 1,
        }
    }

    fn encoded_stack() -> String {
        SubflowStack::new(
            "company-1",
            "approve",
            1,
            &dig('a'),
            Privilege::Administrator,
        )
        .unwrap()
        .encode()
        .unwrap()
    }

    fn invoke_cmd() -> InvokeSubflowCommand {
        InvokeSubflowCommand {
            scope: scope(),
            lease: lease(),
            pinned_version: 1,
            authority: authority(),
            root_contract: root_contract(),
            encoded_stack: encoded_stack(),
            key: "k-invoke".to_owned(),
            contract: child_contract(),
            invocation: invocation(),
            values: BTreeMap::from([("title".to_owned(), json!("hello"))]),
        }
    }

    fn complete_cmd() -> CompleteSubflowCommand {
        CompleteSubflowCommand {
            scope: scope(),
            lease: lease(),
            pinned_version: 1,
            authority: authority(),
            root_contract: root_contract(),
            encoded_stack: encoded_stack(),
            key: "k-complete".to_owned(),
            contract: child_contract(),
            outputs: BTreeMap::from([("result".to_owned(), json!("ok"))]),
        }
    }

    fn load_cmd() -> LoadSubflowStackCommand {
        LoadSubflowStackCommand {
            scope: scope(),
            lease: lease(),
            pinned_version: 1,
            authority: authority(),
            root_contract: root_contract(),
        }
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    #[test]
    fn invoke_valid_derives_exact_subflow_scope() {
        let derived = invoke_cmd().validate(NOW).unwrap();
        assert_eq!(
            derived,
            GraphSubflowScope {
                company: CompanyId::new("company-1").unwrap(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                run_key: "run-key-1".to_owned(),
            }
        );
        assert!(complete_cmd().validate(NOW).is_ok());
    }

    #[test]
    fn invoke_wrong_company_authority_is_scope_mismatch() {
        let mut command = invoke_cmd();
        command.authority.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_RESUME_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn invoke_authority_without_execute_permission_is_rejected() {
        let mut command = invoke_cmd();
        command.authority.permissions = Vec::new();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_RESUME_PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn invoke_expired_authority_is_rejected() {
        let mut command = invoke_cmd();
        command.authority.expires_at = NOW;
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_RESUME_CONTEXT_EXPIRED"
        );
    }

    #[test]
    fn invoke_wrong_pinned_version_is_pin_mismatch() {
        let mut command = invoke_cmd();
        command.pinned_version = 2;
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PIN_MISMATCH"
        );
    }

    #[test]
    fn invoke_root_outside_scope_is_scope_mismatch() {
        let mut command = invoke_cmd();
        command.root_contract = SubflowContract::new(
            "other",
            1,
            &dig('a'),
            "company-1",
            Privilege::Administrator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn invoke_unfenced_lease_is_invalid() {
        let mut command = invoke_cmd();
        command.lease.lease_fence = 0;
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_INVALID"
        );
    }

    #[test]
    fn invoke_invocation_pin_diverging_from_contract_is_pin_mismatch() {
        let mut command = invoke_cmd();
        command.invocation.digest = dig('c');
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PIN_MISMATCH"
        );
    }

    #[test]
    fn invoke_invocation_tenant_outside_scope_is_scope_mismatch() {
        let mut command = invoke_cmd();
        command.invocation.tenant_id = "company-2".to_owned();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn invoke_invocation_privilege_escalation_is_privilege_increase() {
        let mut command = invoke_cmd();
        command.invocation.privilege = Privilege::Administrator;
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
    }

    #[test]
    fn invoke_parent_reentry_across_versions_is_recursive() {
        let mut command = invoke_cmd();
        command.contract = SubflowContract::new(
            "approve",
            2,
            &dig('c'),
            "company-1",
            Privilege::Administrator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        command.invocation = SubflowInvocation {
            workflow_id: "approve".to_owned(),
            version: 2,
            digest: dig('c'),
            tenant_id: "company-1".to_owned(),
            privilege: Privilege::Operator,
            caller_node: "s".to_owned(),
            input_bindings: vec![InputBinding {
                from: "title".to_owned(),
                to: "title".to_owned(),
            }],
            output_bindings: vec![OutputBinding {
                from: "result".to_owned(),
                to: "outcome".to_owned(),
            }],
        };
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
    }

    #[test]
    fn invoke_at_max_depth_is_depth_exceeded() {
        let mut stack = SubflowStack::new(
            "company-1",
            "approve",
            1,
            &dig('a'),
            Privilege::Administrator,
        )
        .unwrap();
        for i in 1..16 {
            let workflow = format!("w-{i}");
            let contract = SubflowContract::new(
                &workflow,
                1,
                &dig('b'),
                "company-1",
                Privilege::Administrator,
                Vec::new(),
                Vec::new(),
            )
            .unwrap();
            let next_invocation = SubflowInvocation {
                workflow_id: workflow,
                version: 1,
                digest: dig('b'),
                tenant_id: "company-1".to_owned(),
                privilege: Privilege::Administrator,
                caller_node: "s".to_owned(),
                input_bindings: Vec::new(),
                output_bindings: Vec::new(),
            };
            stack = stack
                .invoke(
                    u64::try_from(i - 1).unwrap(),
                    &format!("k{i}"),
                    &contract,
                    &next_invocation,
                    &BTreeMap::new(),
                )
                .unwrap();
        }
        assert_eq!(stack.depth(), 16);
        let mut command = invoke_cmd();
        command.encoded_stack = stack.encode().unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_DEPTH_EXCEEDED"
        );
    }

    #[test]
    fn complete_contract_tenant_outside_scope_is_scope_mismatch() {
        let mut command = complete_cmd();
        command.contract = SubflowContract::new(
            "child",
            1,
            &dig('b'),
            "company-2",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn load_valid_derives_exact_subflow_scope() {
        let derived = load_cmd().validate(NOW).unwrap();
        assert_eq!(
            derived,
            GraphSubflowScope {
                company: CompanyId::new("company-1").unwrap(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                run_key: "run-key-1".to_owned(),
            }
        );
    }

    #[test]
    fn load_wrong_company_authority_is_scope_mismatch() {
        let mut command = load_cmd();
        command.authority.company = CompanyId::new("company-2").unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_RESUME_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn load_authority_without_execute_permission_is_rejected() {
        let mut command = load_cmd();
        command.authority.permissions = Vec::new();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_RESUME_PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn load_expired_authority_is_rejected() {
        let mut command = load_cmd();
        command.authority.expires_at = NOW;
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_RESUME_CONTEXT_EXPIRED"
        );
    }

    #[test]
    fn load_wrong_pinned_version_is_pin_mismatch() {
        let mut command = load_cmd();
        command.pinned_version = 2;
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PIN_MISMATCH"
        );
    }

    #[test]
    fn load_root_outside_scope_is_scope_mismatch() {
        let mut command = load_cmd();
        command.root_contract = SubflowContract::new(
            "other",
            1,
            &dig('a'),
            "company-1",
            Privilege::Administrator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn load_unfenced_lease_is_invalid() {
        let mut command = load_cmd();
        command.lease.lease_fence = 0;
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_INVALID"
        );
    }

    #[test]
    fn load_result_debug_redacts_stored_values() {
        let stack = SubflowStack::new(
            "company-1",
            "approve",
            1,
            &dig('a'),
            Privilege::Administrator,
        )
        .unwrap()
        .invoke(
            0,
            "k-invoke",
            &child_contract(),
            &invocation(),
            &BTreeMap::from([("title".to_owned(), json!("sentinel-secret-value"))]),
        )
        .unwrap();
        let result = LoadSubflowStackResult {
            stack: Some(stack),
        };
        let text = format!("{result:?}");
        assert!(!text.contains("sentinel-secret-value"));
        assert!(text.contains("<present revision=1 depth=2>"));
    }
}
