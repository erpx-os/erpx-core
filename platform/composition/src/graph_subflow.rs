use crate::graph_resume::{authorize_execution, ExecutionAuthority};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::graph_run::{GraphRun, GraphRunScope, PgGraphRunStore};
use erpx_workflow_server::public::graph_subflow::{
    GraphSubflowScope, GraphSubflowTransition, PgGraphSubflowStore, SubflowContract,
    SubflowInvocation, SubflowOperation, SubflowStack,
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

fn parent_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH",
        "The parent invocation does not match the just-completed subflow it follows.",
    )
}

fn fence_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_SUBFLOW_CMD_FENCE_STALE",
        "The caller does not hold the current graph run lease fence.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_CMD_RUN_TERMINATED",
        "The graph run has already finished and cannot accept a subflow transition.",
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

fn invalid_output() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_OUTPUT_INVALID",
        "Provide the exact pinned output kinds of the subflow.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn ok_token(value: &str) -> bool {
    (16..=200).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

#[derive(Clone, PartialEq)]
pub struct SubflowLease {
    pub owner_token: String,
    pub lease_fence: i64,
}

fn redacted(values: &BTreeMap<String, Value>) -> BTreeMap<&str, &str> {
    values
        .keys()
        .map(|name| (name.as_str(), "<redacted>"))
        .collect()
}

impl fmt::Debug for SubflowLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let owner_token = if self.owner_token.is_empty() {
            "<absent>"
        } else {
            "<present>"
        };
        formatter
            .debug_struct("SubflowLease")
            .field("owner_token", &owner_token)
            .field("lease_fence", &self.lease_fence)
            .finish()
    }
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
) -> Result<GraphRun, Error> {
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
    check_parent(&run).map_err(Error::from)?;
    Ok(run)
}

fn check_parent(run: &GraphRun) -> Result<(), BusinessError> {
    let checkpoint = &run.checkpoint;
    let coherent = checkpoint.scope().tenant_id() == run.company.as_str()
        && checkpoint.scope().run_id() == run.run_key
        && checkpoint.pin().graph_id() == run.workflow
        && i64::try_from(checkpoint.pin().graph_revision()).ok() == Some(run.version)
        && i64::try_from(checkpoint.lease_generation()).ok() == Some(run.lease_fence);
    if !coherent {
        return Err(source_invalid());
    }
    if checkpoint.is_finished()
        || matches!(run.status.as_str(), "completed" | "failed" | "cancelled")
    {
        return Err(terminated());
    }
    Ok(())
}

fn check_callback(
    run: &GraphRun,
    actual: &SubflowStack,
    encoded: &SubflowStack,
    key: &str,
    contract: &SubflowContract,
) -> Result<(), BusinessError> {
    if actual.tenant_id() != run.company.as_str()
        || contract.tenant_id() != run.company.as_str()
    {
        return Err(scope_mismatch());
    }
    if actual.last_operation() == Some(SubflowOperation::Complete)
        && actual.last_key() == Some(key)
    {
        let popped = actual.last_frame().ok_or_else(parent_mismatch)?;
        if contract.workflow_id() != popped.workflow_id()
            || contract.version() != popped.version()
            || contract.digest() != popped.digest()
        {
            return Err(pin_mismatch());
        }
        if contract.tenant_id() != popped.tenant_id() {
            return Err(scope_mismatch());
        }
        if encoded.last_operation() == Some(SubflowOperation::Complete)
            && encoded.last_key() == Some(key)
        {
            if encoded != actual {
                return Err(parent_mismatch());
            }
            return Ok(());
        }
        let top = encoded.top().ok_or_else(parent_mismatch)?;
        if top.workflow_id() != popped.workflow_id()
            || top.version() != popped.version()
            || top.digest() != popped.digest()
            || top.tenant_id() != popped.tenant_id()
            || Some(top.privilege()) != popped.privilege()
            || top.output_bindings() != popped.output_bindings()
            || top.output_kinds() != popped.output_kinds()
        {
            return Err(parent_mismatch());
        }
        let caller = top.caller_node().ok_or_else(parent_mismatch)?;
        if run.checkpoint.current_node() == Some(caller) {
            Ok(())
        } else {
            Err(parent_mismatch())
        }
    } else {
        let top = actual.top().ok_or_else(source_invalid)?;
        if contract.workflow_id() != top.workflow_id()
            || contract.version() != top.version()
            || contract.digest() != top.digest()
        {
            return Err(pin_mismatch());
        }
        if contract.tenant_id() != top.tenant_id() {
            return Err(scope_mismatch());
        }
        let caller = top.caller_node().ok_or_else(parent_mismatch)?;
        if run.checkpoint.current_node() == Some(caller) {
            Ok(())
        } else {
            Err(parent_mismatch())
        }
    }
}

fn check_persisted_current(
    encoded: &SubflowStack,
    persisted: Option<&SubflowStack>,
    replayed: &SubflowStack,
) -> Result<(), BusinessError> {
    let Some(persisted) = persisted else {
        return Ok(());
    };
    if encoded == persisted || replayed == persisted {
        Ok(())
    } else {
        Err(parent_mismatch())
    }
}

fn check_stack_root(
    stack: &SubflowStack,
    scope: &GraphRunScope,
    root_contract: &SubflowContract,
) -> Result<(), BusinessError> {
    if stack.tenant_id() != scope.company.as_str() {
        return Err(scope_mismatch());
    }
    let root = stack.frames().first().ok_or_else(source_invalid)?;
    if root.workflow_id() != root_contract.workflow_id()
        || root.version() != root_contract.version()
        || root.digest() != root_contract.digest()
    {
        return Err(pin_mismatch());
    }
    if root.tenant_id() != root_contract.tenant_id() {
        return Err(scope_mismatch());
    }
    if root.privilege() > root_contract.max_privilege() {
        return Err(privilege_increase());
    }
    Ok(())
}

fn check_terminal_advance(
    stack: &SubflowStack,
    key: &str,
    invocation: &SubflowInvocation,
    contract: &SubflowContract,
) -> Result<(), BusinessError> {
    if stack.last_operation() != Some(SubflowOperation::Complete) || stack.last_key() == Some(key)
    {
        return Ok(());
    }
    let Some(popped) = stack.last_frame() else {
        return Ok(());
    };
    if invocation.workflow_id != popped.workflow_id()
        || invocation.version != popped.version()
        || invocation.digest != popped.digest()
        || invocation.tenant_id != popped.tenant_id()
    {
        return Ok(());
    }
    if popped.privilege() != Some(invocation.privilege)
        || invocation.output_bindings != popped.output_bindings()
    {
        return Err(parent_mismatch());
    }
    let mut expected = BTreeMap::new();
    for binding in &invocation.output_bindings {
        let Some(port) = contract
            .outputs()
            .iter()
            .find(|port| port.name() == binding.from.as_str())
        else {
            return Err(invalid_output());
        };
        expected.insert(binding.from.clone(), port.kind());
    }
    if expected != *popped.output_kinds() {
        return Err(invalid_output());
    }
    Ok(())
}

fn check_invoke_replay_kinds(
    stack: &SubflowStack,
    key: &str,
    contract: &SubflowContract,
) -> Result<(), BusinessError> {
    if stack.last_key() != Some(key) || stack.last_operation() != Some(SubflowOperation::Invoke)
    {
        return Ok(());
    }
    let top = stack.top().ok_or_else(source_invalid)?;
    if !top.output_bindings().is_empty() && top.output_kinds().is_empty() {
        return Err(invalid_output());
    }
    for (name, kind) in top.output_kinds() {
        if contract
            .outputs()
            .iter()
            .find(|port| port.name() == name.as_str())
            .is_none_or(|port| port.kind() != *kind)
        {
            return Err(invalid_output());
        }
    }
    Ok(())
}

#[derive(Clone, PartialEq)]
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

impl fmt::Debug for InvokeSubflowCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InvokeSubflowCommand")
            .field("scope", &self.scope)
            .field("lease", &self.lease)
            .field("pinned_version", &self.pinned_version)
            .field("authority", &self.authority)
            .field("root_contract", &self.root_contract)
            .field("encoded_stack", &"<redacted>")
            .field("key", &self.key)
            .field("contract", &self.contract)
            .field("invocation", &self.invocation)
            .field("values", &redacted(&self.values))
            .finish()
    }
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
        check_stack_root(&stack, &self.scope, &self.root_contract)?;
        check_terminal_advance(&stack, &self.key, &self.invocation, &self.contract)?;
        stack.invoke(
            stack.revision(),
            &self.key,
            &self.contract,
            &self.invocation,
            &self.values,
        )?;
        check_invoke_replay_kinds(&stack, &self.key, &self.contract)?;
        Ok(scope)
    }
}

#[derive(Clone, PartialEq)]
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

impl fmt::Debug for CompleteSubflowCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CompleteSubflowCommand")
            .field("scope", &self.scope)
            .field("lease", &self.lease)
            .field("pinned_version", &self.pinned_version)
            .field("authority", &self.authority)
            .field("root_contract", &self.root_contract)
            .field("encoded_stack", &"<redacted>")
            .field("key", &self.key)
            .field("contract", &self.contract)
            .field("outputs", &redacted(&self.outputs))
            .finish()
    }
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
        let stack = SubflowStack::parse(&self.encoded_stack)?;
        check_stack_root(&stack, &self.scope, &self.root_contract)?;
        stack.complete(stack.revision(), &self.key, &self.contract, &self.outputs)?;
        Ok(scope)
    }
}

#[derive(Clone, PartialEq)]
pub struct LoadSubflowStackCommand {
    pub scope: GraphRunScope,
    pub lease: SubflowLease,
    pub pinned_version: i64,
    pub authority: ExecutionAuthority,
    pub root_contract: SubflowContract,
}

impl fmt::Debug for LoadSubflowStackCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LoadSubflowStackCommand")
            .field("scope", &self.scope)
            .field("lease", &self.lease)
            .field("pinned_version", &self.pinned_version)
            .field("authority", &self.authority)
            .field("root_contract", &self.root_contract)
            .finish()
    }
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

#[derive(Clone, PartialEq)]
pub struct CompleteSubflowResult {
    pub stack: SubflowStack,
    pub outputs: BTreeMap<String, Value>,
    pub transition: GraphSubflowTransition,
}

impl fmt::Debug for CompleteSubflowResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CompleteSubflowResult")
            .field("stack", &self.stack)
            .field("outputs", &redacted(&self.outputs))
            .field("transition", &self.transition)
            .finish()
    }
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
                    let encoded =
                        SubflowStack::parse(&command.encoded_stack).map_err(Error::from)?;
                    let persisted = subflows
                        .load_persisted_stack(
                            connection,
                            &subflow_scope,
                            &command.lease.owner_token,
                            &command.root_contract,
                            now,
                        )
                        .await?;
                    let replayed = encoded
                        .invoke(
                            encoded.revision(),
                            &command.key,
                            &command.contract,
                            &command.invocation,
                            &command.values,
                        )
                        .map_err(Error::from)?;
                    check_persisted_current(&encoded, persisted.as_ref(), &replayed)
                        .map_err(Error::from)?;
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
                    let run = check_run(
                        &runs,
                        connection,
                        &command.scope,
                        &command.lease,
                        command.pinned_version,
                    )
                    .await?;
                    let stack = SubflowStack::parse(&command.encoded_stack)
                        .map_err(Error::from)?;
                    let persisted = subflows
                        .load_persisted_stack(
                            connection,
                            &subflow_scope,
                            &command.lease.owner_token,
                            &command.root_contract,
                            now,
                        )
                        .await?;
                    let replayed = stack
                        .complete(
                            stack.revision(),
                            &command.key,
                            &command.contract,
                            &command.outputs,
                        )
                        .map_err(Error::from)?
                        .0;
                    check_persisted_current(&stack, persisted.as_ref(), &replayed)
                        .map_err(Error::from)?;
                    let actual = persisted.as_ref().unwrap_or(&stack);
                    check_callback(&run, actual, &stack, &command.key, &command.contract)
                        .map_err(Error::from)?;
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
    use erpx_workflow_server::public::graph::{EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind};
    use erpx_workflow_server::public::graph_run::{CheckpointScope, CheckpointState};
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

    fn invoked_stack() -> String {
        SubflowStack::new(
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
            &BTreeMap::from([("title".to_owned(), json!("hello"))]),
        )
        .unwrap()
        .encode()
        .unwrap()
    }

    fn completed_stack() -> String {
        let invoked = SubflowStack::parse(&invoked_stack()).unwrap();
        let (done, _) = invoked
            .complete(
                1,
                "k-complete",
                &child_contract(),
                &BTreeMap::from([("result".to_owned(), json!("ok"))]),
            )
            .unwrap();
        done.encode().unwrap()
    }

    fn forged_root_stack() -> String {
        SubflowStack::new(
            "company-1",
            "approve",
            2,
            &dig('c'),
            Privilege::Administrator,
        )
        .unwrap()
        .invoke(
            0,
            "k-invoke",
            &child_contract(),
            &invocation(),
            &BTreeMap::from([("title".to_owned(), json!("hello"))]),
        )
        .unwrap()
        .encode()
        .unwrap()
    }

    fn complete_cmd() -> CompleteSubflowCommand {
        CompleteSubflowCommand {
            scope: scope(),
            lease: lease(),
            pinned_version: 1,
            authority: authority(),
            root_contract: root_contract(),
            encoded_stack: invoked_stack(),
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

    fn checkpoint_scope() -> CheckpointScope {
        CheckpointScope::new("company-1", "run-key-1").unwrap()
    }

    fn running_checkpoint_at(current: &str) -> CheckpointState {
        let document = GraphDocument::new(
            vec![
                GraphNode {
                    id: "s".to_owned(),
                    kind: NodeKind::Start,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "e".to_owned(),
                    kind: NodeKind::End,
                    label: None,
                    config: None,
                },
            ],
            vec![GraphEdge {
                id: "e1".to_owned(),
                from: "s".to_owned(),
                to: "e".to_owned(),
                kind: EdgeKind::Next,
                label: None,
                config: None,
            }],
        )
        .unwrap();
        CheckpointState::for_document(checkpoint_scope(), "approve", 1, &document, current).unwrap()
    }

    fn running_checkpoint() -> CheckpointState {
        running_checkpoint_at("s")
    }

    fn parent_run(checkpoint: CheckpointState, status: &str) -> GraphRun {
        GraphRun {
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            run_key: "run-key-1".to_owned(),
            start_node: "s".to_owned(),
            version: 1,
            status: status.to_owned(),
            cursor_node: checkpoint.current_node().map(str::to_owned),
            cursor_seq: i64::try_from(checkpoint.revision()).unwrap(),
            lease_token: None,
            lease_fence: i64::try_from(checkpoint.lease_generation()).unwrap(),
            lease_until: None,
            created_at: 900,
            updated_at: 950,
            checkpoint,
        }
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
    fn invoke_indirect_reentry_mixed_version_is_recursive() {
        let mut command = invoke_cmd();
        command.encoded_stack = invoked_stack();
        command.key = "k-next".to_owned();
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
    fn invoke_forged_root_version_is_pin_mismatch() {
        let mut command = invoke_cmd();
        command.encoded_stack = forged_root_stack();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PIN_MISMATCH"
        );
    }

    #[test]
    fn invoke_replay_widened_output_kind_is_invalid_output() {
        let mut command = invoke_cmd();
        command.encoded_stack = invoked_stack();
        assert!(command.validate(NOW).is_ok());
        let mut widened: Value = serde_json::from_str(&invoked_stack()).unwrap();
        widened["frames"][1]["outputKinds"]["result"] = json!("json");
        command.encoded_stack = widened.to_string();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
    }

    #[test]
    fn invoke_replay_after_lease_transfer_preserves_original_child_pin() {
        let mut command = invoke_cmd();
        command.encoded_stack = invoked_stack();
        command.lease = SubflowLease {
            owner_token: "owner-2-token-0002".to_owned(),
            lease_fence: 2,
        };
        assert!(command.validate(NOW).is_ok());
        command.contract = SubflowContract::new(
            "child",
            2,
            &dig('c'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        command.invocation = SubflowInvocation {
            workflow_id: "child".to_owned(),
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
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn parent_after_lease_transfer_is_accepted_at_invoking_node() {
        let scope = checkpoint_scope();
        let leased = running_checkpoint().acquire_lease(0, &scope).unwrap();
        let released = leased
            .release_lease(leased.revision(), &scope, leased.lease_generation())
            .unwrap();
        let transferred = released.acquire_lease(released.revision(), &scope).unwrap();
        assert_eq!(transferred.lease_generation(), 2);
        let run = parent_run(transferred, "running");
        assert_eq!(run.lease_fence, 2);
        assert!(check_parent(&run).is_ok());
        let stack = SubflowStack::parse(&invoked_stack()).unwrap();
        assert!(
            check_callback(&run, &stack, &stack, "k-complete", &child_contract()).is_ok()
        );
    }

    #[test]
    fn invoke_advance_after_terminal_child_mismatch_is_rejected() {
        let invoked = SubflowStack::parse(&invoked_stack()).unwrap();
        let (done, _) = invoked
            .complete(
                1,
                "k-complete",
                &child_contract(),
                &BTreeMap::from([("result".to_owned(), json!("ok"))]),
            )
            .unwrap();
        let encoded = done.encode().unwrap();
        let mut command = invoke_cmd();
        command.encoded_stack = encoded.clone();
        command.key = "k-next".to_owned();
        assert!(command.validate(NOW).is_ok());
        command.invocation.output_bindings = vec![OutputBinding {
            from: "result".to_owned(),
            to: "other".to_owned(),
        }];
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
        let mut command = invoke_cmd();
        command.encoded_stack = encoded;
        command.key = "k-next".to_owned();
        command.invocation.privilege = Privilege::Viewer;
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
    }

    #[test]
    fn invoke_advance_after_legacy_terminal_without_last_frame_is_accepted() {
        let mut stripped: Value = serde_json::from_str(&completed_stack()).unwrap();
        stripped.as_object_mut().unwrap().remove("lastFrame");
        let mut command = invoke_cmd();
        command.encoded_stack = stripped.to_string();
        command.key = "k-next".to_owned();
        assert!(command.validate(NOW).is_ok());
        let mut sibling = invoke_cmd();
        sibling.encoded_stack = stripped.to_string();
        sibling.key = "k-next".to_owned();
        sibling.contract = SubflowContract::new(
            "sibling",
            1,
            &dig('c'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        sibling.invocation = SubflowInvocation {
            workflow_id: "sibling".to_owned(),
            version: 1,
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
        assert!(sibling.validate(NOW).is_ok());
    }

    #[test]
    fn invoke_advance_after_terminal_without_privilege_is_rejected() {
        let mut stripped: Value = serde_json::from_str(&completed_stack()).unwrap();
        stripped["lastFrame"]
            .as_object_mut()
            .unwrap()
            .remove("privilege");
        let mut command = invoke_cmd();
        command.encoded_stack = stripped.to_string();
        command.key = "k-next".to_owned();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
    }

    #[test]
    fn invoke_advance_after_terminal_with_changed_output_kind_is_invalid_output() {
        let mut command = invoke_cmd();
        command.encoded_stack = completed_stack();
        command.key = "k-next".to_owned();
        assert!(command.validate(NOW).is_ok());
        command.contract = SubflowContract::new(
            "child",
            1,
            &dig('b'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![Port::new("result", ValueKind::Json, true).unwrap()],
        )
        .unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
    }

    #[test]
    fn invoke_advance_after_terminal_allows_different_child_pin() {
        let mut command = invoke_cmd();
        command.encoded_stack = completed_stack();
        command.key = "k-next".to_owned();
        assert!(command.validate(NOW).is_ok());
        command.contract = SubflowContract::new(
            "child",
            2,
            &dig('c'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        command.invocation = SubflowInvocation {
            workflow_id: "child".to_owned(),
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
        assert!(command.validate(NOW).is_ok());
        let mut command = invoke_cmd();
        command.encoded_stack = completed_stack();
        command.key = "k-next".to_owned();
        command.contract = SubflowContract::new(
            "child",
            1,
            &dig('c'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        command.invocation = SubflowInvocation {
            workflow_id: "child".to_owned(),
            version: 1,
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
        assert!(command.validate(NOW).is_ok());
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
    fn complete_child_version_drift_is_pin_mismatch() {
        let mut command = complete_cmd();
        command.contract = SubflowContract::new(
            "child",
            2,
            &dig('b'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn complete_forged_root_version_is_pin_mismatch() {
        let mut command = complete_cmd();
        command.encoded_stack = forged_root_stack();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PIN_MISMATCH"
        );
    }

    #[test]
    fn complete_child_digest_drift_is_pin_mismatch() {
        let mut command = complete_cmd();
        command.contract = SubflowContract::new(
            "child",
            1,
            &dig('c'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn complete_replay_with_same_key_and_pin_is_ok() {
        let invoked = SubflowStack::new(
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
            &BTreeMap::from([("title".to_owned(), json!("hello"))]),
        )
        .unwrap();
        let (done, _) = invoked
            .complete(
                1,
                "k-complete",
                &child_contract(),
                &BTreeMap::from([("result".to_owned(), json!("ok"))]),
            )
            .unwrap();
        let mut command = complete_cmd();
        command.encoded_stack = done.encode().unwrap();
        assert!(command.validate(NOW).is_ok());
    }

    #[test]
    fn parent_cancelled_is_terminated() {
        let run = parent_run(running_checkpoint(), "cancelled");
        assert_eq!(
            code(check_parent(&run).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_RUN_TERMINATED"
        );
    }

    #[test]
    fn parent_finished_checkpoint_is_terminated() {
        let scope = checkpoint_scope();
        let leased = running_checkpoint().acquire_lease(0, &scope).unwrap();
        let finished = leased.finish(1, &scope, 1, "k-finish").unwrap();
        let run = parent_run(finished, "running");
        assert_eq!(
            code(check_parent(&run).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_RUN_TERMINATED"
        );
    }

    #[test]
    fn parent_checkpoint_revision_drift_is_source_invalid() {
        let mut run = parent_run(running_checkpoint(), "running");
        run.version = 2;
        assert_eq!(
            code(check_parent(&run).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_SOURCE_INVALID"
        );
    }

    #[test]
    fn parent_running_is_accepted() {
        let run = parent_run(running_checkpoint(), "running");
        assert!(check_parent(&run).is_ok());
    }

    #[test]
    fn complete_callback_at_invoking_node_is_accepted() {
        let run = parent_run(running_checkpoint(), "running");
        let stack = SubflowStack::parse(&invoked_stack()).unwrap();
        assert!(
            check_callback(&run, &stack, &stack, "k-complete", &child_contract()).is_ok()
        );
    }

    #[test]
    fn complete_callback_away_from_invoking_node_is_parent_mismatch() {
        let run = parent_run(running_checkpoint(), "running");
        let mut forged: Value = serde_json::from_str(&invoked_stack()).unwrap();
        forged["frames"][1]["callerNode"] = json!("node-9");
        let stack = SubflowStack::parse(&forged.to_string()).unwrap();
        assert_eq!(
            code(
                check_callback(&run, &stack, &stack, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
        let moved_run = parent_run(running_checkpoint_at("e"), "running");
        let stack = SubflowStack::parse(&invoked_stack()).unwrap();
        assert_eq!(
            code(
                check_callback(&moved_run, &stack, &stack, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
    }

    #[test]
    fn complete_replay_binds_child_version_to_persisted_popped_frame() {
        let run = parent_run(running_checkpoint_at("s"), "running");
        let stack = SubflowStack::parse(&completed_stack()).unwrap();
        assert!(
            check_callback(&run, &stack, &stack, "k-complete", &child_contract()).is_ok()
        );
        let drifted = SubflowContract::new(
            "child",
            2,
            &dig('b'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        assert_eq!(
            code(
                check_callback(&run, &stack, &stack, "k-complete", &drifted).unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PIN_MISMATCH"
        );
    }

    #[test]
    fn complete_replay_binds_parent_node_from_invoked_encoded_stack() {
        let run = parent_run(running_checkpoint_at("e"), "running");
        let persisted = SubflowStack::parse(&completed_stack()).unwrap();
        let encoded = SubflowStack::parse(&invoked_stack()).unwrap();
        assert_eq!(
            code(
                check_callback(&run, &persisted, &encoded, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
    }

    #[test]
    fn complete_binds_parent_and_child_version_to_persisted_not_encoded() {
        let run = parent_run(running_checkpoint_at("e"), "running");
        let actual = SubflowStack::parse(&invoked_stack()).unwrap();
        let mut forged: Value = serde_json::from_str(&invoked_stack()).unwrap();
        forged["frames"][1]["callerNode"] = json!("e");
        let encoded = SubflowStack::parse(&forged.to_string()).unwrap();
        assert_eq!(
            code(
                check_callback(&run, &actual, &encoded, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
        let at_caller = parent_run(running_checkpoint_at("s"), "running");
        let drifted = SubflowContract::new(
            "child",
            2,
            &dig('b'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        assert_eq!(
            code(
                check_callback(&at_caller, &actual, &actual, "k-complete", &drifted)
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PIN_MISMATCH"
        );
    }

    #[test]
    fn complete_callback_child_tenant_drift_is_scope_mismatch() {
        let run = parent_run(running_checkpoint_at("s"), "running");
        let mut forged: Value = serde_json::from_str(&invoked_stack()).unwrap();
        forged["frames"][1]["tenantId"] = json!("company-2");
        assert_eq!(
            code(SubflowStack::parse(&forged.to_string()).unwrap_err()),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut completed: Value = serde_json::from_str(&completed_stack()).unwrap();
        completed["lastFrame"]["tenantId"] = json!("company-2");
        assert_eq!(
            code(SubflowStack::parse(&completed.to_string()).unwrap_err()),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut drifted: Value = serde_json::from_str(&invoked_stack()).unwrap();
        drifted["tenantId"] = json!("company-2");
        for frame in drifted["frames"].as_array_mut().unwrap() {
            frame["tenantId"] = json!("company-2");
        }
        let stack = SubflowStack::parse(&drifted.to_string()).unwrap();
        assert_eq!(
            code(
                check_callback(&run, &stack, &stack, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_SCOPE_MISMATCH"
        );
        let mut drifted: Value = serde_json::from_str(&completed_stack()).unwrap();
        drifted["tenantId"] = json!("company-2");
        for frame in drifted["frames"].as_array_mut().unwrap() {
            frame["tenantId"] = json!("company-2");
        }
        drifted["lastFrame"]["tenantId"] = json!("company-2");
        let stack = SubflowStack::parse(&drifted.to_string()).unwrap();
        assert_eq!(
            code(
                check_callback(&run, &stack, &stack, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_SCOPE_MISMATCH"
        );
        let drifted = SubflowContract::new(
            "child",
            1,
            &dig('b'),
            "company-2",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap();
        let stack = SubflowStack::parse(&invoked_stack()).unwrap();
        assert_eq!(
            code(check_callback(&run, &stack, &stack, "k-complete", &drifted).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn complete_replay_encoded_popped_drift_is_parent_mismatch() {
        let run = parent_run(running_checkpoint_at("s"), "running");
        let persisted = SubflowStack::parse(&completed_stack()).unwrap();
        let mut forged: Value = serde_json::from_str(&completed_stack()).unwrap();
        forged["lastFrame"]["outputBindings"][0]["to"] = json!("other");
        let encoded = SubflowStack::parse(&forged.to_string()).unwrap();
        assert_eq!(
            code(
                check_callback(&run, &persisted, &encoded, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
    }

    #[test]
    fn complete_replay_encoded_changed_last_outputs_is_parent_mismatch() {
        let run = parent_run(running_checkpoint_at("s"), "running");
        let persisted = SubflowStack::parse(&completed_stack()).unwrap();
        let mut forged: Value = serde_json::from_str(&completed_stack()).unwrap();
        forged["lastOutputs"]["outcome"] = json!("changed");
        let encoded = SubflowStack::parse(&forged.to_string()).unwrap();
        assert_eq!(
            code(
                check_callback(&run, &persisted, &encoded, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
    }

    #[test]
    fn complete_replay_invoked_top_drift_from_popped_is_parent_mismatch() {
        let run = parent_run(running_checkpoint_at("s"), "running");
        let persisted = SubflowStack::parse(&completed_stack()).unwrap();
        let mut forged: Value = serde_json::from_str(&invoked_stack()).unwrap();
        forged["frames"][1]["outputBindings"][0]["to"] = json!("other");
        let encoded = SubflowStack::parse(&forged.to_string()).unwrap();
        assert_eq!(
            code(
                check_callback(&run, &persisted, &encoded, "k-complete", &child_contract())
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
    }

    #[test]
    fn resume_duplicate_complete_changed_outputs_rejected_before_callback() {
        let run = parent_run(running_checkpoint_at("s"), "running");
        let invoked = SubflowStack::parse(&invoked_stack()).unwrap();
        let (persisted, _) = invoked
            .complete(
                1,
                "k-complete",
                &child_contract(),
                &BTreeMap::from([("result".to_owned(), json!("ok"))]),
            )
            .unwrap();
        let (replayed_changed, _) = invoked
            .complete(
                1,
                "k-complete",
                &child_contract(),
                &BTreeMap::from([("result".to_owned(), json!("changed"))]),
            )
            .unwrap();
        assert_eq!(
            code(
                check_persisted_current(&invoked, Some(&persisted), &replayed_changed)
                    .unwrap_err()
            ),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
        let (replayed_same, _) = invoked
            .complete(
                1,
                "k-complete",
                &child_contract(),
                &BTreeMap::from([("result".to_owned(), json!("ok"))]),
            )
            .unwrap();
        assert!(
            check_persisted_current(&invoked, Some(&persisted), &replayed_same).is_ok()
        );
        assert!(
            check_callback(&run, &persisted, &invoked, "k-complete", &child_contract()).is_ok()
        );
    }

    #[test]
    fn complete_duplicate_with_changed_outputs_is_invalid_output() {
        let invoked = SubflowStack::new(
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
            &BTreeMap::from([("title".to_owned(), json!("hello"))]),
        )
        .unwrap();
        let (done, _) = invoked
            .complete(
                1,
                "k-complete",
                &child_contract(),
                &BTreeMap::from([("result".to_owned(), json!("ok"))]),
            )
            .unwrap();
        let mut command = complete_cmd();
        command.encoded_stack = done.encode().unwrap();
        command.outputs = BTreeMap::from([("result".to_owned(), json!("changed"))]);
        assert_eq!(
            code(command.validate(NOW).unwrap_err()),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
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

    #[test]
    fn lease_debug_redacts_owner_token() {
        let text = format!("{:?}", lease());
        assert!(!text.contains("owner-1-token-0001"));
        assert!(text.contains("<present>"));
        assert!(text.contains("lease_fence: 1"));
    }

    #[test]
    fn command_debug_redacts_token_values_and_encoded_stack() {
        let mut invoke = invoke_cmd();
        invoke.lease.owner_token = "sentinel-lease-token".to_owned();
        invoke.values = BTreeMap::from([("title".to_owned(), json!("sentinel-secret-value"))]);
        let text = format!("{invoke:?}");
        assert!(!text.contains("sentinel-lease-token"));
        assert!(!text.contains("sentinel-secret-value"));
        assert!(!text.contains(invoke.encoded_stack.as_str()));
        assert!(text.contains("values: {\"title\": \"<redacted>\"}"));

        let mut complete = complete_cmd();
        complete.lease.owner_token = "sentinel-lease-token".to_owned();
        complete.outputs =
            BTreeMap::from([("result".to_owned(), json!("sentinel-output-value"))]);
        let text = format!("{complete:?}");
        assert!(!text.contains("sentinel-lease-token"));
        assert!(!text.contains("sentinel-output-value"));
        assert!(!text.contains("sentinel-secret-value"));
        assert!(!text.contains(complete.encoded_stack.as_str()));
        assert!(text.contains("outputs: {\"result\": \"<redacted>\"}"));

        let mut load = load_cmd();
        load.lease.owner_token = "sentinel-lease-token".to_owned();
        let text = format!("{load:?}");
        assert!(!text.contains("sentinel-lease-token"));
    }

    fn sibling_contract() -> SubflowContract {
        SubflowContract::new(
            "sibling",
            1,
            &dig('c'),
            "company-1",
            Privilege::Operator,
            vec![port("title")],
            vec![port("result")],
        )
        .unwrap()
    }

    fn sibling_invocation() -> SubflowInvocation {
        SubflowInvocation {
            workflow_id: "sibling".to_owned(),
            version: 1,
            digest: dig('c'),
            tenant_id: "company-1".to_owned(),
            privilege: Privilege::Operator,
            caller_node: "t".to_owned(),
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

    #[test]
    fn sibling_invoke_from_stale_invoked_stack_is_parent_mismatch() {
        let invoked = SubflowStack::parse(&invoked_stack()).unwrap();
        let completed = SubflowStack::parse(&completed_stack()).unwrap();
        let replayed = invoked
            .invoke(
                invoked.revision(),
                "k-sibling",
                &sibling_contract(),
                &sibling_invocation(),
                &BTreeMap::from([("title".to_owned(), json!("hello"))]),
            )
            .unwrap();
        assert_eq!(
            code(check_persisted_current(&invoked, Some(&completed), &replayed).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
        let sibling_replayed = completed
            .invoke(
                completed.revision(),
                "k-sibling",
                &sibling_contract(),
                &sibling_invocation(),
                &BTreeMap::from([("title".to_owned(), json!("hello"))]),
            )
            .unwrap();
        assert!(check_persisted_current(&completed, Some(&completed), &sibling_replayed).is_ok());
        let nested_replayed = invoked
            .invoke(
                invoked.revision(),
                "k-nested",
                &sibling_contract(),
                &sibling_invocation(),
                &BTreeMap::from([("title".to_owned(), json!("hello"))]),
            )
            .unwrap();
        assert!(check_persisted_current(&invoked, Some(&invoked), &nested_replayed).is_ok());
    }

    #[test]
    fn invoke_replay_from_seed_base_is_current_and_unpersisted_is_current() {
        let seed = SubflowStack::parse(&encoded_stack()).unwrap();
        let persisted = SubflowStack::parse(&invoked_stack()).unwrap();
        let replayed = seed
            .invoke(
                seed.revision(),
                "k-invoke",
                &child_contract(),
                &invocation(),
                &BTreeMap::from([("title".to_owned(), json!("hello"))]),
            )
            .unwrap();
        assert_eq!(replayed, persisted);
        assert!(check_persisted_current(&seed, Some(&persisted), &replayed).is_ok());
        assert!(check_persisted_current(&seed, None, &replayed).is_ok());
    }

    #[test]
    fn stale_complete_same_key_replay_is_current_but_new_key_is_parent_mismatch() {
        let invoked = SubflowStack::parse(&invoked_stack()).unwrap();
        let completed = SubflowStack::parse(&completed_stack()).unwrap();
        let outputs = BTreeMap::from([("result".to_owned(), json!("ok"))]);
        let same_key = invoked
            .complete(invoked.revision(), "k-complete", &child_contract(), &outputs)
            .unwrap()
            .0;
        assert_eq!(same_key, completed);
        assert!(check_persisted_current(&invoked, Some(&completed), &same_key).is_ok());
        let new_key = invoked
            .complete(invoked.revision(), "k-complete-2", &child_contract(), &outputs)
            .unwrap()
            .0;
        assert_eq!(
            code(check_persisted_current(&invoked, Some(&completed), &new_key).unwrap_err()),
            "GRAPH_SUBFLOW_CMD_PARENT_MISMATCH"
        );
    }

    #[test]
    fn complete_result_debug_redacts_outputs() {
        let result = CompleteSubflowResult {
            stack: SubflowStack::parse(&completed_stack()).unwrap(),
            outputs: BTreeMap::from([("result".to_owned(), json!("sentinel-output-value"))]),
            transition: GraphSubflowTransition::Applied,
        };
        let text = format!("{result:?}");
        assert!(!text.contains("sentinel-output-value"));
        assert!(text.contains("outputs: {\"result\": \"<redacted>\"}"));
    }
}
