use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fmt;

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_FRAMES: usize = 16;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_PORTS: usize = 64;
pub const MAX_BINDINGS: usize = 64;
pub const MAX_TEXT_CHARS: usize = 1024;
pub const MAX_JSON_DEPTH: usize = 4;
pub const MAX_JSON_NODES: usize = 128;
pub const MAX_JSON_TEXT_CHARS: usize = 1024;
pub const MAX_JSON_KEY_CHARS: usize = 128;

const SCRIPT_KEYS: [&str; 4] = ["script", "expression", "eval", "code"];

fn invalid_input() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_INPUT_INVALID",
        "Provide a valid subflow invocation with mapped, typed inputs.",
    )
}

fn invalid_output() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_OUTPUT_INVALID",
        "Provide subflow outputs that match the pinned output contract.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph schema version.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_SUBFLOW_REVISION_CONFLICT",
        "Reload the subflow stack and retry the transition.",
    )
}

fn pin_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_PIN_MISMATCH",
        "Provide the exact pinned workflow id, version, and digest of the subflow.",
    )
}

fn recursive() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_RECURSIVE",
        "A workflow cannot invoke itself directly or indirectly while it is on the stack.",
    )
}

fn tenant_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_TENANT_MISMATCH",
        "Provide a subflow whose tenant matches the calling stack tenant.",
    )
}

fn privilege_increase() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_PRIVILEGE_INCREASE",
        "A subflow cannot run with more privilege than its caller or its contract allows.",
    )
}

fn depth_exceeded() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_DEPTH_EXCEEDED",
        "The subflow frame stack is at its maximum depth.",
    )
}

fn no_caller() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_NO_CALLER",
        "The root frame has no caller to return outputs to.",
    )
}

fn overflow() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_OVERFLOW",
        "The subflow stack revision cannot advance further.",
    )
}

fn corrupt() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_SUBFLOW_STATE_INVALID",
        "Provide a valid persisted subflow stack.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

fn check_json(value: &Value) -> Result<(), BusinessError> {
    let mut budget = MAX_JSON_NODES;
    check_json_value(value, 0, &mut budget)
}

fn check_json_value(value: &Value, depth: usize, budget: &mut usize) -> Result<(), BusinessError> {
    if depth > MAX_JSON_DEPTH || *budget == 0 {
        return Err(corrupt());
    }
    *budget -= 1;
    match value {
        Value::Null | Value::Bool(_) => Ok(()),
        Value::Number(number) => {
            if number.as_f64().is_some_and(|v| v.is_finite()) {
                Ok(())
            } else {
                Err(corrupt())
            }
        }
        Value::String(text) => {
            if text.chars().count() <= MAX_JSON_TEXT_CHARS && !text.contains('\0') {
                Ok(())
            } else {
                Err(corrupt())
            }
        }
        Value::Array(items) => {
            for item in items {
                check_json_value(item, depth + 1, budget)?;
            }
            Ok(())
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                if key.is_empty()
                    || key.chars().count() > MAX_JSON_KEY_CHARS
                    || SCRIPT_KEYS
                        .iter()
                        .any(|blocked| key.trim().eq_ignore_ascii_case(blocked))
                {
                    return Err(corrupt());
                }
                check_json_value(item, depth + 1, budget)?;
            }
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ValueKind {
    Text,
    Integer,
    Number,
    Boolean,
    Json,
}

fn typed(value: &Value, kind: ValueKind) -> bool {
    match kind {
        ValueKind::Text => value.as_str().is_some_and(|text| {
            text.chars().count() <= MAX_TEXT_CHARS && !text.chars().any(char::is_control)
        }),
        ValueKind::Integer => value
            .as_number()
            .is_some_and(|number| number.as_i64().is_some() || number.as_u64().is_some()),
        ValueKind::Number => value
            .as_number()
            .is_some_and(|number| number.as_f64().is_some_and(|v| v.is_finite())),
        ValueKind::Boolean => value.is_boolean(),
        ValueKind::Json => check_json(value).is_ok(),
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Privilege {
    Viewer,
    Operator,
    Approver,
    Administrator,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Port {
    name: String,
    kind: ValueKind,
    required: bool,
}

impl Port {
    pub fn new(name: &str, kind: ValueKind, required: bool) -> Result<Self, BusinessError> {
        if !valid_id(name) {
            return Err(invalid_input());
        }
        Ok(Self {
            name: name.to_owned(),
            kind,
            required,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind(&self) -> ValueKind {
        self.kind
    }

    pub fn required(&self) -> bool {
        self.required
    }
}

fn valid_ports(ports: &[Port]) -> bool {
    if ports.len() > MAX_PORTS {
        return false;
    }
    let mut seen: HashSet<&str> = HashSet::new();
    ports
        .iter()
        .all(|port| valid_id(&port.name) && seen.insert(port.name.as_str()))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubflowContract {
    workflow_id: String,
    version: u32,
    digest: String,
    tenant_id: String,
    max_privilege: Privilege,
    inputs: Vec<Port>,
    outputs: Vec<Port>,
}

impl SubflowContract {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workflow_id: &str,
        version: u32,
        digest: &str,
        tenant_id: &str,
        max_privilege: Privilege,
        inputs: Vec<Port>,
        outputs: Vec<Port>,
    ) -> Result<Self, BusinessError> {
        let contract = Self {
            workflow_id: workflow_id.to_owned(),
            version,
            digest: digest.to_owned(),
            tenant_id: tenant_id.to_owned(),
            max_privilege,
            inputs,
            outputs,
        };
        contract.validate()?;
        Ok(contract)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.workflow_id)
            || self.version == 0
            || !valid_digest(&self.digest)
            || !valid_id(&self.tenant_id)
            || !valid_ports(&self.inputs)
            || !valid_ports(&self.outputs)
        {
            return Err(invalid_input());
        }
        Ok(())
    }

    pub fn workflow_id(&self) -> &str {
        &self.workflow_id
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    pub fn max_privilege(&self) -> Privilege {
        self.max_privilege
    }

    pub fn inputs(&self) -> &[Port] {
        &self.inputs
    }

    pub fn outputs(&self) -> &[Port] {
        &self.outputs
    }

    fn input_port(&self, name: &str) -> Option<&Port> {
        self.inputs.iter().find(|port| port.name == name)
    }

    fn output_port(&self, name: &str) -> Option<&Port> {
        self.outputs.iter().find(|port| port.name == name)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InputBinding {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutputBinding {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubflowInvocation {
    pub workflow_id: String,
    pub version: u32,
    pub digest: String,
    pub tenant_id: String,
    pub privilege: Privilege,
    pub caller_node: String,
    pub input_bindings: Vec<InputBinding>,
    pub output_bindings: Vec<OutputBinding>,
}

fn map_inputs(
    contract: &SubflowContract,
    bindings: &[InputBinding],
    values: &BTreeMap<String, Value>,
) -> Result<BTreeMap<String, Value>, BusinessError> {
    if bindings.len() > MAX_BINDINGS {
        return Err(invalid_input());
    }
    let mut mapped: BTreeMap<String, Value> = BTreeMap::new();
    for binding in bindings {
        if !valid_id(&binding.from) || !valid_id(&binding.to) {
            return Err(invalid_input());
        }
        let port = contract.input_port(&binding.to).ok_or_else(invalid_input)?;
        if mapped.contains_key(&binding.to) {
            return Err(invalid_input());
        }
        let value = values.get(&binding.from).ok_or_else(invalid_input)?;
        if !typed(value, port.kind()) {
            return Err(invalid_input());
        }
        mapped.insert(binding.to.clone(), value.clone());
    }
    for port in &contract.inputs {
        if port.required() && !mapped.contains_key(&port.name) {
            return Err(invalid_input());
        }
    }
    Ok(mapped)
}

fn valid_output_bindings(
    contract: &SubflowContract,
    bindings: &[OutputBinding],
) -> Result<(), BusinessError> {
    if bindings.len() > MAX_BINDINGS {
        return Err(invalid_input());
    }
    let mut from_seen: HashSet<&str> = HashSet::new();
    let mut to_seen: HashSet<&str> = HashSet::new();
    for binding in bindings {
        if !valid_id(&binding.from)
            || !valid_id(&binding.to)
            || contract.output_port(&binding.from).is_none()
            || !from_seen.insert(binding.from.as_str())
            || !to_seen.insert(binding.to.as_str())
        {
            return Err(invalid_input());
        }
    }
    Ok(())
}

fn map_outputs(
    contract: &SubflowContract,
    bindings: &[OutputBinding],
    outputs: &BTreeMap<String, Value>,
) -> Result<BTreeMap<String, Value>, BusinessError> {
    for name in outputs.keys() {
        if contract.output_port(name).is_none() {
            return Err(invalid_output());
        }
    }
    let mut mapped: BTreeMap<String, Value> = BTreeMap::new();
    for binding in bindings {
        let port = contract
            .output_port(&binding.from)
            .ok_or_else(invalid_output)?;
        let value = outputs.get(&binding.from).ok_or_else(invalid_output)?;
        if !typed(value, port.kind()) {
            return Err(invalid_output());
        }
        mapped.insert(binding.to.clone(), value.clone());
    }
    for port in &contract.outputs {
        if port.required() && !bindings.iter().any(|binding| binding.from == port.name) {
            return Err(invalid_output());
        }
    }
    Ok(mapped)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SubflowOperation {
    Invoke,
    Complete,
}

fn valid_bindings(bindings: &[OutputBinding]) -> bool {
    if bindings.len() > MAX_BINDINGS {
        return false;
    }
    let mut from_seen: HashSet<&str> = HashSet::new();
    let mut to_seen: HashSet<&str> = HashSet::new();
    bindings.iter().all(|binding| {
        valid_id(&binding.from)
            && valid_id(&binding.to)
            && from_seen.insert(binding.from.as_str())
            && to_seen.insert(binding.to.as_str())
    })
}

fn valid_output_kinds(
    kinds: &BTreeMap<String, ValueKind>,
    bindings: &[OutputBinding],
) -> bool {
    kinds.len() <= MAX_BINDINGS
        && kinds.keys().all(|name| valid_id(name))
        && (kinds.is_empty()
            || (kinds.len() == bindings.len()
                && bindings
                    .iter()
                    .all(|binding| kinds.contains_key(&binding.from))))
}

fn check_pinned_kinds(
    contract: &SubflowContract,
    kinds: &BTreeMap<String, ValueKind>,
    bindings: &[OutputBinding],
) -> Result<(), BusinessError> {
    if !bindings.is_empty() && kinds.is_empty() {
        return Err(invalid_output());
    }
    for binding in bindings {
        if !kinds.contains_key(&binding.from) {
            return Err(invalid_output());
        }
    }
    for (name, kind) in kinds {
        if contract
            .output_port(name)
            .is_none_or(|port| port.kind() != *kind)
        {
            return Err(invalid_output());
        }
    }
    Ok(())
}

fn check_terminal(
    state: &SubflowStack,
    contract: &SubflowContract,
    invocation: &SubflowInvocation,
) -> Result<(), BusinessError> {
    if state.last_operation != Some(SubflowOperation::Complete) {
        return Ok(());
    }
    let Some(popped) = &state.last_frame else {
        return Ok(());
    };
    if invocation.workflow_id != popped.workflow_id
        || invocation.version != popped.version
        || invocation.digest != popped.digest
    {
        return Ok(());
    }
    if popped.privilege != Some(invocation.privilege)
        || invocation.output_bindings != popped.output_bindings
    {
        return Err(conflict());
    }
    let mut expected: BTreeMap<String, ValueKind> = BTreeMap::new();
    for binding in &invocation.output_bindings {
        let kind = contract
            .output_port(&binding.from)
            .ok_or_else(invalid_output)?
            .kind();
        expected.insert(binding.from.clone(), kind);
    }
    if expected != popped.output_kinds {
        return Err(invalid_output());
    }
    Ok(())
}

fn redacted(values: &BTreeMap<String, Value>) -> BTreeMap<&str, &str> {
    values
        .keys()
        .map(|name| (name.as_str(), "<redacted>"))
        .collect()
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawFrame")]
pub struct Frame {
    workflow_id: String,
    version: u32,
    digest: String,
    tenant_id: String,
    privilege: Privilege,
    caller_node: Option<String>,
    inputs: BTreeMap<String, Value>,
    output_bindings: Vec<OutputBinding>,
    output_kinds: BTreeMap<String, ValueKind>,
}

impl fmt::Debug for Frame {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Frame")
            .field("workflow_id", &self.workflow_id)
            .field("version", &self.version)
            .field("digest", &"<redacted>")
            .field("tenant_id", &self.tenant_id)
            .field("privilege", &self.privilege)
            .field("caller_node", &self.caller_node)
            .field("inputs", &redacted(&self.inputs))
            .field("output_bindings", &self.output_bindings)
            .finish()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawFrame {
    workflow_id: String,
    version: u32,
    digest: String,
    tenant_id: String,
    privilege: Privilege,
    caller_node: Option<String>,
    inputs: BTreeMap<String, Value>,
    output_bindings: Vec<OutputBinding>,
    #[serde(default)]
    output_kinds: BTreeMap<String, ValueKind>,
}

impl TryFrom<RawFrame> for Frame {
    type Error = BusinessError;

    fn try_from(raw: RawFrame) -> Result<Self, BusinessError> {
        let frame = Self {
            workflow_id: raw.workflow_id,
            version: raw.version,
            digest: raw.digest,
            tenant_id: raw.tenant_id,
            privilege: raw.privilege,
            caller_node: raw.caller_node,
            inputs: raw.inputs,
            output_bindings: raw.output_bindings,
            output_kinds: raw.output_kinds,
        };
        frame.validate()?;
        Ok(frame)
    }
}

impl Frame {
    fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.workflow_id)
            || self.version == 0
            || !valid_digest(&self.digest)
            || !valid_id(&self.tenant_id)
            || self
                .caller_node
                .as_deref()
                .is_some_and(|node| !valid_id(node))
            || !valid_bindings(&self.output_bindings)
            || !valid_output_kinds(&self.output_kinds, &self.output_bindings)
        {
            return Err(corrupt());
        }
        for (name, value) in &self.inputs {
            if !valid_id(name) || check_json(value).is_err() {
                return Err(corrupt());
            }
        }
        Ok(())
    }

    pub fn workflow_id(&self) -> &str {
        &self.workflow_id
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    pub fn privilege(&self) -> Privilege {
        self.privilege
    }

    pub fn caller_node(&self) -> Option<&str> {
        self.caller_node.as_deref()
    }

    pub fn inputs(&self) -> &BTreeMap<String, Value> {
        &self.inputs
    }

    pub fn output_bindings(&self) -> &[OutputBinding] {
        &self.output_bindings
    }

    pub fn output_kinds(&self) -> &BTreeMap<String, ValueKind> {
        &self.output_kinds
    }
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PoppedFrame {
    workflow_id: String,
    version: u32,
    digest: String,
    tenant_id: String,
    output_bindings: Vec<OutputBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    privilege: Option<Privilege>,
    #[serde(default)]
    output_kinds: BTreeMap<String, ValueKind>,
}

impl fmt::Debug for PoppedFrame {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PoppedFrame")
            .field("workflow_id", &self.workflow_id)
            .field("version", &self.version)
            .field("digest", &"<redacted>")
            .field("tenant_id", &self.tenant_id)
            .field("output_bindings", &self.output_bindings)
            .finish()
    }
}

impl PoppedFrame {
    fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.workflow_id)
            || self.version == 0
            || !valid_digest(&self.digest)
            || !valid_id(&self.tenant_id)
            || !valid_bindings(&self.output_bindings)
            || !valid_output_kinds(&self.output_kinds, &self.output_bindings)
        {
            return Err(corrupt());
        }
        Ok(())
    }

    pub fn workflow_id(&self) -> &str {
        &self.workflow_id
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    pub fn output_bindings(&self) -> &[OutputBinding] {
        &self.output_bindings
    }

    pub fn privilege(&self) -> Option<Privilege> {
        self.privilege
    }

    pub fn output_kinds(&self) -> &BTreeMap<String, ValueKind> {
        &self.output_kinds
    }
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawStack")]
pub struct SubflowStack {
    version: u32,
    tenant_id: String,
    frames: Vec<Frame>,
    revision: u64,
    last_key: Option<String>,
    last_operation: Option<SubflowOperation>,
    last_outputs: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_frame: Option<PoppedFrame>,
}

impl fmt::Debug for SubflowStack {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SubflowStack")
            .field("version", &self.version)
            .field("tenant_id", &self.tenant_id)
            .field("frames", &self.frames)
            .field("revision", &self.revision)
            .field(
                "last_key",
                &self.last_key.as_ref().map(|_| "<redacted>"),
            )
            .field("last_operation", &self.last_operation)
            .field(
                "last_outputs",
                &self.last_outputs.as_ref().map(redacted),
            )
            .field("last_frame", &self.last_frame)
            .finish()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawStack {
    version: u32,
    tenant_id: String,
    frames: Vec<Frame>,
    revision: u64,
    last_key: Option<String>,
    last_operation: Option<SubflowOperation>,
    last_outputs: Option<BTreeMap<String, Value>>,
    #[serde(default)]
    last_frame: Option<PoppedFrame>,
}

impl TryFrom<RawStack> for SubflowStack {
    type Error = BusinessError;

    fn try_from(raw: RawStack) -> Result<Self, BusinessError> {
        let stack = Self {
            version: raw.version,
            tenant_id: raw.tenant_id,
            frames: raw.frames,
            revision: raw.revision,
            last_key: raw.last_key,
            last_operation: raw.last_operation,
            last_outputs: raw.last_outputs,
            last_frame: raw.last_frame,
        };
        stack.resume()
    }
}

impl SubflowStack {
    pub fn new(
        tenant_id: &str,
        root_workflow_id: &str,
        root_version: u32,
        root_digest: &str,
        root_privilege: Privilege,
    ) -> Result<Self, BusinessError> {
        if !valid_id(tenant_id) || !valid_id(root_workflow_id) {
            return Err(invalid_input());
        }
        if root_version == 0 || !valid_digest(root_digest) {
            return Err(invalid_input());
        }
        Ok(Self {
            version: SCHEMA_VERSION,
            tenant_id: tenant_id.to_owned(),
            frames: vec![Frame {
                workflow_id: root_workflow_id.to_owned(),
                version: root_version,
                digest: root_digest.to_owned(),
                tenant_id: tenant_id.to_owned(),
                privilege: root_privilege,
                caller_node: None,
                inputs: BTreeMap::new(),
                output_bindings: Vec::new(),
                output_kinds: BTreeMap::new(),
            }],
            revision: 0,
            last_key: None,
            last_operation: None,
            last_outputs: None,
            last_frame: None,
        })
    }

    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        let raw: RawStack = serde_json::from_str(json).map_err(|_| corrupt())?;
        Self::try_from(raw)
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        self.validate()?;
        serde_json::to_string(self).map_err(|_| corrupt())
    }

    pub fn resume(&self) -> Result<Self, BusinessError> {
        self.validate()?;
        Ok(self.clone())
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        let paired = match (
            self.last_key.as_deref(),
            self.last_operation,
            self.last_outputs.as_ref(),
            self.last_frame.as_ref(),
        ) {
            (None, None, None, None) => true,
            (Some(key), Some(SubflowOperation::Invoke), None, None) => valid_id(key),
            (Some(key), Some(SubflowOperation::Complete), Some(outputs), None)
            | (Some(key), Some(SubflowOperation::Complete), Some(outputs), Some(_)) => {
                valid_id(key)
                    && outputs
                        .iter()
                        .all(|(name, value)| valid_id(name) && check_json(value).is_ok())
            }
            _ => false,
        };
        if !paired
            || !valid_id(&self.tenant_id)
            || self.frames.is_empty()
            || self.frames.len() > MAX_FRAMES
        {
            return Err(corrupt());
        }
        if let Some(popped) = &self.last_frame {
            popped.validate()?;
            if popped.tenant_id != self.tenant_id
                || self
                    .frames
                    .iter()
                    .any(|frame| frame.workflow_id == popped.workflow_id)
                || popped.privilege.is_some_and(|privilege| {
                    self.frames
                        .last()
                        .is_some_and(|top| privilege > top.privilege)
                })
            {
                return Err(corrupt());
            }
        }
        let mut workflows: HashSet<&str> = HashSet::new();
        let mut previous: Option<Privilege> = None;
        for (index, frame) in self.frames.iter().enumerate() {
            frame.validate()?;
            let caller_ok = if index == 0 {
                frame.caller_node.is_none()
            } else {
                frame.caller_node.is_some()
            };
            if frame.tenant_id != self.tenant_id
                || !caller_ok
                || !workflows.insert(frame.workflow_id.as_str())
                || previous.is_some_and(|prior| frame.privilege > prior)
            {
                return Err(corrupt());
            }
            previous = Some(frame.privilege);
        }
        Ok(())
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn tenant_id(&self) -> &str {
        &self.tenant_id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    pub fn top(&self) -> Option<&Frame> {
        self.frames.last()
    }

    pub fn last_key(&self) -> Option<&str> {
        self.last_key.as_deref()
    }

    pub fn last_operation(&self) -> Option<SubflowOperation> {
        self.last_operation
    }

    pub fn last_outputs(&self) -> Option<&BTreeMap<String, Value>> {
        self.last_outputs.as_ref()
    }

    pub fn last_frame(&self) -> Option<&PoppedFrame> {
        self.last_frame.as_ref()
    }

    fn guard(
        &self,
        operation: SubflowOperation,
        expected_revision: u64,
        key: &str,
    ) -> Result<bool, BusinessError> {
        if !valid_id(key) {
            return Err(invalid_input());
        }
        if self.last_key.as_deref() == Some(key) {
            return if self.last_operation == Some(operation) {
                Ok(true)
            } else {
                Err(conflict())
            };
        }
        if expected_revision != self.revision {
            return Err(conflict());
        }
        Ok(false)
    }

    pub fn invoke(
        &self,
        expected_revision: u64,
        key: &str,
        contract: &SubflowContract,
        invocation: &SubflowInvocation,
        values: &BTreeMap<String, Value>,
    ) -> Result<Self, BusinessError> {
        let state = self.resume()?;
        if state.guard(SubflowOperation::Invoke, expected_revision, key)? {
            contract.validate()?;
            if !valid_id(&invocation.workflow_id)
                || !valid_id(&invocation.tenant_id)
                || !valid_id(&invocation.caller_node)
                || invocation.version == 0
                || !valid_digest(&invocation.digest)
            {
                return Err(invalid_input());
            }
            if state.frames.len() < 2 {
                return Err(corrupt());
            }
            if state.frames[..state.frames.len() - 1]
                .iter()
                .any(|frame| frame.workflow_id == invocation.workflow_id)
            {
                return Err(recursive());
            }
            valid_output_bindings(contract, &invocation.output_bindings)?;
            if invocation.workflow_id != contract.workflow_id()
                || invocation.version != contract.version()
                || invocation.digest != contract.digest()
            {
                return Err(pin_mismatch());
            }
            let top = state.frames.last().ok_or_else(corrupt)?;
            let caller = &state.frames[state.frames.len() - 2];
            if contract.workflow_id() != top.workflow_id
                || contract.version() != top.version
                || contract.digest() != top.digest
            {
                return Err(pin_mismatch());
            }
            if invocation.tenant_id != state.tenant_id
                || contract.tenant_id() != state.tenant_id
            {
                return Err(tenant_mismatch());
            }
            if invocation.privilege > caller.privilege
                || invocation.privilege > contract.max_privilege()
            {
                return Err(privilege_increase());
            }
            if state.frames.len() > MAX_FRAMES {
                return Err(depth_exceeded());
            }
            let inputs = map_inputs(contract, &invocation.input_bindings, values)?;
            if top.caller_node.as_deref() != Some(invocation.caller_node.as_str())
                || top.privilege != invocation.privilege
                || top.inputs != inputs
                || top.output_bindings.len() != invocation.output_bindings.len()
                || !invocation
                    .output_bindings
                    .iter()
                    .all(|binding| top.output_bindings.contains(binding))
            {
                return Err(conflict());
            }
            check_pinned_kinds(contract, &top.output_kinds, &top.output_bindings)?;
            return Ok(state);
        }
        contract.validate()?;
        if !valid_id(&invocation.workflow_id)
            || !valid_id(&invocation.tenant_id)
            || !valid_id(&invocation.caller_node)
            || invocation.version == 0
            || !valid_digest(&invocation.digest)
        {
            return Err(invalid_input());
        }
        if state
            .frames
            .iter()
            .any(|frame| frame.workflow_id == invocation.workflow_id)
        {
            return Err(recursive());
        }
        valid_output_bindings(contract, &invocation.output_bindings)?;
        if invocation.workflow_id != contract.workflow_id()
            || invocation.version != contract.version()
            || invocation.digest != contract.digest()
        {
            return Err(pin_mismatch());
        }
        if invocation.tenant_id != state.tenant_id || contract.tenant_id() != state.tenant_id {
            return Err(tenant_mismatch());
        }
        check_terminal(&state, contract, invocation)?;
        let caller = state.frames.last().ok_or_else(corrupt)?;
        if invocation.privilege > caller.privilege
            || invocation.privilege > contract.max_privilege()
        {
            return Err(privilege_increase());
        }
        if state.frames.len() >= MAX_FRAMES {
            return Err(depth_exceeded());
        }
        let inputs = map_inputs(contract, &invocation.input_bindings, values)?;
        let mut output_kinds: BTreeMap<String, ValueKind> = BTreeMap::new();
        for binding in &invocation.output_bindings {
            let kind = contract
                .output_port(&binding.from)
                .ok_or_else(invalid_input)?
                .kind();
            output_kinds.insert(binding.from.clone(), kind);
        }
        let revision = state.revision.checked_add(1).ok_or_else(overflow)?;
        let mut next = state.clone();
        next.frames.push(Frame {
            workflow_id: contract.workflow_id().to_owned(),
            version: contract.version(),
            digest: contract.digest().to_owned(),
            tenant_id: state.tenant_id.clone(),
            privilege: invocation.privilege,
            caller_node: Some(invocation.caller_node.clone()),
            inputs,
            output_bindings: invocation.output_bindings.clone(),
            output_kinds,
        });
        next.revision = revision;
        next.last_key = Some(key.to_owned());
        next.last_operation = Some(SubflowOperation::Invoke);
        next.last_outputs = None;
        next.last_frame = None;
        Ok(next)
    }

    pub fn complete(
        &self,
        expected_revision: u64,
        key: &str,
        contract: &SubflowContract,
        outputs: &BTreeMap<String, Value>,
    ) -> Result<(Self, BTreeMap<String, Value>), BusinessError> {
        let state = self.resume()?;
        if state.guard(SubflowOperation::Complete, expected_revision, key)? {
            contract.validate()?;
            let popped = state.last_frame.as_ref().ok_or_else(corrupt)?;
            if contract.workflow_id() != popped.workflow_id
                || contract.version() != popped.version
                || contract.digest() != popped.digest
            {
                return Err(pin_mismatch());
            }
            if contract.tenant_id() != state.tenant_id || popped.tenant_id != state.tenant_id {
                return Err(tenant_mismatch());
            }
            let popped_privilege = popped.privilege.ok_or_else(corrupt)?;
            if popped_privilege > contract.max_privilege() {
                return Err(privilege_increase());
            }
            check_pinned_kinds(contract, &popped.output_kinds, &popped.output_bindings)?;
            let mapped = state.last_outputs.clone().ok_or_else(corrupt)?;
            let recomputed = map_outputs(contract, &popped.output_bindings, outputs)?;
            if recomputed != mapped {
                return Err(invalid_output());
            }
            return Ok((state, mapped));
        }
        contract.validate()?;
        if state.frames.len() < 2 {
            return Err(no_caller());
        }
        let top = state.frames.last().ok_or_else(corrupt)?;
        if contract.workflow_id() != top.workflow_id
            || contract.version() != top.version
            || contract.digest() != top.digest
        {
            return Err(pin_mismatch());
        }
        if contract.tenant_id() != state.tenant_id || top.tenant_id != state.tenant_id {
            return Err(tenant_mismatch());
        }
        if top.privilege > contract.max_privilege() {
            return Err(privilege_increase());
        }
        check_pinned_kinds(contract, &top.output_kinds, &top.output_bindings)?;
        let mapped = map_outputs(contract, &top.output_bindings, outputs)?;
        let popped = PoppedFrame {
            workflow_id: top.workflow_id.clone(),
            version: top.version,
            digest: top.digest.clone(),
            tenant_id: top.tenant_id.clone(),
            output_bindings: top.output_bindings.clone(),
            privilege: Some(top.privilege),
            output_kinds: top.output_kinds.clone(),
        };
        let revision = state.revision.checked_add(1).ok_or_else(overflow)?;
        let mut next = state.clone();
        next.frames.pop();
        next.revision = revision;
        next.last_key = Some(key.to_owned());
        next.last_operation = Some(SubflowOperation::Complete);
        next.last_outputs = Some(mapped.clone());
        next.last_frame = Some(popped);
        Ok((next, mapped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dig(c: char) -> String {
        c.to_string().repeat(64)
    }

    fn root() -> SubflowStack {
        SubflowStack::new("tenant-1", "w-root", 1, &dig('0'), Privilege::Administrator).unwrap()
    }

    fn port(name: &str, kind: ValueKind, required: bool) -> Port {
        Port::new(name, kind, required).unwrap()
    }

    fn contract(workflow_id: &str, max_privilege: Privilege) -> SubflowContract {
        SubflowContract::new(
            workflow_id,
            3,
            &dig('a'),
            "tenant-1",
            max_privilege,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
                port("note", ValueKind::Text, false),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
                port("extra", ValueKind::Text, false),
            ],
        )
        .unwrap()
    }

    fn plain_contract(workflow_id: &str) -> SubflowContract {
        SubflowContract::new(
            workflow_id,
            1,
            &dig('b'),
            "tenant-1",
            Privilege::Administrator,
            Vec::new(),
            Vec::new(),
        )
        .unwrap()
    }

    fn invocation(workflow_id: &str) -> SubflowInvocation {
        SubflowInvocation {
            workflow_id: workflow_id.to_owned(),
            version: 3,
            digest: dig('a'),
            tenant_id: "tenant-1".to_owned(),
            privilege: Privilege::Operator,
            caller_node: "node-1".to_owned(),
            input_bindings: vec![
                InputBinding {
                    from: "title".to_owned(),
                    to: "title".to_owned(),
                },
                InputBinding {
                    from: "count".to_owned(),
                    to: "count".to_owned(),
                },
            ],
            output_bindings: vec![
                OutputBinding {
                    from: "result".to_owned(),
                    to: "outcome".to_owned(),
                },
                OutputBinding {
                    from: "done".to_owned(),
                    to: "finished".to_owned(),
                },
            ],
        }
    }

    fn plain_invocation(workflow_id: &str) -> SubflowInvocation {
        SubflowInvocation {
            workflow_id: workflow_id.to_owned(),
            version: 1,
            digest: dig('b'),
            tenant_id: "tenant-1".to_owned(),
            privilege: Privilege::Administrator,
            caller_node: "node-1".to_owned(),
            input_bindings: Vec::new(),
            output_bindings: Vec::new(),
        }
    }

    fn values() -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("title".to_owned(), json!("hello")),
            ("count".to_owned(), json!(2)),
        ])
    }

    fn outputs() -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("result".to_owned(), json!("ok")),
            ("done".to_owned(), json!(true)),
        ])
    }

    fn code(result: Result<SubflowStack, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    fn code_pair(
        result: Result<(SubflowStack, BTreeMap<String, Value>), BusinessError>,
    ) -> &'static str {
        result.unwrap_err().code
    }

    fn frame(
        workflow_id: &str,
        tenant_id: &str,
        privilege: Privilege,
        caller_node: Option<&str>,
    ) -> Frame {
        Frame {
            workflow_id: workflow_id.to_owned(),
            version: 1,
            digest: dig('c'),
            tenant_id: tenant_id.to_owned(),
            privilege,
            caller_node: caller_node.map(str::to_owned),
            inputs: BTreeMap::new(),
            output_bindings: Vec::new(),
            output_kinds: BTreeMap::new(),
        }
    }

    fn buried(state: &SubflowStack) -> &Frame {
        state.top().unwrap()
    }

    #[test]
    fn new_creates_root_frame_only() {
        let stack = root();
        assert_eq!(stack.version(), SCHEMA_VERSION);
        assert_eq!(stack.tenant_id(), "tenant-1");
        assert_eq!(stack.revision(), 0);
        assert_eq!(stack.depth(), 1);
        let top = buried(&stack);
        assert_eq!(top.workflow_id(), "w-root");
        assert_eq!(top.version(), 1);
        assert_eq!(top.digest(), dig('0'));
        assert_eq!(top.privilege(), Privilege::Administrator);
        assert_eq!(top.caller_node(), None);
        assert!(top.inputs().is_empty());
        assert_eq!(stack.last_key(), None);
        assert_eq!(stack.last_operation(), None);
        assert_eq!(stack.last_outputs(), None);
        assert_eq!(stack.last_frame(), None);
    }

    #[test]
    fn new_rejects_invalid_root_identity() {
        assert_eq!(
            code(SubflowStack::new(
                "has space",
                "w-root",
                1,
                &dig('0'),
                Privilege::Viewer
            )),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        assert_eq!(
            code(SubflowStack::new(
                "tenant-1",
                "w-root",
                0,
                &dig('0'),
                Privilege::Viewer
            )),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        assert_eq!(
            code(SubflowStack::new(
                "tenant-1",
                "w-root",
                1,
                "not-a-digest",
                Privilege::Viewer
            )),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        let upper = "A".repeat(64);
        assert_eq!(
            code(SubflowStack::new(
                "tenant-1",
                "w-root",
                1,
                &upper,
                Privilege::Viewer
            )),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
    }

    #[test]
    fn contract_rejects_bad_pin_and_duplicate_ports() {
        assert_eq!(
            SubflowContract::new(
                "w-sub",
                0,
                &dig('a'),
                "tenant-1",
                Privilege::Viewer,
                Vec::new(),
                Vec::new(),
            )
            .unwrap_err()
            .code,
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        assert_eq!(
            SubflowContract::new(
                "w-sub",
                1,
                "short",
                "tenant-1",
                Privilege::Viewer,
                Vec::new(),
                Vec::new(),
            )
            .unwrap_err()
            .code,
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        assert_eq!(
            SubflowContract::new(
                "w-sub",
                1,
                &dig('a'),
                "tenant-1",
                Privilege::Viewer,
                vec![
                    port("title", ValueKind::Text, true),
                    port("title", ValueKind::Text, false),
                ],
                Vec::new(),
            )
            .unwrap_err()
            .code,
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
    }

    #[test]
    fn invoke_pushes_pinned_frame_with_mapped_inputs() {
        let stack = root()
            .invoke(
                0,
                "k1",
                &contract("w-sub", Privilege::Operator),
                &invocation("w-sub"),
                &values(),
            )
            .unwrap();
        assert_eq!(stack.depth(), 2);
        assert_eq!(stack.revision(), 1);
        assert_eq!(stack.last_key(), Some("k1"));
        assert_eq!(stack.last_operation(), Some(SubflowOperation::Invoke));
        assert_eq!(stack.last_outputs(), None);
        let top = buried(&stack);
        assert_eq!(top.workflow_id(), "w-sub");
        assert_eq!(top.version(), 3);
        assert_eq!(top.digest(), dig('a'));
        assert_eq!(top.tenant_id(), "tenant-1");
        assert_eq!(top.privilege(), Privilege::Operator);
        assert_eq!(top.caller_node(), Some("node-1"));
        assert_eq!(
            top.inputs(),
            &BTreeMap::from([
                ("title".to_owned(), json!("hello")),
                ("count".to_owned(), json!(2)),
            ])
        );
        assert_eq!(top.output_bindings().len(), 2);
        assert_eq!(stack.frames()[0].workflow_id(), "w-root");
    }

    #[test]
    fn invoke_rejects_pin_mismatch() {
        let start = root();
        let target = contract("w-sub", Privilege::Operator);
        let mut version = invocation("w-sub");
        version.version = 4;
        assert_eq!(
            code(start.invoke(0, "k1", &target, &version, &values())),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let mut digest = invocation("w-sub");
        digest.digest = dig('b');
        assert_eq!(
            code(start.invoke(0, "k1", &target, &digest, &values())),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            code(start.invoke(0, "k1", &target, &invocation("w-other"), &values())),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn invoke_rejects_direct_and_indirect_recursion() {
        let start = root();
        let self_contract = plain_contract("w-root");
        let mut self_invocation = plain_invocation("w-root");
        self_invocation.version = 1;
        assert_eq!(
            code(start.invoke(0, "k1", &self_contract, &self_invocation, &BTreeMap::new())),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
        let pushed = start
            .invoke(
                0,
                "k1",
                &plain_contract("w-a"),
                &plain_invocation("w-a"),
                &BTreeMap::new(),
            )
            .unwrap();
        let nested = pushed
            .invoke(
                1,
                "k2",
                &plain_contract("w-b"),
                &plain_invocation("w-b"),
                &BTreeMap::new(),
            )
            .unwrap();
        assert_eq!(
            code(nested.invoke(
                2,
                "k3",
                &plain_contract("w-a"),
                &plain_invocation("w-a"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
    }

    #[test]
    fn invoke_rejects_different_revision_of_stacked_workflow() {
        let start = root();
        let mut shifted = plain_invocation("w-root");
        shifted.version = 2;
        shifted.digest = dig('d');
        assert_eq!(
            code(start.invoke(0, "k1", &plain_contract("w-root"), &shifted, &BTreeMap::new())),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
        let pushed = start
            .invoke(
                0,
                "k1",
                &plain_contract("w-a"),
                &plain_invocation("w-a"),
                &BTreeMap::new(),
            )
            .unwrap();
        let mut shifted_a = plain_invocation("w-a");
        shifted_a.version = 9;
        shifted_a.digest = dig('e');
        assert_eq!(
            code(pushed.invoke(1, "k2", &plain_contract("w-a"), &shifted_a, &BTreeMap::new())),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
        let nested = pushed
            .invoke(
                1,
                "k2",
                &plain_contract("w-b"),
                &plain_invocation("w-b"),
                &BTreeMap::new(),
            )
            .unwrap();
        let mut shifted_replay = plain_invocation("w-a");
        shifted_replay.version = 7;
        shifted_replay.digest = dig('f');
        assert_eq!(
            code(nested.invoke(0, "k2", &plain_contract("w-a"), &shifted_replay, &BTreeMap::new())),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
    }

    #[test]
    fn invoke_rejects_tenant_mismatch() {
        let start = root();
        let target = contract("w-sub", Privilege::Operator);
        let mut foreign = invocation("w-sub");
        foreign.tenant_id = "tenant-2".to_owned();
        assert_eq!(
            code(start.invoke(0, "k1", &target, &foreign, &values())),
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
        let foreign_contract = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "tenant-2",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            code(start.invoke(0, "k1", &foreign_contract, &invocation("w-sub"), &values())),
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
    }

    #[test]
    fn invoke_rejects_privilege_increases() {
        let low_root =
            SubflowStack::new("tenant-1", "w-root", 1, &dig('0'), Privilege::Viewer).unwrap();
        assert_eq!(
            code(low_root.invoke(
                0,
                "k1",
                &contract("w-sub", Privilege::Administrator),
                &invocation("w-sub"),
                &values()
            )),
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
        let mut elevated = invocation("w-sub");
        elevated.privilege = Privilege::Administrator;
        assert_eq!(
            code(root().invoke(
                0,
                "k1",
                &contract("w-sub", Privilege::Operator),
                &elevated,
                &values()
            )),
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
        let mut equal = invocation("w-sub");
        equal.privilege = Privilege::Viewer;
        assert!(
            root()
                .invoke(
                    0,
                    "k1",
                    &contract("w-sub", Privilege::Viewer),
                    &equal,
                    &values()
                )
                .is_ok()
        );
    }

    #[test]
    fn invoke_enforces_max_frames() {
        let mut stack = root();
        for i in 1..MAX_FRAMES {
            let workflow = format!("w-{i}");
            stack = stack
                .invoke(
                    u64::try_from(i - 1).unwrap(),
                    &format!("k{i}"),
                    &plain_contract(&workflow),
                    &plain_invocation(&workflow),
                    &BTreeMap::new(),
                )
                .unwrap();
        }
        assert_eq!(stack.depth(), MAX_FRAMES);
        assert_eq!(
            code(stack.invoke(
                u64::try_from(MAX_FRAMES - 1).unwrap(),
                "k-last",
                &plain_contract("w-last"),
                &plain_invocation("w-last"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_DEPTH_EXCEEDED"
        );
    }

    #[test]
    fn replay_at_exact_max_frames_is_allowed_but_fresh_push_is_not() {
        let mut stack = root();
        for i in 1..MAX_FRAMES {
            let workflow = format!("w-{i}");
            stack = stack
                .invoke(
                    u64::try_from(i - 1).unwrap(),
                    &format!("k{i}"),
                    &plain_contract(&workflow),
                    &plain_invocation(&workflow),
                    &BTreeMap::new(),
                )
                .unwrap();
        }
        assert_eq!(stack.depth(), MAX_FRAMES);
        assert_eq!(
            stack
                .invoke(
                    0,
                    &format!("k{}", MAX_FRAMES - 1),
                    &plain_contract(&format!("w-{}", MAX_FRAMES - 1)),
                    &plain_invocation(&format!("w-{}", MAX_FRAMES - 1)),
                    &BTreeMap::new(),
                )
                .unwrap(),
            stack
        );
        assert_eq!(
            code(stack.invoke(
                u64::try_from(MAX_FRAMES - 1).unwrap(),
                "k-last",
                &plain_contract("w-last"),
                &plain_invocation("w-last"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_DEPTH_EXCEEDED"
        );
        assert_eq!(
            code(stack.invoke(
                u64::try_from(MAX_FRAMES - 1).unwrap(),
                "k-cycle",
                &plain_contract("w-1"),
                &plain_invocation("w-1"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
    }

    #[test]
    fn nested_replay_rejects_cyclic_substitution() {
        let pushed = root()
            .invoke(
                0,
                "k1",
                &plain_contract("w-a"),
                &plain_invocation("w-a"),
                &BTreeMap::new(),
            )
            .unwrap();
        let nested = pushed
            .invoke(
                1,
                "k2",
                &plain_contract("w-b"),
                &plain_invocation("w-b"),
                &BTreeMap::new(),
            )
            .unwrap();
        assert_eq!(
            nested
                .invoke(
                    0,
                    "k2",
                    &plain_contract("w-b"),
                    &plain_invocation("w-b"),
                    &BTreeMap::new(),
                )
                .unwrap(),
            nested
        );
        assert_eq!(
            code(nested.invoke(
                0,
                "k2",
                &plain_contract("w-a"),
                &plain_invocation("w-a"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
        assert_eq!(
            code(nested.invoke(
                2,
                "k3",
                &plain_contract("w-a"),
                &plain_invocation("w-a"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
        assert_eq!(
            code(nested.invoke(
                0,
                "k1",
                &plain_contract("w-a"),
                &plain_invocation("w-a"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
    }

    #[test]
    fn invoke_rejects_unsafe_input_mapping() {
        let start = root();
        let target = contract("w-sub", Privilege::Operator);
        let mut missing_required = invocation("w-sub");
        missing_required.input_bindings.pop();
        assert_eq!(
            code(start.invoke(0, "k1", &target, &missing_required, &values())),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        let mut unknown_port = invocation("w-sub");
        unknown_port.input_bindings[1].to = "ghost".to_owned();
        assert_eq!(
            code(start.invoke(0, "k1", &target, &unknown_port, &values())),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        let mut duplicate_target = invocation("w-sub");
        duplicate_target.input_bindings[1].to = "title".to_owned();
        assert_eq!(
            code(start.invoke(0, "k1", &target, &duplicate_target, &values())),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        let mut absent_source = invocation("w-sub");
        absent_source.input_bindings[0].from = "absent".to_owned();
        assert_eq!(
            code(start.invoke(0, "k1", &target, &absent_source, &values())),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        let mut wrong_type = values();
        wrong_type.insert("count".to_owned(), json!("two"));
        assert_eq!(
            code(start.invoke(0, "k1", &target, &invocation("w-sub"), &wrong_type)),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        let mut bad_text = values();
        bad_text.insert("title".to_owned(), json!("bad\ntext"));
        assert_eq!(
            code(start.invoke(0, "k1", &target, &invocation("w-sub"), &bad_text)),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
        let mut bad_output_binding = invocation("w-sub");
        bad_output_binding.output_bindings[1].to = "outcome".to_owned();
        assert_eq!(
            code(start.invoke(0, "k1", &target, &bad_output_binding, &values())),
            "GRAPH_SUBFLOW_INPUT_INVALID"
        );
    }

    #[test]
    fn complete_pops_frame_and_maps_outputs_to_caller_names() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let mut provided = outputs();
        provided.insert("extra".to_owned(), json!("unbound"));
        let (stack, mapped) = pushed.complete(1, "k2", &target, &provided).unwrap();
        assert_eq!(stack.depth(), 1);
        assert_eq!(stack.revision(), 2);
        assert_eq!(buried(&stack).workflow_id(), "w-root");
        assert_eq!(stack.last_operation(), Some(SubflowOperation::Complete));
        assert_eq!(
            mapped,
            BTreeMap::from([
                ("outcome".to_owned(), json!("ok")),
                ("finished".to_owned(), json!(true)),
            ])
        );
        assert_eq!(stack.last_outputs(), Some(&mapped));
    }

    #[test]
    fn complete_rejects_root_and_pin_drift() {
        let target = contract("w-sub", Privilege::Operator);
        assert_eq!(
            code_pair(root().complete(0, "k1", &target, &outputs())),
            "GRAPH_SUBFLOW_NO_CALLER"
        );
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let drifted = SubflowContract::new(
            "w-sub",
            4,
            &dig('a'),
            "tenant-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            code_pair(pushed.complete(1, "k2", &drifted, &outputs())),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
    }

    #[test]
    fn complete_rejects_unsafe_output_mapping() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        assert_eq!(
            code_pair(pushed.complete(
                1,
                "k2",
                &target,
                &BTreeMap::from([("result".to_owned(), json!("ok"))])
            )),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut wrong_type = outputs();
        wrong_type.insert("done".to_owned(), json!("yes"));
        assert_eq!(
            code_pair(pushed.complete(1, "k2", &target, &wrong_type)),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut unknown = outputs();
        unknown.insert("ghost".to_owned(), json!(1));
        assert_eq!(
            code_pair(pushed.complete(1, "k2", &target, &unknown)),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut partial = invocation("w-sub");
        partial.output_bindings.pop();
        let pushed_partial = root()
            .invoke(0, "k1", &target, &partial, &values())
            .unwrap();
        assert_eq!(
            code_pair(pushed_partial.complete(1, "k2", &target, &outputs())),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
    }

    #[test]
    fn transitions_replay_idempotently_and_conflict_on_stale_revision() {
        let target = contract("w-sub", Privilege::Operator);
        let start = root();
        assert_eq!(
            code(start.invoke(9, "k1", &target, &invocation("w-sub"), &values())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let pushed = start
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        assert_eq!(
            pushed
                .invoke(0, "k1", &target, &invocation("w-sub"), &values())
                .unwrap(),
            pushed
        );
        assert_eq!(
            code_pair(pushed.complete(0, "k1", &target, &outputs())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let (done, mapped) = pushed.complete(1, "k2", &target, &outputs()).unwrap();
        let (replayed, replayed_mapped) = done.complete(1, "k2", &target, &outputs()).unwrap();
        assert_eq!(replayed, done);
        assert_eq!(replayed_mapped, mapped);
        assert_eq!(
            code(done.invoke(1, "k2", &target, &invocation("w-sub"), &values())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
    }

    #[test]
    fn complete_rejects_stale_child_after_parent_epoch_advances() {
        let target = contract("w-sub", Privilege::Operator);
        let mut grandchild = plain_invocation("w-b");
        grandchild.privilege = Privilege::Viewer;
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let nested = pushed
            .invoke(1, "k2", &plain_contract("w-b"), &grandchild, &BTreeMap::new())
            .unwrap();
        let (parent, _) = nested
            .complete(2, "k3", &plain_contract("w-b"), &BTreeMap::new())
            .unwrap();
        assert_eq!(parent.depth(), 2);
        assert_eq!(parent.revision(), 3);
        assert_eq!(
            code_pair(parent.complete(1, "k-stale", &target, &outputs())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        assert_eq!(
            code_pair(parent.complete(1, "k1", &target, &outputs())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let (done, _) = parent.complete(3, "k4", &target, &outputs()).unwrap();
        let again = done
            .invoke(4, "k5", &target, &invocation("w-sub"), &values())
            .unwrap();
        assert_eq!(
            code_pair(again.complete(3, "k4", &target, &outputs())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        assert!(again.complete(5, "k6", &target, &outputs()).is_ok());
    }

    #[test]
    fn completed_workflow_can_be_invoked_again_by_sibling() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let (done, _) = pushed.complete(1, "k2", &target, &outputs()).unwrap();
        let again = done
            .invoke(2, "k3", &target, &invocation("w-sub"), &values())
            .unwrap();
        assert_eq!(again.depth(), 2);
        assert_eq!(buried(&again).workflow_id(), "w-sub");
    }

    #[test]
    fn encode_parse_roundtrip_preserves_stack() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let encoded = pushed.encode().unwrap();
        assert_eq!(SubflowStack::parse(&encoded).unwrap(), pushed);
        let (done, _) = pushed.complete(1, "k2", &target, &outputs()).unwrap();
        assert_eq!(SubflowStack::parse(&done.encode().unwrap()).unwrap(), done);
        assert_eq!(
            SubflowStack::parse(&root().encode().unwrap()).unwrap(),
            root()
        );
    }

    #[test]
    fn parse_rejects_forged_corrupt_stacks() {
        let base = root();
        let forged = |frames: Vec<Frame>| SubflowStack {
            version: SCHEMA_VERSION,
            tenant_id: "tenant-1".to_owned(),
            frames,
            revision: 3,
            last_key: None,
            last_operation: None,
            last_outputs: None,
            last_frame: None,
        };
        let recursive = forged(vec![
            frame("w-root", "tenant-1", Privilege::Administrator, None),
            frame("w-root", "tenant-1", Privilege::Viewer, Some("node-1")),
        ]);
        assert_eq!(code(recursive.resume()), "GRAPH_SUBFLOW_STATE_INVALID");
        let foreign = forged(vec![
            frame("w-root", "tenant-1", Privilege::Administrator, None),
            frame("w-a", "tenant-2", Privilege::Viewer, Some("node-1")),
        ]);
        assert_eq!(code(foreign.resume()), "GRAPH_SUBFLOW_STATE_INVALID");
        let elevated = forged(vec![
            frame("w-root", "tenant-1", Privilege::Viewer, None),
            frame("w-a", "tenant-1", Privilege::Administrator, Some("node-1")),
        ]);
        assert_eq!(code(elevated.resume()), "GRAPH_SUBFLOW_STATE_INVALID");
        let root_with_caller = forged(vec![frame(
            "w-root",
            "tenant-1",
            Privilege::Viewer,
            Some("node-1"),
        )]);
        assert_eq!(
            code(root_with_caller.resume()),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut over_deep_frames: Vec<Frame> = (0..=MAX_FRAMES)
            .map(|i| {
                frame(
                    &format!("w-{i}"),
                    "tenant-1",
                    Privilege::Viewer,
                    if i == 0 { None } else { Some("node-1") },
                )
            })
            .collect();
        over_deep_frames[0].caller_node = None;
        assert_eq!(
            code(forged(over_deep_frames).resume()),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let encoded = base.encode().unwrap();
        let polluted = format!("{{\"surprise\":true,{}", encoded.trim_start_matches('{'));
        assert_eq!(
            code(SubflowStack::parse(&polluted)),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        assert_eq!(
            code(SubflowStack::parse("not json")),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
    }

    #[test]
    fn complete_replay_rejects_substituted_contract_after_pop() {
        let make = |workflow_id: &str, version: u32, digest: &str, tenant_id: &str| {
            SubflowContract::new(
                workflow_id,
                version,
                digest,
                tenant_id,
                Privilege::Operator,
                vec![
                    port("title", ValueKind::Text, true),
                    port("count", ValueKind::Integer, true),
                ],
                vec![
                    port("result", ValueKind::Text, true),
                    port("done", ValueKind::Boolean, true),
                    port("extra", ValueKind::Text, false),
                ],
            )
            .unwrap()
        };
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let mut provided = outputs();
        provided.insert("extra".to_owned(), json!("unbound"));
        let (done, mapped) = pushed.complete(1, "k2", &target, &provided).unwrap();
        let popped = done.last_frame().unwrap();
        assert_eq!(popped.workflow_id(), "w-sub");
        assert_eq!(popped.version(), 3);
        assert_eq!(popped.digest(), dig('a'));
        assert_eq!(popped.tenant_id(), "tenant-1");
        assert_eq!(
            popped.output_bindings(),
            invocation("w-sub").output_bindings.as_slice()
        );
        assert_eq!(
            done.complete(1, "k2", &target, &provided).unwrap(),
            (done.clone(), mapped.clone())
        );
        assert_eq!(
            code_pair(done.complete(
                1,
                "k2",
                &make("w-other", 3, &dig('a'), "tenant-1"),
                &provided
            )),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            code_pair(done.complete(1, "k2", &make("w-sub", 4, &dig('a'), "tenant-1"), &provided)),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            code_pair(done.complete(1, "k2", &make("w-sub", 3, &dig('b'), "tenant-1"), &provided)),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        assert_eq!(
            code_pair(done.complete(1, "k2", &make("w-sub", 3, &dig('a'), "tenant-2"), &provided)),
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
        let mut changed = provided.clone();
        changed.insert("result".to_owned(), json!("changed"));
        assert_eq!(
            code_pair(done.complete(1, "k2", &target, &changed)),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut swapped = provided.clone();
        swapped.insert("result".to_owned(), json!("unbound"));
        swapped.insert("extra".to_owned(), json!("ok"));
        assert_eq!(
            code_pair(done.complete(1, "k2", &target, &swapped)),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
    }

    #[test]
    fn popped_snapshot_survives_wire_and_legacy_stacks_fail_closed_on_replay() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let mut provided = outputs();
        provided.insert("extra".to_owned(), json!("unbound"));
        let (done, mapped) = pushed.complete(1, "k2", &target, &provided).unwrap();
        let encoded = done.encode().unwrap();
        let value: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        assert!(value.get("lastFrame").is_some());
        let root_value: serde_json::Value =
            serde_json::from_str(&root().encode().unwrap()).unwrap();
        assert!(root_value.get("lastFrame").is_none());
        assert_eq!(SubflowStack::parse(&encoded).unwrap(), done);
        let mut legacy_value = value.clone();
        legacy_value.as_object_mut().unwrap().remove("lastFrame");
        let legacy = SubflowStack::parse(&legacy_value.to_string()).unwrap();
        assert_eq!(legacy.last_frame(), None);
        assert_eq!(legacy.last_outputs(), Some(&mapped));
        assert_eq!(legacy.depth(), 1);
        assert_eq!(legacy.revision(), done.revision());
        assert_eq!(legacy.resume().unwrap(), legacy);
        assert_eq!(
            code_pair(legacy.complete(1, "k2", &target, &provided)),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let again = legacy
            .invoke(2, "k3", &target, &invocation("w-sub"), &values())
            .unwrap();
        assert_eq!(again.depth(), 2);
        assert_eq!(again.last_frame(), None);
        let mut bad_digest = value.clone();
        bad_digest["lastFrame"]["digest"] = json!("not-a-digest");
        assert_eq!(
            code(SubflowStack::parse(&bad_digest.to_string())),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut bad_version = value.clone();
        bad_version["lastFrame"]["version"] = json!(0);
        assert_eq!(
            code(SubflowStack::parse(&bad_version.to_string())),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut bad_tenant = value.clone();
        bad_tenant["lastFrame"]["tenantId"] = json!("tenant-2");
        assert_eq!(
            code(SubflowStack::parse(&bad_tenant.to_string())),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut live = value.clone();
        live["lastFrame"]["workflowId"] = json!("w-root");
        assert_eq!(
            code(SubflowStack::parse(&live.to_string())),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut invoked_value: serde_json::Value =
            serde_json::from_str(&pushed.encode().unwrap()).unwrap();
        invoked_value["lastFrame"] = value["lastFrame"].clone();
        assert_eq!(
            code(SubflowStack::parse(&invoked_value.to_string())),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
    }

    #[test]
    fn resume_rejects_unsupported_version_and_overflow_is_reported() {
        let mut stale = root();
        stale.version = SCHEMA_VERSION + 1;
        assert_eq!(code(stale.resume()), "GRAPH_VERSION_UNSUPPORTED");
        let target = plain_contract("w-a");
        let mut maxed = root();
        maxed.revision = u64::MAX;
        assert_eq!(
            code(maxed.invoke(
                u64::MAX,
                "k1",
                &target,
                &plain_invocation("w-a"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_OVERFLOW"
        );
    }

    #[test]
    fn invoke_replay_rejects_substituted_identity() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        assert_eq!(
            pushed
                .invoke(0, "k1", &target, &invocation("w-sub"), &values())
                .unwrap(),
            pushed
        );
        let drifted = SubflowContract::new(
            "w-sub",
            4,
            &dig('a'),
            "tenant-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        let mut drifted_invocation = invocation("w-sub");
        drifted_invocation.version = 4;
        assert_eq!(
            code(pushed.invoke(0, "k1", &drifted, &drifted_invocation, &values())),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let mut wrong_pin = invocation("w-sub");
        wrong_pin.digest = dig('b');
        assert_eq!(
            code(pushed.invoke(0, "k1", &target, &wrong_pin, &values())),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let foreign = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "tenant-2",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        let mut foreign_invocation = invocation("w-sub");
        foreign_invocation.tenant_id = "tenant-2".to_owned();
        assert_eq!(
            code(pushed.invoke(0, "k1", &foreign, &foreign_invocation, &values())),
            "GRAPH_SUBFLOW_TENANT_MISMATCH"
        );
        let mut elevated = invocation("w-sub");
        elevated.privilege = Privilege::Administrator;
        assert_eq!(
            code(pushed.invoke(0, "k1", &target, &elevated, &values())),
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
        let mut changed = values();
        changed.insert("count".to_owned(), json!(3));
        assert_eq!(
            code(pushed.invoke(0, "k1", &target, &invocation("w-sub"), &changed)),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let mut moved = invocation("w-sub");
        moved.caller_node = "node-2".to_owned();
        assert_eq!(
            code(pushed.invoke(0, "k1", &target, &moved, &values())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let mut rebound = invocation("w-sub");
        rebound.output_bindings[0].to = "other".to_owned();
        assert_eq!(
            code(pushed.invoke(0, "k1", &target, &rebound, &values())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let mut lowered = invocation("w-sub");
        lowered.privilege = Privilege::Viewer;
        assert_eq!(
            code(pushed.invoke(0, "k1", &target, &lowered, &values())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
    }

    #[test]
    fn debug_redacts_stack_values_and_keys() {
        const INPUT: &str = "sentinel-input-value-7f3a9c1e";
        const OUTPUT: &str = "sentinel-output-value-8b4d2f6a";
        const INPUT_KEY: &str = "SENTINEL-KEY-INPUT-001";
        const OUTPUT_KEY: &str = "SENTINEL-KEY-OUTPUT-002";
        let target = contract("w-sub", Privilege::Operator);
        let input_values = BTreeMap::from([
            ("title".to_owned(), json!(INPUT)),
            ("count".to_owned(), json!(987654321)),
        ]);
        let pushed = root()
            .invoke(0, INPUT_KEY, &target, &invocation("w-sub"), &input_values)
            .unwrap();
        let pushed_debug = format!("{:?}", pushed);
        let frame_debug = format!("{:?}", buried(&pushed));
        for text in [&pushed_debug, &frame_debug] {
            assert!(!text.contains(INPUT));
            assert!(!text.contains("987654321"));
            assert!(!text.contains(INPUT_KEY));
            assert!(!text.contains(&dig('a')));
            assert!(text.contains("<redacted>"));
        }
        let encoded = pushed.encode().unwrap();
        assert!(encoded.contains(INPUT));
        assert_eq!(SubflowStack::parse(&encoded).unwrap(), pushed);
        let output_values = BTreeMap::from([
            ("result".to_owned(), json!(OUTPUT)),
            ("done".to_owned(), json!(true)),
        ]);
        let (done, mapped) = pushed
            .complete(1, OUTPUT_KEY, &target, &output_values)
            .unwrap();
        assert_eq!(mapped.get("outcome"), Some(&json!(OUTPUT)));
        assert_eq!(mapped.get("finished"), Some(&json!(true)));
        let done_debug = format!("{:?}", done);
        assert!(!done_debug.contains(OUTPUT));
        assert!(!done_debug.contains("true"));
        assert!(!done_debug.contains(OUTPUT_KEY));
        assert!(!done_debug.contains(INPUT));
        assert!(!done_debug.contains(INPUT_KEY));
        assert!(!done_debug.contains(&dig('a')));
        assert!(done_debug.contains("<redacted>"));
        let done_encoded = done.encode().unwrap();
        assert!(done_encoded.contains(OUTPUT));
        assert!(done_encoded.contains("\"finished\":true"));
        assert_eq!(SubflowStack::parse(&done_encoded).unwrap(), done);
        assert_eq!(
            buried(&pushed).inputs().get("title"),
            Some(&json!(INPUT))
        );
        assert_eq!(
            buried(&pushed).inputs().get("count"),
            Some(&json!(987654321))
        );
    }

    #[test]
    fn complete_rejects_output_privilege_and_kind_widening() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let lowered = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "tenant-1",
            Privilege::Viewer,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
                port("extra", ValueKind::Text, false),
            ],
        )
        .unwrap();
        assert_eq!(
            code_pair(pushed.complete(1, "k2", &lowered, &outputs())),
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
        let widened = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "tenant-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Json, true),
                port("done", ValueKind::Boolean, true),
                port("extra", ValueKind::Text, false),
            ],
        )
        .unwrap();
        let mut nested = outputs();
        nested.insert("result".to_owned(), json!({"k": 1}));
        assert_eq!(
            code_pair(pushed.complete(1, "k2", &widened, &nested)),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let (done, mapped) = pushed.complete(1, "k2", &target, &outputs()).unwrap();
        assert_eq!(done.last_frame().unwrap().privilege(), Some(Privilege::Operator));
        assert_eq!(
            done.last_frame().unwrap().output_kinds(),
            &BTreeMap::from([
                ("done".to_owned(), ValueKind::Boolean),
                ("result".to_owned(), ValueKind::Text),
            ])
        );
        assert_eq!(
            done.complete(1, "k2", &target, &outputs()).unwrap(),
            (done.clone(), mapped.clone())
        );
        assert_eq!(
            code_pair(done.complete(1, "k2", &lowered, &outputs())),
            "GRAPH_SUBFLOW_PRIVILEGE_INCREASE"
        );
        assert_eq!(
            code_pair(done.complete(1, "k2", &widened, &outputs())),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut stripped_value =
            serde_json::from_str::<serde_json::Value>(&pushed.encode().unwrap()).unwrap();
        stripped_value
            .as_object_mut()
            .unwrap()
            .get_mut("frames")
            .unwrap()
            .as_array_mut()
            .unwrap()[1]
            .as_object_mut()
            .unwrap()
            .remove("outputKinds");
        let unpinned = SubflowStack::parse(&stripped_value.to_string()).unwrap();
        assert_eq!(
            code_pair(unpinned.complete(1, "k2", &widened, &outputs())),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        assert_eq!(
            code_pair(unpinned.complete(1, "k2", &target, &outputs())),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut stripped_done =
            serde_json::from_str::<serde_json::Value>(&done.encode().unwrap()).unwrap();
        stripped_done
            .as_object_mut()
            .unwrap()
            .get_mut("lastFrame")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("outputKinds");
        let unpinned_done = SubflowStack::parse(&stripped_done.to_string()).unwrap();
        assert_eq!(
            code_pair(unpinned_done.complete(1, "k2", &target, &outputs())),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
    }

    #[test]
    fn invoke_after_terminal_rejects_different_invocation_or_binding_type() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let (done, _) = pushed.complete(1, "k2", &target, &outputs()).unwrap();
        let mut rebound = invocation("w-sub");
        rebound.output_bindings[0].to = "other".to_owned();
        assert_eq!(
            code(done.invoke(2, "k3", &target, &rebound, &values())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let mut lowered = invocation("w-sub");
        lowered.privilege = Privilege::Viewer;
        assert_eq!(
            code(done.invoke(2, "k3", &target, &lowered, &values())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        let widened = SubflowContract::new(
            "w-sub",
            3,
            &dig('a'),
            "tenant-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
            ],
            vec![
                port("result", ValueKind::Json, true),
                port("done", ValueKind::Boolean, true),
            ],
        )
        .unwrap();
        assert_eq!(
            code(done.invoke(2, "k3", &widened, &invocation("w-sub"), &values())),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
        let mut stripped =
            serde_json::from_str::<serde_json::Value>(&done.encode().unwrap()).unwrap();
        stripped["lastFrame"]
            .as_object_mut()
            .unwrap()
            .remove("privilege");
        let unpinned = SubflowStack::parse(&stripped.to_string()).unwrap();
        assert_eq!(
            code(unpinned.invoke(2, "k3", &target, &invocation("w-sub"), &values())),
            "GRAPH_SUBFLOW_REVISION_CONFLICT"
        );
        assert_eq!(
            done.invoke(2, "k3", &target, &invocation("w-sub"), &values())
                .unwrap()
                .depth(),
            2
        );
        let mut sibling = plain_invocation("w-b");
        sibling.privilege = Privilege::Viewer;
        assert_eq!(
            done.invoke(
                2,
                "k3",
                &plain_contract("w-b"),
                &sibling,
                &BTreeMap::new()
            )
            .unwrap()
            .depth(),
            2
        );
    }

    #[test]
    fn invoke_after_terminal_allows_different_child_revision_on_sibling_branch() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let (done, _) = pushed.complete(1, "k2", &target, &outputs()).unwrap();
        let shifted_contract = SubflowContract::new(
            "w-sub",
            4,
            &dig('a'),
            "tenant-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
                port("note", ValueKind::Text, false),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
                port("extra", ValueKind::Text, false),
            ],
        )
        .unwrap();
        let mut shifted = invocation("w-sub");
        shifted.version = 4;
        let sibling = done
            .invoke(2, "k3", &shifted_contract, &shifted, &values())
            .unwrap();
        assert_eq!(sibling.depth(), 2);
        assert_eq!(buried(&sibling).version(), 4);
        assert_eq!(
            code(sibling.invoke(3, "k4", &target, &invocation("w-sub"), &values())),
            "GRAPH_SUBFLOW_RECURSIVE"
        );
        let redigested_contract = SubflowContract::new(
            "w-sub",
            3,
            &dig('b'),
            "tenant-1",
            Privilege::Operator,
            vec![
                port("title", ValueKind::Text, true),
                port("count", ValueKind::Integer, true),
                port("note", ValueKind::Text, false),
            ],
            vec![
                port("result", ValueKind::Text, true),
                port("done", ValueKind::Boolean, true),
                port("extra", ValueKind::Text, false),
            ],
        )
        .unwrap();
        let mut redigested = invocation("w-sub");
        redigested.digest = dig('b');
        let redigested_sibling = done
            .invoke(2, "k3", &redigested_contract, &redigested, &values())
            .unwrap();
        assert_eq!(redigested_sibling.depth(), 2);
        assert_eq!(buried(&redigested_sibling).digest(), dig('b'));
        assert_eq!(
            done.invoke(2, "k3", &target, &invocation("w-sub"), &values())
                .unwrap()
                .depth(),
            2
        );
    }

    #[test]
    fn invoke_replay_rejects_widened_output_kind() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let mut widened =
            serde_json::from_str::<serde_json::Value>(&pushed.encode().unwrap()).unwrap();
        widened["frames"][1]["outputKinds"]["result"] = json!("json");
        let forged = SubflowStack::parse(&widened.to_string()).unwrap();
        assert_eq!(
            code(forged.invoke(0, "k1", &target, &invocation("w-sub"), &values())),
            "GRAPH_SUBFLOW_OUTPUT_INVALID"
        );
    }

    #[test]
    fn transferred_stack_completes_child_once() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let transferred = SubflowStack::parse(&pushed.encode().unwrap()).unwrap();
        assert_eq!(transferred, pushed);
        assert_eq!(transferred.revision(), 1);
        assert_eq!(
            code_pair(transferred.complete(
                1,
                "k-other",
                &plain_contract("w-other"),
                &outputs()
            )),
            "GRAPH_SUBFLOW_PIN_MISMATCH"
        );
        let (done, mapped) = transferred
            .complete(1, "k2", &target, &outputs())
            .unwrap();
        assert_eq!(done.depth(), 1);
        assert_eq!(done.revision(), 2);
        assert_eq!(
            done.complete(1, "k2", &target, &outputs()).unwrap(),
            (done.clone(), mapped.clone())
        );
        assert_eq!(
            code_pair(done.complete(
                2,
                "k3",
                &plain_contract("w-other"),
                &BTreeMap::new()
            )),
            "GRAPH_SUBFLOW_NO_CALLER"
        );
        assert_eq!(
            code_pair(done.complete(2, "k3", &target, &outputs())),
            "GRAPH_SUBFLOW_NO_CALLER"
        );
    }

    #[test]
    fn parse_rejects_popped_frame_privilege_above_caller() {
        let target = contract("w-sub", Privilege::Operator);
        let pushed = root()
            .invoke(0, "k1", &target, &invocation("w-sub"), &values())
            .unwrap();
        let (done, _) = pushed.complete(1, "k2", &target, &outputs()).unwrap();
        let mut lowered_caller =
            serde_json::from_str::<serde_json::Value>(&done.encode().unwrap()).unwrap();
        lowered_caller["frames"][0]["privilege"] = json!("viewer");
        assert_eq!(
            code(SubflowStack::parse(&lowered_caller.to_string())),
            "GRAPH_SUBFLOW_STATE_INVALID"
        );
        let mut lowered_popped =
            serde_json::from_str::<serde_json::Value>(&done.encode().unwrap()).unwrap();
        lowered_popped["lastFrame"]["privilege"] = json!("viewer");
        assert_eq!(
            SubflowStack::parse(&lowered_popped.to_string())
                .unwrap()
                .resume()
                .unwrap()
                .last_frame()
                .unwrap()
                .privilege(),
            Some(Privilege::Viewer)
        );
    }
}
