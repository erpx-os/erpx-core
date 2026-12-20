//! Pure domain for the native Inventory command path.
//! A command is an owner-allow-listed statement `kind`, a full-parity positional
//! payload and a caller clock reading. No SQL and no IO live here.
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const MAX_VALUES: usize = 64;
pub const MAX_VALUE_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct NativeCommand {
    pub kind: String,
    pub values: Vec<Value>,
    pub now: i64,
}

impl NativeCommand {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let Some(kind) = raw.get("kind").and_then(Value::as_str) else {
            return Err(invalid());
        };
        if kind.is_empty()
            || kind.chars().count() > 120
            || !kind
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        {
            return Err(invalid());
        }
        let Some(values) = raw.get("values").and_then(Value::as_array) else {
            return Err(invalid());
        };
        if values.len() > MAX_VALUES {
            return Err(invalid());
        }
        for value in values {
            if serialized_len(value) > MAX_VALUE_BYTES {
                return Err(invalid());
            }
        }
        let now = match raw.get("now") {
            None | Some(Value::Null) => 0,
            Some(Value::Number(number)) => {
                number.as_i64().filter(|v| *v >= 0).ok_or_else(invalid)?
            }
            Some(_) => return Err(invalid()),
        };
        Ok(Self {
            kind: kind.to_owned(),
            values: values.clone(),
            now,
        })
    }

    pub fn plan<'a>(
        &'a self,
        statement: &'a crate::adapters::native_command_sql::NativeStatement,
    ) -> Result<CommandPlan<'a>, BusinessError> {
        if statement.kind != self.kind || self.values.len() != statement.bind_count {
            return Err(invalid());
        }
        Ok(CommandPlan {
            kind: statement.kind,
            sql: statement.sql,
            values: &self.values,
            now: self.now,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CommandPlan<'a> {
    pub kind: &'a str,
    pub sql: &'a str,
    pub values: &'a [Value],
    pub now: i64,
}

fn serialized_len(value: &Value) -> usize {
    match value {
        Value::String(text) => text.chars().count() + 2,
        Value::Null | Value::Bool(_) | Value::Number(_) => 32,
        other => other.to_string().chars().count(),
    }
}

const HDR_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const HDR_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const HDR_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const HDR_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const HDR_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const HDR_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const HDR_MODULES: HeaderName = HeaderName::from_static("x-erpx-context-modules");

pub fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "INVENTORY_ACTOR_INVALID",
        "Use a validated Inventory actor context.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVENTORY_ACTOR_FORBIDDEN",
        "The actor cannot perform this Inventory operation.",
    )
}

pub fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn unique<'a>(headers: &'a HeaderMap, name: HeaderName) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unauthenticated());
    }
    first
        .map(|value| value.to_str().map_err(|_| unauthenticated()))
        .transpose()
}

fn required<'a>(headers: &'a HeaderMap, name: HeaderName) -> Result<&'a str, BusinessError> {
    unique(headers, name)?
        .filter(|value| !value.is_empty())
        .ok_or_else(unauthenticated)
}

fn valid_actor_id(value: &str) -> bool {
    !value.is_empty()
        && value != "system"
        && value.chars().count() <= 200
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':' | b'+')
        })
}

fn list(header: &str) -> Vec<String> {
    header
        .split(',')
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

#[derive(Clone, Debug)]
pub struct ActorScope {
    pub user: String,
    pub company: String,
    pub branch: Option<String>,
    pub assignment: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}

impl ActorScope {
    pub fn from_headers(
        headers: &HeaderMap,
        branch_header: HeaderName,
    ) -> Result<Self, BusinessError> {
        let branch = match unique(headers, branch_header)? {
            None | Some("") | Some("-") => None,
            Some(value) => Some(value.to_owned()),
        };
        let revision: i64 = required(headers, HDR_REVISION)?
            .parse()
            .map_err(|_| unauthenticated())?;
        let assignment_version: i64 = required(headers, HDR_ASSIGNMENT_VERSION)?
            .parse()
            .map_err(|_| unauthenticated())?;
        let actor = Self {
            user: required(headers, HDR_USER)?.to_owned(),
            company: required(headers, HDR_COMPANY)?.to_owned(),
            branch,
            assignment: required(headers, HDR_ASSIGNMENT)?.to_owned(),
            revision,
            assignment_version,
            permissions: list(required(headers, HDR_PERMISSIONS)?),
            modules: list(required(headers, HDR_MODULES)?),
        };
        actor.validate()?;
        Ok(actor)
    }

    pub fn from_session(
        user: String,
        company: String,
        branch: Option<String>,
        assignment: String,
        revision: i64,
        assignment_version: i64,
        permissions: Vec<String>,
        modules: Vec<String>,
    ) -> Result<Self, BusinessError> {
        let actor = Self {
            user,
            company,
            branch,
            assignment,
            revision,
            assignment_version,
            permissions,
            modules,
        };
        actor.validate()?;
        Ok(actor)
    }

    pub fn from_headers_or_session(
        headers: &HeaderMap,
        branch_header: HeaderName,
        session: Option<ActorScope>,
    ) -> Result<Self, BusinessError> {
        if unique(headers, HDR_USER)?.is_some() {
            return Self::from_headers(headers, branch_header);
        }
        let Some(actor) = session else {
            return Err(unauthenticated());
        };
        actor.validate()?;
        let revision = unique(headers, HDR_REVISION)?;
        let assignment = unique(headers, HDR_ASSIGNMENT)?;
        let version = unique(headers, HDR_ASSIGNMENT_VERSION)?;
        let company = unique(headers, HDR_COMPANY)?;
        if revision.is_some() || assignment.is_some() || version.is_some() || company.is_some() {
            let number = |value: Option<&str>| -> Result<Option<i64>, BusinessError> {
                value
                    .map(|value| value.parse::<i64>().map_err(|_| changed()))
                    .transpose()
            };
            if number(revision)? != Some(actor.revision)
                || number(version)? != Some(actor.assignment_version)
                || assignment != Some(actor.assignment.as_str())
                || company != Some(actor.company.as_str())
            {
                return Err(changed());
            }
        }
        Ok(actor)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_actor_id(&self.user)
            || !valid_actor_id(&self.company)
            || !valid_actor_id(&self.assignment)
            || self.revision < 1
            || self.assignment_version < 1
            || self.branch.as_deref().is_some_and(|branch| !valid_actor_id(branch))
        {
            return Err(unauthenticated());
        }
        if self.permissions.is_empty() || !self.modules.iter().any(|module| module == "inventory")
        {
            return Err(forbidden());
        }
        Ok(())
    }

    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    pub fn require(&self, permission: &str) -> Result<(), BusinessError> {
        if self.has(permission) {
            Ok(())
        } else {
            Err(forbidden())
        }
    }

    pub fn check_company(&self, company: &str) -> Result<(), BusinessError> {
        if company == self.company {
            Ok(())
        } else {
            Err(forbidden())
        }
    }

    pub fn scope_branch(
        &self,
        requested: Option<&str>,
    ) -> Result<Option<String>, BusinessError> {
        if let Some(requested) = requested
            && !valid_actor_id(requested)
        {
            return Err(unauthenticated());
        }
        match (&self.branch, requested) {
            (Some(branch), None) => Ok(Some(branch.clone())),
            (Some(branch), Some(requested)) if branch == requested => Ok(Some(branch.clone())),
            (Some(_), Some(_)) => Err(forbidden()),
            (None, Some(requested)) => Ok(Some(requested.to_owned())),
            (None, None) => Ok(None),
        }
    }
}

pub fn fingerprint(kind: &str, values: &[Value]) -> String {
    let image = serde_json::to_string(&(kind, values)).unwrap_or_default();
    Sha256::digest(image.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "INVENTORY_NATIVE_COMMAND_INVALID",
        "Use one bounded native Inventory command.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_NATIVE_COMMAND_UNAVAILABLE",
        "The native Inventory service is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_bounded_command() {
        let c = NativeCommand::parse(
            &json!({"kind":"inventory_stmt_1","values":["a",2,null],"now":42}),
        )
        .unwrap();
        assert_eq!(c.values.len(), 3);
        assert_eq!(c.now, 42);
    }

    #[test]
    fn value_bounds_count_unicode_scalars() {
        let at_limit = "\u{00e9}".repeat(MAX_VALUE_BYTES - 2);
        let parsed = NativeCommand::parse(&json!({"kind":"inventory_stmt_1","values":[at_limit]})).unwrap();
        assert_eq!(parsed.values.len(), 1);
        let emoji_at_limit = "\u{1f600}".repeat(MAX_VALUE_BYTES - 2);
        assert!(NativeCommand::parse(&json!({"kind":"inventory_stmt_1","values":[emoji_at_limit]})).is_ok());
        let over_limit = "\u{00e9}".repeat(MAX_VALUE_BYTES - 1);
        assert!(NativeCommand::parse(&json!({"kind":"inventory_stmt_1","values":[over_limit]})).is_err());
    }

    #[test]
    fn rejects_bad_envelope() {
        assert!(NativeCommand::parse(&json!({"kind":"x"})).is_err());
        assert!(NativeCommand::parse(&json!({"kind":"bad kind","values":[1]})).is_err());
    }

    fn actor() -> ActorScope {
        ActorScope {
            user: "user-1".into(),
            company: "company-1".into(),
            branch: Some("branch-1".into()),
            assignment: "assignment-1".into(),
            revision: 2,
            assignment_version: 3,
            permissions: vec!["inventory.read".into(), "inventory.write".into()],
            modules: vec!["inventory".into()],
        }
    }

    #[test]
    fn actor_requires_real_user_assignment_permission_and_module() {
        assert!(actor().validate().is_ok());
        assert_eq!(
            ActorScope {
                user: "system".into(),
                ..actor()
            }
            .validate()
            .unwrap_err()
            .kind,
            FailureKind::Unauthenticated
        );
        assert_eq!(
            ActorScope {
                assignment: String::new(),
                ..actor()
            }
            .validate()
            .unwrap_err()
            .kind,
            FailureKind::Unauthenticated
        );
        assert_eq!(
            ActorScope {
                revision: 0,
                ..actor()
            }
            .validate()
            .unwrap_err()
            .kind,
            FailureKind::Unauthenticated
        );
        assert_eq!(
            ActorScope {
                permissions: vec![],
                ..actor()
            }
            .validate()
            .unwrap_err()
            .kind,
            FailureKind::Forbidden
        );
        assert_eq!(
            ActorScope {
                modules: vec!["crm".into()],
                ..actor()
            }
            .validate()
            .unwrap_err()
            .kind,
            FailureKind::Forbidden
        );
        assert!(actor().has("inventory.write"));
        assert!(actor().require("inventory.write").is_ok());
        assert_eq!(
            actor().require("finance.approve").unwrap_err().kind,
            FailureKind::Forbidden
        );
        assert!(actor().check_company("company-1").is_ok());
        assert!(actor().check_company("company-2").is_err());
    }

    #[test]
    fn session_actor_validates_like_header_actor() {
        let built = ActorScope::from_session(
            "user-1".into(),
            "company-1".into(),
            Some("branch-1".into()),
            "assignment-1".into(),
            2,
            3,
            vec!["inventory.read".into()],
            vec!["inventory".into(), "pos".into()],
        )
        .unwrap();
        assert_eq!(built.user, "user-1");
        assert_eq!(built.company, "company-1");
        assert_eq!(built.branch.as_deref(), Some("branch-1"));
        assert_eq!(built.assignment, "assignment-1");
        assert!(built.has("inventory.read"));
        assert_eq!(
            ActorScope::from_session(
                "system".into(),
                "company-1".into(),
                None,
                "assignment-1".into(),
                2,
                3,
                vec!["inventory.read".into()],
                vec!["inventory".into()],
            )
            .unwrap_err()
            .kind,
            FailureKind::Unauthenticated
        );
        assert_eq!(
            ActorScope::from_session(
                "user-1".into(),
                "company-1".into(),
                None,
                "assignment-1".into(),
                0,
                3,
                vec!["inventory.read".into()],
                vec!["inventory".into()],
            )
            .unwrap_err()
            .kind,
            FailureKind::Unauthenticated
        );
        assert_eq!(
            ActorScope::from_session(
                "user-1".into(),
                "company-1".into(),
                None,
                "assignment-1".into(),
                2,
                3,
                vec![],
                vec!["inventory".into()],
            )
            .unwrap_err()
            .kind,
            FailureKind::Forbidden
        );
        assert_eq!(
            ActorScope::from_session(
                "user-1".into(),
                "company-1".into(),
                None,
                "assignment-1".into(),
                2,
                3,
                vec!["pos.read".into()],
                vec!["pos".into()],
            )
            .unwrap_err()
            .kind,
            FailureKind::Forbidden
        );
        assert_eq!(
            ActorScope::from_session(
                "user-1".into(),
                "company-1".into(),
                None,
                "assignment-1".into(),
                2,
                3,
                vec!["inventory.read".into()],
                vec!["inventory".into()],
            )
            .unwrap()
            .require("inventory.write")
            .unwrap_err()
            .kind,
            FailureKind::Forbidden
        );
    }

    #[test]
    fn branch_scoped_actor_never_widens_to_company_wide() {
        assert_eq!(
            actor().scope_branch(None).unwrap(),
            Some("branch-1".to_owned())
        );
        assert_eq!(
            actor().scope_branch(Some("branch-1")).unwrap(),
            Some("branch-1".to_owned())
        );
        assert_eq!(
            actor().scope_branch(Some("branch-2")).unwrap_err().kind,
            FailureKind::Forbidden
        );
        let company = ActorScope {
            branch: None,
            ..actor()
        };
        assert_eq!(company.scope_branch(None).unwrap(), None);
        assert_eq!(
            company.scope_branch(Some("branch-9")).unwrap(),
            Some("branch-9".to_owned())
        );
    }

    fn header_map(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    fn stamped_headers() -> HeaderMap {
        header_map(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-permissions", "inventory.read"),
            ("x-erpx-context-modules", "inventory"),
        ])
    }

    #[test]
    fn headers_or_session_keeps_header_validation_when_stamped() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let built = ActorScope::from_headers_or_session(
            &stamped_headers(),
            branch.clone(),
            Some(actor()),
        )
        .unwrap();
        assert_eq!(built.user, "user-1");
        let mut missing_modules = stamped_headers();
        missing_modules.remove("x-erpx-context-modules");
        let error = ActorScope::from_headers_or_session(
            &missing_modules,
            branch.clone(),
            Some(actor()),
        )
        .unwrap_err();
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
        let mut duplicated = stamped_headers();
        duplicated.append(
            HeaderName::from_static("x-erpx-context-user"),
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "user-2",
            ),
        );
        let error =
            ActorScope::from_headers_or_session(&duplicated, branch, Some(actor())).unwrap_err();
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
    }

    #[test]
    fn headers_or_session_derives_actor_from_session_without_owner_headers() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let built =
            ActorScope::from_headers_or_session(&HeaderMap::new(), branch.clone(), Some(actor()))
                .unwrap();
        assert_eq!(built.assignment, "assignment-1");
        assert_eq!(built.revision, 2);
        let cas_headers = header_map(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let built =
            ActorScope::from_headers_or_session(&cas_headers, branch.clone(), Some(actor()))
                .unwrap();
        assert_eq!(built.company, "company-1");
        let stale = header_map(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "99"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let error =
            ActorScope::from_headers_or_session(&stale, branch.clone(), Some(actor()))
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let partial = header_map(&[("x-erpx-context-revision", "2")]);
        let error =
            ActorScope::from_headers_or_session(&partial, branch, Some(actor())).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn headers_or_session_without_session_stays_unauthenticated() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let error =
            ActorScope::from_headers_or_session(&HeaderMap::new(), branch, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
    }

    #[test]
    fn fingerprint_binds_kind_and_values() {
        let base = fingerprint("inventory_stmt_1", &[json!("a"), json!(1)]);
        assert_eq!(base.len(), 64);
        assert_eq!(base, fingerprint("inventory_stmt_1", &[json!("a"), json!(1)]));
        assert_ne!(base, fingerprint("inventory_stmt_1", &[json!("a"), json!(2)]));
        assert_ne!(base, fingerprint("inventory_stmt_2", &[json!("a"), json!(1)]));
        assert_ne!(base, "key-0001");
    }
}
