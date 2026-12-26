use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

const COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const BRANCH_HEADERS: &[&str] = &[
    "x-erpx-workspace-branch",
    "x-erpx-context-branch",
    "x-erpx-context-branch-id",
];
const DEPARTMENT_HEADERS: &[&str] = &[
    "x-erpx-workspace-department",
    "x-erpx-context-department",
    "x-erpx-context-department-id",
];

#[derive(Clone, Debug)]
pub struct ActorContext {
    pub company_id: String,
    pub user_id: Option<String>,
    pub assignment_id: Option<String>,
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

fn required_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_ACTOR_CONTEXT_REQUIRED",
        "Use the validated current actor context.",
    )
}

fn scope_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_ACTOR_SCOPE_FORBIDDEN",
        "The requested scope is outside the current actor context.",
    )
}

fn valid(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.bytes().any(|b| b <= b' ' || b == 0x7f)
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(scope_forbidden());
    }
    match first {
        None => Ok(None),
        Some(value) => value
            .to_str()
            .map(str::to_owned)
            .map(Some)
            .map_err(|_| scope_forbidden()),
    }
}

fn node(headers: &HeaderMap, names: &[&'static str]) -> Result<Option<String>, BusinessError> {
    let mut found: Option<String> = None;
    for &name in names {
        if let Some(value) = unique(headers, HeaderName::from_static(name))? {
            if !valid(&value) {
                return Err(scope_forbidden());
            }
            match &found {
                None => found = Some(value),
                Some(existing) if *existing == value => {}
                Some(_) => return Err(scope_forbidden()),
            }
        }
    }
    Ok(found)
}

fn permissions(headers: &HeaderMap) -> Result<Vec<String>, BusinessError> {
    let Some(raw) = unique(headers, PERMISSIONS)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for part in raw.split(',') {
        let permission = part.trim();
        if permission.is_empty() || !valid(permission) {
            return Err(scope_forbidden());
        }
        out.push(permission.to_owned());
    }
    Ok(out)
}

impl ActorContext {
    pub fn required(headers: &HeaderMap, require_user: bool) -> Result<Self, BusinessError> {
        let company_id = unique(headers, COMPANY)?
            .filter(|value| valid(value))
            .ok_or_else(required_error)?;
        let user_id = unique(headers, USER)?;
        if require_user && user_id.is_none() {
            return Err(required_error());
        }
        for value in [&user_id] {
            if value.as_deref().is_some_and(|text| !valid(text)) {
                return Err(scope_forbidden());
            }
        }
        let assignment_id = unique(headers, ASSIGNMENT)?;
        if assignment_id.as_deref().is_some_and(|text| !valid(text)) {
            return Err(scope_forbidden());
        }
        let role = unique(headers, ROLE)?;
        if role.as_deref().is_some_and(|text| !valid(text)) {
            return Err(scope_forbidden());
        }
        Ok(Self {
            company_id,
            user_id,
            assignment_id,
            role,
            branch_id: node(headers, BRANCH_HEADERS)?,
            department_id: node(headers, DEPARTMENT_HEADERS)?,
            permissions: permissions(headers)?,
        })
    }

    pub fn optional(headers: &HeaderMap) -> Result<Option<Self>, BusinessError> {
        if unique(headers, COMPANY)?.is_none() {
            return Ok(None);
        }
        Ok(Some(Self::required(headers, false)?))
    }

    pub fn check_company(&self, body: Option<&str>) -> Result<(), BusinessError> {
        match body {
            None => Ok(()),
            Some(value) if value == self.company_id => Ok(()),
            Some(_) => Err(scope_forbidden()),
        }
    }

    pub fn effective_branch(&self, body: Option<&str>) -> Result<Option<String>, BusinessError> {
        self.effective(&self.branch_id, body)
    }

    pub fn effective_department(
        &self,
        body: Option<&str>,
    ) -> Result<Option<String>, BusinessError> {
        self.effective(&self.department_id, body)
    }

    pub fn identity_user(&self, body: Option<&str>) -> Result<Option<String>, BusinessError> {
        self.identity(&self.user_id, body)
    }

    pub fn identity_assignment(
        &self,
        body: Option<&str>,
    ) -> Result<Option<String>, BusinessError> {
        self.identity(&self.assignment_id, body)
    }

    pub fn identity_role(&self, body: Option<&str>) -> Result<Option<String>, BusinessError> {
        self.identity(&self.role, body)
    }

    fn identity(
        &self,
        actor: &Option<String>,
        body: Option<&str>,
    ) -> Result<Option<String>, BusinessError> {
        match (actor.as_deref(), body) {
            (Some(actor_value), Some(body_value)) if actor_value != body_value => {
                Err(scope_forbidden())
            }
            (Some(actor_value), _) => Ok(Some(actor_value.to_owned())),
            (None, Some(_)) => Err(scope_forbidden()),
            (None, None) => Ok(None),
        }
    }

    fn effective(
        &self,
        actor: &Option<String>,
        body: Option<&str>,
    ) -> Result<Option<String>, BusinessError> {
        match (actor.as_deref(), body) {
            (Some(actor_value), Some(body_value)) if actor_value != body_value => {
                Err(scope_forbidden())
            }
            (Some(actor_value), _) => Ok(Some(actor_value.to_owned())),
            (None, Some(body_value)) => Ok(Some(body_value.to_owned())),
            (None, None) => Ok(None),
        }
    }

    pub fn require_user(&self) -> Result<&str, BusinessError> {
        self.user_id
            .as_deref()
            .filter(|value| valid(value))
            .ok_or_else(required_error)
    }

    pub fn require_assignment(&self) -> Result<&str, BusinessError> {
        self.assignment_id
            .as_deref()
            .filter(|value| valid(value))
            .ok_or_else(required_error)
    }

    pub fn require_permission(&self, permission: &str) -> Result<(), BusinessError> {
        if self.permissions.iter().any(|value| value == permission) {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "MARKETING_PERMISSION_REQUIRED",
                "Your selected role does not grant this Marketing read.",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderValue, header};

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    #[test]
    fn required_actor_reads_company_user_branch_and_permissions() {
        let actor = ActorContext::required(
            &headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-user", "user-1"),
                ("x-erpx-context-assignment", "assignment-1"),
                ("x-erpx-workspace-branch", "branch-1"),
                ("x-erpx-context-permissions", "records.read, records.write"),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(actor.effective_branch(None).unwrap().as_deref(), Some("branch-1"));
        assert_eq!(actor.effective_branch(Some("branch-1")).unwrap().as_deref(), Some("branch-1"));
        assert_eq!(
            actor.effective_branch(Some("branch-2")).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        actor.require_permission("records.read").unwrap();
        assert_eq!(
            actor.require_permission("finance.read").unwrap_err().code,
            "MARKETING_PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn identity_rejects_body_values_without_headers() {
        let actor = ActorContext::required(
            &headers(&[("x-erpx-context-company", "company-1")]),
            false,
        )
        .unwrap();
        assert_eq!(
            actor.identity_user(Some("user-1")).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        assert_eq!(
            actor.identity_assignment(Some("assignment-1")).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        assert_eq!(
            actor.identity_role(Some("owner")).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        assert_eq!(actor.identity_user(None).unwrap(), None);
        let identified = ActorContext::required(
            &headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-user", "user-1"),
                ("x-erpx-context-assignment", "assignment-1"),
                ("x-erpx-context-role", "owner"),
            ]),
            true,
        )
        .unwrap();
        assert_eq!(
            identified.identity_user(Some("user-1")).unwrap().as_deref(),
            Some("user-1")
        );
        assert_eq!(
            identified.identity_user(Some("user-2")).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        assert_eq!(
            identified.identity_assignment(None).unwrap().as_deref(),
            Some("assignment-1")
        );
        assert_eq!(
            identified.identity_role(Some("owner")).unwrap().as_deref(),
            Some("owner")
        );
    }

    #[test]
    fn missing_company_and_user_fail_closed() {
        assert_eq!(
            ActorContext::required(&HeaderMap::new(), false).unwrap_err().code,
            "MARKETING_ACTOR_CONTEXT_REQUIRED"
        );
        assert_eq!(
            ActorContext::required(
                &headers(&[("x-erpx-context-company", "company-1")]),
                true,
            )
            .unwrap_err()
            .code,
            "MARKETING_ACTOR_CONTEXT_REQUIRED"
        );
        assert!(ActorContext::optional(&HeaderMap::new()).unwrap().is_none());
    }

    #[test]
    fn duplicate_and_conflicting_node_headers_fail_closed() {
        let mut map = headers(&[("x-erpx-context-company", "company-1")]);
        map.append(
            header::HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        assert!(ActorContext::required(&map, false).is_err());
        let conflict = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-workspace-branch", "branch-1"),
            ("x-erpx-context-branch", "branch-2"),
        ]);
        assert_eq!(
            ActorContext::required(&conflict, false).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
    }
}
