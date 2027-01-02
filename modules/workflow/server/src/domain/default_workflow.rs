use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const MAX_VERSION: i64 = 9_007_199_254_740_991;

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "DEFAULT_WORKFLOW_INVALID",
        "A nonempty product and workflow with a positive version are required.",
    )
}

fn absent() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DEFAULT_WORKFLOW_ABSENT",
        "No default workflow is published for this product.",
    )
}

fn ambiguous() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DEFAULT_WORKFLOW_AMBIGUOUS",
        "More than one default workflow is published for this product.",
    )
}

fn mismatch() -> BusinessError {
    BusinessError::invalid(
        "DEFAULT_WORKFLOW_PRODUCT_MISMATCH",
        "The current workflow selection belongs to a different product.",
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkflowDefault {
    pub product: String,
    pub workflow: String,
    pub version: i64,
}

impl WorkflowDefault {
    pub fn new(
        product: impl Into<String>,
        workflow: impl Into<String>,
        version: i64,
    ) -> Result<Self, BusinessError> {
        let value = Self {
            product: product.into(),
            workflow: workflow.into(),
            version,
        };
        value.validate()?;
        Ok(value)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if valid_id(&self.product)
            && valid_id(&self.workflow)
            && (1..=MAX_VERSION).contains(&self.version)
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Default,
    Published,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    pub product: String,
    pub workflow: String,
    pub version: i64,
    pub origin: Origin,
}

impl Selection {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if valid_id(&self.product)
            && valid_id(&self.workflow)
            && (1..=MAX_VERSION).contains(&self.version)
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Catalogue(Vec<WorkflowDefault>);

impl Catalogue {
    pub fn new(items: impl IntoIterator<Item = WorkflowDefault>) -> Result<Self, BusinessError> {
        let mut items: Vec<WorkflowDefault> = items.into_iter().collect();
        for item in &items {
            item.validate()?;
        }
        items.sort_by(|left, right| {
            left.product
                .cmp(&right.product)
                .then_with(|| left.workflow.cmp(&right.workflow))
                .then_with(|| left.version.cmp(&right.version))
        });
        items.dedup();
        Ok(Self(items))
    }

    pub fn default_for(&self, product: &str) -> Result<&WorkflowDefault, BusinessError> {
        if !valid_id(product) {
            return Err(invalid());
        }
        let mut found: Option<&WorkflowDefault> = None;
        for item in self.0.iter().filter(|item| item.product == product) {
            match found {
                None => found = Some(item),
                Some(current) if current == item => {}
                Some(_) => return Err(ambiguous()),
            }
        }
        found.ok_or_else(absent)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Plan {
    Install(WorkflowDefault),
    Keep(Selection),
    Current(Selection),
}

pub fn plan(
    product: &str,
    catalogue: &Catalogue,
    current: Option<&Selection>,
) -> Result<Plan, BusinessError> {
    if !valid_id(product) {
        return Err(invalid());
    }
    if let Some(selection) = current {
        selection.validate()?;
        if selection.product != product {
            return Err(mismatch());
        }
        return Ok(match selection.origin {
            Origin::Published => Plan::Keep(selection.clone()),
            Origin::Default => {
                let supported = catalogue.default_for(product)?;
                if selection.workflow != supported.workflow
                    || selection.version != supported.version
                {
                    return Ok(Plan::Install(supported.clone()));
                }
                Plan::Current(selection.clone())
            }
        });
    }
    Ok(Plan::Install(catalogue.default_for(product)?.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default(product: &str, workflow: &str, version: i64) -> WorkflowDefault {
        WorkflowDefault::new(product, workflow, version).unwrap()
    }

    fn selection(product: &str, workflow: &str, version: i64, origin: Origin) -> Selection {
        Selection {
            product: product.to_owned(),
            workflow: workflow.to_owned(),
            version,
            origin,
        }
    }

    #[test]
    fn installs_catalogue_default_when_absent() {
        let catalogue = Catalogue::new([default("finance", "approve", 3)]).unwrap();
        assert_eq!(
            plan("finance", &catalogue, None).unwrap(),
            Plan::Install(default("finance", "approve", 3))
        );
    }

    #[test]
    fn fails_closed_when_no_default_for_product() {
        let catalogue = Catalogue::new([default("people", "review", 1)]).unwrap();
        let error = plan("finance", &catalogue, None).unwrap_err();
        assert_eq!(error.code, "DEFAULT_WORKFLOW_ABSENT");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let empty = Catalogue::default();
        assert_eq!(
            plan("finance", &empty, None).unwrap_err().code,
            "DEFAULT_WORKFLOW_ABSENT"
        );
    }

    #[test]
    fn preserves_published_customization() {
        let catalogue = Catalogue::new([default("finance", "approve", 9)]).unwrap();
        let current = selection("finance", "custom", 2, Origin::Published);
        assert_eq!(
            plan("finance", &catalogue, Some(&current)).unwrap(),
            Plan::Keep(current)
        );
    }

    #[test]
    fn keeps_existing_default_supported_by_catalogue() {
        let catalogue = Catalogue::new([default("finance", "approve", 3)]).unwrap();
        let current = selection("finance", "approve", 3, Origin::Default);
        assert_eq!(
            plan("finance", &catalogue, Some(&current)).unwrap(),
            Plan::Current(current)
        );
    }

    #[test]
    fn rejects_default_without_catalogue_default() {
        let current = selection("finance", "approve", 3, Origin::Default);
        let error = plan("finance", &Catalogue::default(), Some(&current)).unwrap_err();
        assert_eq!(error.code, "DEFAULT_WORKFLOW_ABSENT");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn falls_back_to_catalogue_default_when_current_default_retired() {
        let catalogue = Catalogue::new([default("finance", "approve", 3)]).unwrap();
        for current in [
            selection("finance", "legacy", 3, Origin::Default),
            selection("finance", "approve", 2, Origin::Default),
            selection("finance", "custom", 9, Origin::Default),
        ] {
            assert_eq!(
                plan("finance", &catalogue, Some(&current)).unwrap(),
                Plan::Install(default("finance", "approve", 3))
            );
        }
    }

    #[test]
    fn retired_default_version_falls_back_to_published_version() {
        let catalogue = Catalogue::new([default("finance", "approve", 3)]).unwrap();
        let current = selection("finance", "approve", 2, Origin::Default);
        assert_eq!(
            plan("finance", &catalogue, Some(&current)).unwrap(),
            Plan::Install(default("finance", "approve", 3))
        );
    }

    #[test]
    fn rejects_default_with_ambiguous_catalogue() {
        let catalogue =
            Catalogue::new([default("finance", "a", 1), default("finance", "b", 1)]).unwrap();
        let current = selection("finance", "a", 1, Origin::Default);
        let error = plan("finance", &catalogue, Some(&current)).unwrap_err();
        assert_eq!(error.code, "DEFAULT_WORKFLOW_AMBIGUOUS");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn rejects_wrong_product_selection() {
        let current = selection("people", "review", 1, Origin::Published);
        let error = plan("finance", &Catalogue::default(), Some(&current)).unwrap_err();
        assert_eq!(error.code, "DEFAULT_WORKFLOW_PRODUCT_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn rejects_ambiguous_catalogue_defaults() {
        let catalogue =
            Catalogue::new([default("finance", "a", 1), default("finance", "b", 1)]).unwrap();
        let error = plan("finance", &catalogue, None).unwrap_err();
        assert_eq!(error.code, "DEFAULT_WORKFLOW_AMBIGUOUS");
        assert_eq!(error.kind, FailureKind::Conflict);
        let same =
            Catalogue::new([default("finance", "a", 1), default("finance", "a", 1)]).unwrap();
        assert_eq!(same.default_for("finance").unwrap().version, 1);
    }

    #[test]
    fn rejects_invalid_refs() {
        assert_eq!(
            WorkflowDefault::new("", "approve", 1).unwrap_err().code,
            "DEFAULT_WORKFLOW_INVALID"
        );
        assert_eq!(
            WorkflowDefault::new("finance", "approve", 0)
                .unwrap_err()
                .code,
            "DEFAULT_WORKFLOW_INVALID"
        );
        assert_eq!(
            plan("", &Catalogue::default(), None).unwrap_err().code,
            "DEFAULT_WORKFLOW_INVALID"
        );
        let current = selection("finance", "custom", 0, Origin::Published);
        assert_eq!(
            plan("finance", &Catalogue::default(), Some(&current))
                .unwrap_err()
                .code,
            "DEFAULT_WORKFLOW_INVALID"
        );
    }

    #[test]
    fn rejects_whitespace_refs() {
        for (product, workflow) in [
            ("fin ance", "approve"),
            (" finance", "approve"),
            ("finance", " approve"),
            ("finance", "approve "),
            ("finance", "ap prove"),
        ] {
            assert_eq!(
                WorkflowDefault::new(product, workflow, 1)
                    .unwrap_err()
                    .code,
                "DEFAULT_WORKFLOW_INVALID",
                "{product:?} {workflow:?}"
            );
        }
        assert_eq!(
            plan("fin ance", &Catalogue::default(), None)
                .unwrap_err()
                .code,
            "DEFAULT_WORKFLOW_INVALID"
        );
        let current = selection("finance", " approve", 1, Origin::Published);
        assert_eq!(
            plan("finance", &Catalogue::default(), Some(&current))
                .unwrap_err()
                .code,
            "DEFAULT_WORKFLOW_INVALID"
        );
    }
}
