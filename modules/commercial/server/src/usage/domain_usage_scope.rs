use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const USAGE_READ_PERMISSION: &str = "billing.usage.read";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsageKind {
    Holding,
    Branch,
}

impl UsageKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "holding" => Some(Self::Holding),
            "branch" => Some(Self::Branch),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsageRole {
    HoldingOwner,
    OperationsManager,
}

impl UsageRole {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "holding_owner" => Some(Self::HoldingOwner),
            "operations_manager" => Some(Self::OperationsManager),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsageAssignment<'a> {
    pub id: &'a str,
    pub node_id: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsageGrant<'a> {
    pub holding_id: &'a str,
    pub holding_slug: &'a str,
    pub role: UsageRole,
    pub permissions: &'a [&'a str],
    pub assignment_kind: UsageKind,
    pub assignment_id: &'a str,
    pub assignments: &'a [UsageAssignment<'a>],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsageSelected<'a> {
    pub holding_slug: &'a str,
    pub kind: UsageKind,
    pub branch_id: Option<&'a str>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UsageScope {
    Holding {
        holding_id: String,
    },
    Branch {
        holding_id: String,
        branch_id: String,
    },
}

impl UsageScope {
    pub fn owner(&self) -> bool {
        matches!(self, Self::Holding { .. })
    }

    pub fn holding_id(&self) -> &str {
        match self {
            Self::Holding { holding_id } => holding_id,
            Self::Branch { holding_id, .. } => holding_id,
        }
    }

    pub fn branch_id(&self) -> Option<&str> {
        match self {
            Self::Holding { .. } => None,
            Self::Branch { branch_id, .. } => Some(branch_id),
        }
    }
}

pub fn authorize_usage_scope(
    grant: &UsageGrant<'_>,
    selected: &UsageSelected<'_>,
) -> Result<UsageScope, BusinessError> {
    if !grant.permissions.contains(&USAGE_READ_PERMISSION)
        || grant.holding_id.is_empty()
        || grant.holding_slug.is_empty()
        || grant.assignment_id.is_empty()
        || selected.holding_slug != grant.holding_slug
    {
        return Err(denied());
    }
    let mut matched = grant
        .assignments
        .iter()
        .filter(|assignment| assignment.id == grant.assignment_id);
    let assignment = matched.next().ok_or_else(denied)?;
    if matched.next().is_some() {
        return Err(denied());
    }
    match (grant.role, grant.assignment_kind, selected.kind) {
        (UsageRole::HoldingOwner, UsageKind::Holding, UsageKind::Holding)
            if selected.branch_id.is_none()
                && (assignment.node_id.is_none()
                    || assignment.node_id == Some(grant.holding_id)) =>
        {
            Ok(UsageScope::Holding {
                holding_id: grant.holding_id.to_owned(),
            })
        }
        (UsageRole::OperationsManager, UsageKind::Branch, UsageKind::Branch) => {
            let branch_id = selected
                .branch_id
                .filter(|branch_id| !branch_id.is_empty())
                .ok_or_else(denied)?;
            if assignment.node_id != Some(branch_id) {
                return Err(denied());
            }
            Ok(UsageScope::Branch {
                holding_id: grant.holding_id.to_owned(),
                branch_id: branch_id.to_owned(),
            })
        }
        _ => Err(denied()),
    }
}

fn denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FORBIDDEN",
        "Usage report permission required.",
    )
}
