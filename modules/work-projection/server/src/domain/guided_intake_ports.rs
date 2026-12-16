//! Pure facts shared with the Operations guided-intake orchestration.
//!
//! Reproduces exactly the three retained derivation steps used by
//! `guided-intake.ts` and `work-capabilities.ts`: `workspaceBase(publicScope(actor))`,
//! `canonicalUiHref` for the five intake targets, and the `creation`-kind test
//! behind `getWorkCapabilities`. No SQL, HTTP, authority decision or browser
//! input reaches this module; the caller supplies the native actor selection
//! and the already-authorized capability facts.

/// The five targets in the order used by the retained Operations `labels`.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum GuidedIntakeTarget {
    Purchase,
    Expense,
    Leave,
    Task,
    Post,
}

impl GuidedIntakeTarget {
    pub const ALL: [Self; 5] = [
        Self::Purchase,
        Self::Expense,
        Self::Leave,
        Self::Task,
        Self::Post,
    ];

    /// Matches `IntakeIntent::as_str()` in the Operations owner.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Purchase => "purchase",
            Self::Expense => "expense",
            Self::Leave => "leave",
            Self::Task => "task",
            Self::Post => "post",
        }
    }

    /// The `getWorkCapabilities().creation[].kind` that gates the target.
    /// `post` is unconditional in the retained owner.
    pub const fn creation_kind(self) -> Option<&'static str> {
        match self {
            Self::Purchase => Some("purchase_request"),
            Self::Expense => Some("expense"),
            Self::Leave => Some("leave"),
            Self::Task => Some("task"),
            Self::Post => None,
        }
    }
}

/// The native, authorized workspace selection. Slugs come from the actor's
/// current scope, never from a browser-supplied `workspaceBase`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuidedIntakeWorkspaceScope<'a> {
    pub holding_slug: &'a str,
    pub branch_slug: Option<&'a str>,
    pub department_slug: Option<&'a str>,
}

/// Exactly the `creation` facts `guidedIntake.actions()` reads. `post` is kept
/// as a fact so one projection answers every target uniformly.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuidedIntakeCapabilities {
    pub purchase: bool,
    pub expense: bool,
    pub leave: bool,
    pub task: bool,
    pub post: bool,
}

impl GuidedIntakeCapabilities {
    /// Mirrors `new Map(caps.creation.map(item => [item.kind, item.href]))`
    /// followed by `capByKind.has(kind)`; `post` needs no creation kind.
    pub fn from_creation(creation: &[String]) -> Self {
        let has = |kind: &str| creation.iter().any(|item| item == kind);
        Self {
            purchase: has("purchase_request"),
            expense: has("expense"),
            leave: has("leave"),
            task: has("task"),
            post: true,
        }
    }

    pub const fn available(self, target: GuidedIntakeTarget) -> bool {
        match target {
            GuidedIntakeTarget::Purchase => self.purchase,
            GuidedIntakeTarget::Expense => self.expense,
            GuidedIntakeTarget::Leave => self.leave,
            GuidedIntakeTarget::Task => self.task,
            GuidedIntakeTarget::Post => self.post,
        }
    }

    pub fn available_targets(self) -> Vec<GuidedIntakeTarget> {
        GuidedIntakeTarget::ALL
            .into_iter()
            .filter(|target| self.available(*target))
            .collect()
    }

    /// Ids accepted by `validateProposal`, in retained `labels` order.
    pub fn available_ids(self) -> Vec<&'static str> {
        self.available_targets()
            .into_iter()
            .map(GuidedIntakeTarget::as_str)
            .collect()
    }
}

/// The exact canonical links for the five intake targets.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuidedIntakeHrefs {
    pub purchase: String,
    pub expense: String,
    pub leave: String,
    pub task: String,
    pub post: String,
}

impl GuidedIntakeHrefs {
    pub fn for_target(&self, target: GuidedIntakeTarget) -> &str {
        match target {
            GuidedIntakeTarget::Purchase => &self.purchase,
            GuidedIntakeTarget::Expense => &self.expense,
            GuidedIntakeTarget::Leave => &self.leave,
            GuidedIntakeTarget::Task => &self.task,
            GuidedIntakeTarget::Post => &self.post,
        }
    }
}

/// Mirror of `encodeURIComponent` (RFC 3986 unreserved set plus `!'()*`).
fn encode_uri_component(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

/// Mirrors `workspaceBase(publicScope(actor))` for the authorized Holding
/// scope, including per-slug `encodeURIComponent`.
pub fn guided_intake_workspace_base(scope: GuidedIntakeWorkspaceScope<'_>) -> String {
    let mut base = format!("/holdings/{}", encode_uri_component(scope.holding_slug));
    if let Some(branch) = scope.branch_slug {
        base.push_str("/branches/");
        base.push_str(&encode_uri_component(branch));
    }
    if let Some(department) = scope.department_slug {
        base.push_str("/departments/");
        base.push_str(&encode_uri_component(department));
    }
    base
}

/// The retained source path each target is derived from, followed by the
/// exact `canonicalUiHref` output suffix. The same suffixes are produced by
/// `selfServiceHref` (`purchase_request`, `leave`) and the `work?new=` links
/// in `work-capabilities.ts` (`expense`, `task`).
fn canonical_target_suffix(target: GuidedIntakeTarget) -> &'static str {
    match target {
        GuidedIntakeTarget::Purchase => "services/desk/new?kind=purchase",
        GuidedIntakeTarget::Expense => "finance/documents/expenses/new",
        GuidedIntakeTarget::Leave => "leave/new",
        GuidedIntakeTarget::Task => "projects-routines/tasks/new",
        GuidedIntakeTarget::Post => "home#compose",
    }
}

/// Exact equivalent of `canonicalUiHref(`${workspaceBase(publicScope(actor))}/${path}`)`
/// for the five guided-intake paths. The base is always the native selection.
pub fn guided_intake_hrefs(scope: GuidedIntakeWorkspaceScope<'_>) -> GuidedIntakeHrefs {
    let base = guided_intake_workspace_base(scope);
    let mut hrefs = GuidedIntakeHrefs {
        purchase: String::new(),
        expense: String::new(),
        leave: String::new(),
        task: String::new(),
        post: String::new(),
    };
    for target in GuidedIntakeTarget::ALL {
        let href = format!("{base}/{}", canonical_target_suffix(target));
        match target {
            GuidedIntakeTarget::Purchase => hrefs.purchase = href,
            GuidedIntakeTarget::Expense => hrefs.expense = href,
            GuidedIntakeTarget::Leave => hrefs.leave = href,
            GuidedIntakeTarget::Task => hrefs.task = href,
            GuidedIntakeTarget::Post => hrefs.post = href,
        }
    }
    hrefs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work_card_availability::WorkCapabilitiesFact;

    #[test]
    fn workspace_base_matches_the_retained_scope_variants() {
        assert_eq!(
            guided_intake_workspace_base(GuidedIntakeWorkspaceScope {
                holding_slug: "acme",
                branch_slug: None,
                department_slug: None,
            }),
            "/holdings/acme"
        );
        assert_eq!(
            guided_intake_workspace_base(GuidedIntakeWorkspaceScope {
                holding_slug: "acme",
                branch_slug: Some("bangkok"),
                department_slug: None,
            }),
            "/holdings/acme/branches/bangkok"
        );
        assert_eq!(
            guided_intake_workspace_base(GuidedIntakeWorkspaceScope {
                holding_slug: "acme",
                branch_slug: None,
                department_slug: Some("sales"),
            }),
            "/holdings/acme/departments/sales"
        );
        assert_eq!(
            guided_intake_workspace_base(GuidedIntakeWorkspaceScope {
                holding_slug: "acme",
                branch_slug: Some("bangkok"),
                department_slug: Some("sales"),
            }),
            "/holdings/acme/branches/bangkok/departments/sales"
        );
    }

    #[test]
    fn slugs_use_encode_uri_component_parity() {
        let scope = GuidedIntakeWorkspaceScope {
            holding_slug: "acme & sons/sales",
            branch_slug: Some("branch one/2"),
            department_slug: Some("dept & co"),
        };
        assert_eq!(
            guided_intake_workspace_base(scope),
            "/holdings/acme%20%26%20sons%2Fsales/branches/branch%20one%2F2/departments/dept%20%26%20co"
        );
        assert_eq!(
            encode_uri_component("sale's (HQ)!~* capillaries"),
            "sale's%20(HQ)!~*%20capillaries"
        );
        assert_eq!(
            encode_uri_component("สาขากรุงเทพ"),
            "%E0%B8%AA%E0%B8%B2%E0%B8%82%E0%B8%B2%E0%B8%81%E0%B8%A3%E0%B8%B8%E0%B8%87%E0%B9%80%E0%B8%97%E0%B8%9E"
        );
        assert_eq!(encode_uri_component("a+b?c=d%e"), "a%2Bb%3Fc%3Dd%25e");
    }

    #[test]
    fn hrefs_match_the_retained_ts_strings_across_scope_variants() {
        let cases = [
            (
                GuidedIntakeWorkspaceScope {
                    holding_slug: "acme",
                    branch_slug: None,
                    department_slug: None,
                },
                "/holdings/acme",
            ),
            (
                GuidedIntakeWorkspaceScope {
                    holding_slug: "acme",
                    branch_slug: Some("bangkok"),
                    department_slug: None,
                },
                "/holdings/acme/branches/bangkok",
            ),
            (
                GuidedIntakeWorkspaceScope {
                    holding_slug: "acme",
                    branch_slug: None,
                    department_slug: Some("sales"),
                },
                "/holdings/acme/departments/sales",
            ),
            (
                GuidedIntakeWorkspaceScope {
                    holding_slug: "acme",
                    branch_slug: Some("bangkok"),
                    department_slug: Some("sales"),
                },
                "/holdings/acme/branches/bangkok/departments/sales",
            ),
        ];
        for (scope, base) in cases {
            let hrefs = guided_intake_hrefs(scope);
            assert_eq!(
                hrefs.purchase,
                format!("{base}/services/desk/new?kind=purchase")
            );
            assert_eq!(
                hrefs.expense,
                format!("{base}/finance/documents/expenses/new")
            );
            assert_eq!(hrefs.leave, format!("{base}/leave/new"));
            assert_eq!(hrefs.task, format!("{base}/projects-routines/tasks/new"));
            assert_eq!(hrefs.post, format!("{base}/home#compose"));
            for target in GuidedIntakeTarget::ALL {
                assert_eq!(
                    hrefs.for_target(target),
                    match target {
                        GuidedIntakeTarget::Purchase => hrefs.purchase.as_str(),
                        GuidedIntakeTarget::Expense => hrefs.expense.as_str(),
                        GuidedIntakeTarget::Leave => hrefs.leave.as_str(),
                        GuidedIntakeTarget::Task => hrefs.task.as_str(),
                        GuidedIntakeTarget::Post => hrefs.post.as_str(),
                    }
                );
            }
        }

        let encoded = guided_intake_hrefs(GuidedIntakeWorkspaceScope {
            holding_slug: "acme & sons/sales",
            branch_slug: Some("branch one/2"),
            department_slug: Some("dept & co"),
        });
        assert_eq!(
            encoded.purchase,
            "/holdings/acme%20%26%20sons%2Fsales/branches/branch%20one%2F2/departments/dept%20%26%20co/services/desk/new?kind=purchase"
        );
        assert_eq!(
            encoded.post,
            "/holdings/acme%20%26%20sons%2Fsales/branches/branch%20one%2F2/departments/dept%20%26%20co/home#compose"
        );
    }

    #[test]
    fn creation_projection_preserves_the_inventory_expense_and_scope_gates() {
        let creation = [
            "expense",
            "service_request",
            "equipment_request",
            "purchase_request",
            "leave",
            "task",
            "overtime",
            "stock_count",
            "transfer",
        ]
        .map(str::to_owned);
        let full = GuidedIntakeCapabilities::from_creation(&creation);
        assert_eq!(
            full.available_ids(),
            ["purchase", "expense", "leave", "task", "post"]
        );
        assert_eq!(full.available_targets(), GuidedIntakeTarget::ALL.to_vec());

        // expense gate and beta/no-staff scope drop only their own targets.
        let gated = GuidedIntakeCapabilities::from_creation(
            &creation
                .iter()
                .filter(|kind| kind.as_str() != "expense" && kind.as_str() != "task")
                .cloned()
                .collect::<Vec<_>>(),
        );
        assert!(!gated.expense);
        assert!(!gated.task);
        assert!(gated.purchase);
        assert!(gated.leave);
        assert!(gated.post);
        assert_eq!(gated.available_ids(), ["purchase", "leave", "post"]);

        // Post never depends on a creation kind; an empty projection still
        // offers it, exactly like the retained owner.
        let none = GuidedIntakeCapabilities::from_creation(&[]);
        assert_eq!(none.available_ids(), ["post"]);
        assert!(!none.available(GuidedIntakeTarget::Purchase));

        // Only the targeted capability facts matter; team/roster flags and
        // unavailable labels never widen or narrow the five intake targets.
        let facts = WorkCapabilitiesFact {
            creation: vec!["purchase_request".to_owned()],
            team_queue: false,
            roster_access: false,
            unavailable: vec!["Employee setup".to_owned()],
        };
        let projected = GuidedIntakeCapabilities::from_creation(&facts.creation);
        assert_eq!(projected.available_ids(), ["purchase", "post"]);
        assert_eq!(
            GuidedIntakeTarget::Purchase.creation_kind(),
            Some("purchase_request")
        );
        assert_eq!(GuidedIntakeTarget::Post.creation_kind(), None);
        assert_eq!(GuidedIntakeTarget::Task.as_str(), "task");
    }
}
