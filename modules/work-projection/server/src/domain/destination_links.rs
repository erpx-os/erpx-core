//! Native owner port of the destination-link decoration the retained Next
//! routes apply with `canonicalDestinationLinks`/`canonicalUiHref`
//! (`modules/work-projection/ui/src/lib/destination-links.ts` over
//! `destination-registry.ts`, with `record-route-definitions` from Records UI).
//!
//! Only destination fields change: values under keys matching
//! `^(?:href|\w*Href|\w*_href)$` are rewritten; every other value keeps its
//! exact wire representation. Composition mounts this around the public
//! booking/marketing ingress responses; this module owns the pure logic.

use serde_json::{Map, Value};
use std::sync::OnceLock;

/// One registered UI destination (`destination-registry.ts` `Destination`).
pub struct Destination {
    pub source: &'static str,
    pub path: String,
    pub label: &'static str,
    pub selection: Vec<(&'static str, String)>,
}

/// Registered destinations in catalogue order.
pub fn destinations() -> &'static [Destination] {
    static VALUE: OnceLock<Vec<Destination>> = OnceLock::new();
    VALUE.get_or_init(build_destinations)
}

fn build_destinations() -> Vec<Destination> {
    let rows = std::cell::RefCell::new(Vec::new());
    let add = |source: &'static str,
               path: String,
               label: &'static str,
               selection: Vec<(&'static str, String)>| {
        rows.borrow_mut().push(Destination {
            source,
            path,
            label,
            selection,
        });
    };
    let sel = |pairs: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
        pairs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect()
    };
    macro_rules! views {
        ($source:expr, $parent:expr, $key:expr, [$($id:expr => $label:expr),+ $(,)?]) => {
            views(&rows, $source, $parent, $key, &[$(($id, $label)),+], &[]);
        };
        ($source:expr, $parent:expr, $key:expr, [$($id:expr => $label:expr),+ $(,)?], $defaults:expr) => {
            views(&rows, $source, $parent, $key, &[$(($id, $label)),+], $defaults);
        };
    }
    fn views(
        rows: &std::cell::RefCell<Vec<Destination>>,
        source: &'static str,
        parent: &str,
        key: &'static str,
        entries: &[(&str, &'static str)],
        defaults: &[(&'static str, &str)],
    ) {
        for (id, label) in entries {
            let mut selection: Vec<(&'static str, String)> = defaults
                .iter()
                .map(|(k, v)| (*k, (*v).to_owned()))
                .collect();
            selection.push((key, (*id).to_owned()));
            rows.borrow_mut().push(Destination {
                source,
                path: format!("{parent}/{id}"),
                label,
                selection,
            });
        }
    }

    views!("work", "work", "view", ["actions" => "My actions", "approvals" => "Approvals", "tracking" => "Tracking", "team" => "Team", "for-me" => "For me", "completed" => "Completed", "waiting" => "Waiting", "requests" => "My requests", "all" => "All work"]);
    add(
        "work/routing",
        "work/routing".into(),
        "Routing attention",
        sel(&[]),
    );
    add(
        "work/reports",
        "work/reports".into(),
        "Work reports",
        sel(&[]),
    );
    views!("calendar", "calendar", "mode", ["mine" => "My calendar", "team" => "Team calendar"]);
    add(
        "calendar",
        "calendar/coverage".into(),
        "Coverage",
        sel(&[("mode", "team"), ("preset", "coverage")]),
    );
    for (id, tab, label) in [
        ("messages", "chats", "Messages"),
        ("teams", "teams", "Teams"),
        ("notifications", "updates", "Notifications"),
    ] {
        add("inbox", format!("inbox/{id}"), label, sel(&[("tab", tab)]));
    }
    let people = "people-organization/people";
    add(
        "people",
        format!("{people}/directory/current"),
        "Current",
        sel(&[("view", "internal"), ("status", "current")]),
    );
    add(
        "people",
        format!("{people}/directory/archived"),
        "Archived",
        sel(&[("view", "internal"), ("status", "archived")]),
    );
    add(
        "people/organization",
        format!("{people}/organization"),
        "Organization",
        sel(&[]),
    );
    add(
        "people/roster",
        format!("{people}/roster"),
        "Roster",
        sel(&[]),
    );
    views!("people", &format!("{people}/external"), "section", ["users" => "Collaborators", "organizations" => "External organizations", "teams" => "External teams"], &[("view", "external")]);
    add(
        "people",
        format!("{people}/unclassified"),
        "Unclassified",
        sel(&[("view", "unclassified")]),
    );
    views!("people/settings", &format!("{people}/hr-settings"), "section", ["levels" => "Staff levels", "leave" => "Leave & overtime", "calendars" => "Holiday calendars", "pay-groups" => "Pay groups", "templates" => "Organization templates", "lifecycle" => "Lifecycle handoff"]);
    views!("people/evaluation", &format!("{people}/evaluation"), "view", ["table" => "Compare table", "graph" => "Quadrants", "individual" => "Individuals", "cycles" => "Annual cycles", "criteria" => "Criteria & pay bands"]);
    add(
        "people/payroll",
        format!("{people}/payroll/dashboard"),
        "Dashboard",
        sel(&[]),
    );
    for id in ["history", "advances", "recoveries", "settings"] {
        let label: &'static str = match id {
            "history" => "History",
            "advances" => "Advances",
            "recoveries" => "Recoveries",
            _ => "Settings",
        };
        add(
            match id {
                "history" => "people/payroll/history",
                "advances" => "people/payroll/advances",
                "recoveries" => "people/payroll/recoveries",
                _ => "people/payroll/settings",
            },
            format!("{people}/payroll/{id}"),
            label,
            sel(&[]),
        );
    }
    add(
        "people/payroll/settings/posting",
        format!("{people}/payroll/settings/posting"),
        "Payroll posting setup",
        sel(&[]),
    );
    add(
        "people/payslips",
        format!("{people}/payslips"),
        "My payslips",
        sel(&[]),
    );
    views!("benefits", "people-organization/benefits", "view", ["plans" => "Benefit plans", "enrollments" => "Enrollments", "mine" => "My benefits"]);
    let sales = "customers-sales/sales";
    let customers = "customers-sales/customers";
    views!("sales", sales, "view", ["today" => "Today", "pipeline" => "Pipeline", "reports" => "CRM reports"]);
    add(
        "sales",
        format!("{sales}/documents/quote"),
        "Quotations",
        sel(&[("view", "documents"), ("type", "quote")]),
    );
    add(
        "sales",
        format!("{sales}/documents/sales"),
        "Sales orders",
        sel(&[("view", "documents"), ("type", "sales")]),
    );
    add(
        "sales",
        format!("{sales}/settings/posting"),
        "Sales posting setup",
        sel(&[("view", "settings"), ("setup", "posting")]),
    );
    add(
        "sales",
        format!("{sales}/followups"),
        "Follow-ups",
        sel(&[("view", "today"), ("kind", "followups")]),
    );
    add(
        "commerce",
        format!("{sales}/pricing"),
        "Price lists",
        sel(&[("view", "pricing")]),
    );
    views!("customers", customers, "view", ["directory" => "Customer directory", "contacts" => "Prospects & contacts"]);
    add(
        "customers",
        format!("{customers}/prospects"),
        "Prospects",
        sel(&[("view", "contacts"), ("kind", "prospect")]),
    );
    for (review, label) in [
        ("identity", "Identity reviews"),
        ("duplicates", "Duplicate reviews"),
        ("access", "Access reviews"),
    ] {
        add(
            "customers",
            format!("{customers}/reviews/{review}"),
            label,
            sel(&[("view", "reviews"), ("review", review)]),
        );
    }
    add(
        "customers",
        format!("{customers}/service/cases"),
        "Support cases",
        sel(&[("view", "support")]),
    );
    add(
        "support/incidents",
        format!("{customers}/service/incidents"),
        "Shared incidents",
        sel(&[]),
    );
    add(
        "support/sla",
        format!("{customers}/service/sla"),
        "Resolution-time watch",
        sel(&[]),
    );
    add(
        "support/sessions",
        format!("{customers}/service/sessions"),
        "Temporary support access",
        sel(&[]),
    );
    add(
        "support/ticket-portal",
        format!("{customers}/service/portal"),
        "Customer ticket access",
        sel(&[]),
    );
    for (view, label, path) in [
        ("purchase", "Purchase orders", "purchasing/orders"),
        ("parties", "Suppliers", "purchasing/suppliers"),
        ("stock", "Stock & movements", "inventory-quality/stock"),
        ("products", "Products", "inventory-quality/products"),
        ("warehouses", "Warehouses", "inventory-quality/warehouses"),
    ] {
        let mut selection = sel(&[("view", view)]);
        if view == "parties" {
            selection.push(("kind", "supplier".into()));
        }
        add("commerce", path.into(), label, selection);
    }
    add(
        "commerce",
        "purchasing/setup/posting".into(),
        "Posting setup",
        sel(&[("view", "purchase"), ("setup", "posting")]),
    );
    for (source, path, label) in [
        (
            "procurement-rfqs",
            "purchasing/rfqs",
            "Supplier quotation requests",
        ),
        (
            "supplier-bills",
            "purchasing/supplier-bills",
            "Supplier bills",
        ),
        ("stock-counts", "inventory-quality/counts", "Stock counts"),
        (
            "stock-transfers",
            "inventory-quality/transfers",
            "Warehouse transfers",
        ),
        (
            "stock-transit",
            "inventory-quality/transit",
            "Stock in transit",
        ),
        ("quality", "inventory-quality/quality", "Quality holds"),
        ("projects", "projects-routines/projects", "All projects"),
        ("staff-tasks", "projects-routines/tasks", "Staff tasks"),
        (
            "routine-templates",
            "projects-routines/routines",
            "Routine templates",
        ),
        ("operations", "projects-routines/operations", "Operations"),
        ("field-service", "services/field-service", "Field service"),
        ("requests", "services/desk", "Service desk"),
    ] {
        add(source, path.into(), label, sel(&[]));
    }
    add(
        "projects",
        "projects-routines/projects/settings/workers".into(),
        "Project worker preparation",
        sel(&[("view", "worker-preparation")]),
    );
    add(
        "field-service",
        "services/field-service/settings/parts".into(),
        "Service parts preparation",
        sel(&[("view", "parts-setup")]),
    );
    add(
        "field-service",
        "services/field-service/settings/initial-stock".into(),
        "Service initial physical stock",
        sel(&[("view", "initial-stock")]),
    );
    views!("assets", "services/assets", "view", ["register" => "Asset register", "accounting" => "Asset accounting", "maintenance" => "Maintenance work", "plans" => "Preventive plans"]);
    let legal_kinds: [(&str, &'static str); 12] = [
        ("request", "Requests & advice"),
        ("matter", "Cases & disputes"),
        ("contract", "Contracts"),
        ("obligation", "Obligations"),
        ("compliance", "Compliance"),
        ("license", "Licenses"),
        ("corporate", "Corporate records"),
        ("ip", "Intellectual property"),
        ("privacy", "Privacy"),
        ("counsel", "Outside counsel"),
        ("template", "Templates & clauses"),
        ("rule", "Jurisdiction rules"),
    ];
    views(&rows, "legal", "services/legal", "kind", &legal_kinds, &[]);
    views!("legal", "services/legal", "workView", ["mine" => "My legal work", "deadlines" => "Deadlines"]);
    views!("legal", "services/legal", "tool", ["reports" => "Reports", "knowledge" => "Knowledge search", "thailand" => "Thailand starter pack", "laws" => "Official law sources", "release" => "Company readiness"]);
    add("learn", "knowledge/guides".into(), "Guides", sel(&[]));
    add(
        "settings",
        "knowledge/help".into(),
        "Help using ERPX",
        sel(&[("section", "feedback")]),
    );
    add(
        "future-features",
        "knowledge/roadmap".into(),
        "Product roadmap",
        sel(&[]),
    );
    views!("knowledge", "knowledge/handbook", "section", ["published" => "Published handbook", "drafts" => "Article drafts", "editors" => "Editorial access"], &[("section", "handbook")]);
    add(
        "knowledge",
        "knowledge/learning/settings/learners".into(),
        "Learning worker preparation",
        sel(&[("view", "worker-preparation")]),
    );
    views!("knowledge", "knowledge/learning", "section", ["courses" => "Courses", "assignments" => "Learning assignments", "mine" => "My learning"], &[("section", "learning")]);
    add(
        "executive",
        "insights/executive".into(),
        "AI Live Canvas",
        sel(&[]),
    );
    add(
        "technology",
        "administration/technology/organization".into(),
        "Organization & Access",
        sel(&[("view", "organization")]),
    );
    let tech_views: &[(&str, &[(&str, &str)])] = &[
        (
            "resources",
            &[
                ("packages", "Packages"),
                ("accounts", "Accounts"),
                ("groups", "Groups"),
                ("policies", "ERPX policies"),
                ("tasks", "Tasks"),
            ],
        ),
        (
            "directory",
            &[
                ("objects", "Objects & OUs"),
                ("connections", "Connections"),
                ("mappings", "Field mappings"),
                ("work", "Work & verification"),
            ],
        ),
        (
            "settings",
            &[
                ("attributes", "Custom attributes"),
                ("roles", "Roles & permissions"),
                ("matrix", "Access matrix"),
                ("groups", "Group mappings"),
                ("reviews", "Reviews & audit"),
            ],
        ),
    ];
    for &(view, sections) in tech_views {
        views(
            &rows,
            "technology",
            &format!("administration/technology/{view}"),
            "section",
            &sections,
            &[("view", view)],
        );
    }
    views!("settings", "administration/approvals", "tab", ["templates" => "Routes", "issues" => "Routing issues", "history" => "Routing history"], &[("section", "approvals")]);
    views!("settings", "administration/brand", "tab", ["identity" => "Brand identity", "media" => "Brand media", "history" => "Brand version history"], &[("section", "brand")]);
    add(
        "settings",
        "administration/ai".into(),
        "AI providers",
        sel(&[("section", "ai")]),
    );
    add(
        "settings",
        "administration/usage".into(),
        "Usage & billing",
        sel(&[("section", "usage")]),
    );
    for (source, path, label) in [
        (
            "settings/business-readiness",
            "administration/business-readiness",
            "Business readiness",
        ),
        ("agents", "administration/agents", "Agent governance"),
        (
            "settings/pilot-features",
            "administration/pilot-features",
            "Pilot feature rollout",
        ),
        (
            "settings/notifications",
            "administration/notifications",
            "Notification settings",
        ),
        ("settings/stripe", "administration/stripe", "Company Stripe"),
    ] {
        add(source, path.into(), label, sel(&[]));
    }
    views!("finance", "finance/today", "view", ["actions" => "My actions", "waiting" => "Waiting", "team" => "Team"]);
    for (id, label) in [
        ("quote", "Quotations"),
        ("sales", "Sales orders"),
        ("invoices", "Invoices"),
        ("receipts", "Receipts"),
    ] {
        let tab = match id {
            "quote" => "quotations",
            "sales" => "orders",
            other => other,
        };
        add(
            "finance/sales",
            format!("finance/documents/sales/{id}"),
            label,
            sel(&[("tab", tab)]),
        );
    }
    for (id, label) in [("receivable", "Receivables"), ("payable", "Payables")] {
        add(
            "finance/invoices",
            format!("finance/documents/{id}"),
            label,
            sel(&[("kind", id)]),
        );
    }
    for (source, path, label) in [
        (
            "expenses",
            "finance/documents/expenses",
            "Employee expenses",
        ),
        (
            "finance/contracts",
            "finance/documents/contracts",
            "Business contracts",
        ),
        (
            "finance/due-drafts",
            "finance/documents/due-drafts",
            "Scheduled drafts",
        ),
        (
            "finance/sales/settings",
            "finance/documents/sales/settings",
            "Sales settings",
        ),
        ("finance/payments", "finance/cash/payments", "Payments"),
        ("finance/bank", "finance/cash/bank", "Bank reconciliation"),
        (
            "finance/supplier-batches",
            "finance/cash/supplier-batches",
            "Supplier batches",
        ),
        ("finance/refunds", "finance/cash/refunds", "Refunds"),
        (
            "finance/collections",
            "finance/cash/collections",
            "Collections & cash forecast",
        ),
        (
            "finance/accounting",
            "finance/accounting/journals",
            "Journals",
        ),
        ("finance/tax", "finance/accounting/tax", "Tax"),
        ("finance/close", "finance/accounting/close", "Period close"),
        (
            "finance/hotels",
            "finance/accounting/hotels",
            "Hotel source reconciliation",
        ),
        (
            "finance/restaurants",
            "finance/accounting/restaurants",
            "Restaurant accounting",
        ),
        (
            "finance/engines",
            "finance/accounting/engines",
            "Calculations & schedules",
        ),
        (
            "finance/assets",
            "finance/accounting/assets",
            "Fixed assets",
        ),
        (
            "finance/instruments",
            "finance/accounting/instruments",
            "Leases & loans",
        ),
        (
            "finance/book-adjustments",
            "finance/accounting/book-adjustments",
            "Secondary book adjustments",
        ),
        (
            "finance/reports",
            "finance/reports/company",
            "Company reports",
        ),
        ("finance/group", "finance/reports/group", "Group reports"),
        (
            "finance/group-editions",
            "finance/reports/group-editions",
            "Retained group editions",
        ),
        (
            "finance/hospitality-settings",
            "finance/setup/hospitality-settings",
            "Hotel accounting settings",
        ),
        (
            "finance/hotel-import",
            "finance/setup/hotel-import",
            "Hotel import",
        ),
        (
            "finance/asset-policies",
            "finance/setup/asset-policies",
            "Asset depreciation policies",
        ),
        (
            "finance/thai-tax",
            "finance/setup/thai-tax",
            "Thai statutory identities/documents",
        ),
    ] {
        add(source, path.into(), label, sel(&[]));
    }
    add(
        "finance/setup/expenses",
        "finance/setup/expenses".into(),
        "Expense posting setup",
        sel(&[]),
    );
    views!("finance/setup", "finance/setup", "step", ["checklist" => "Readiness", "chart" => "Charts & accounts", "profile" => "Company accounting policy", "opening" => "Opening balances", "books" => "Books & dimensions", "tools" => "Company tools", "policy" => "Go-live review", "ai" => "AI preparation"]);
    add(
        "pos",
        "pos/approvals".into(),
        "Approvals",
        sel(&[("tab", "history"), ("queue", "approval")]),
    );
    add(
        "pos",
        "pos/receipts".into(),
        "Receipts",
        sel(&[("tab", "history")]),
    );
    add(
        "pos",
        "pos/approvals/shifts".into(),
        "Cash shift reviews",
        sel(&[("tab", "shifts"), ("queue", "approval")]),
    );
    add(
        "pos",
        "pos/settings/startup".into(),
        "POS startup",
        sel(&[("tab", "settings"), ("setup", "startup")]),
    );
    add(
        "pos",
        "pos/settings/initial-stock".into(),
        "POS initial physical stock",
        sel(&[("tab", "settings"), ("setup", "initial-stock")]),
    );
    views!("pos", "pos", "tab", ["reports" => "Reports", "settings" => "Settings"]);
    add(
        "pms/guest-accounts",
        "pms/approvals".into(),
        "Approvals",
        sel(&[("queue", "approval")]),
    );
    let root = "erpx-management";
    add("manage-erpx", root.into(), "Overview", sel(&[]));
    views!("manage-erpx/billing", &format!("{root}/billing"), "tab", ["target" => "Measured usage & target", "overview" => "Legacy Support", "plans" => "Legacy plans", "invoices" => "Costs & billing periods", "payment" => "Payment", "history" => "History & changes"]);
    add(
        "manage-erpx/billing/usage",
        format!("{root}/usage"),
        "Customer usage",
        sel(&[]),
    );
    for (id, label) in [
        ("overview", "Overview"),
        ("users", "Users"),
        ("roles", "Roles & permissions"),
        ("groups", "Groups & mappings"),
        ("matrix", "Access matrix"),
        ("connections", "Directory connections"),
        ("reviews", "Reviews & audit"),
        ("my-access", "My access"),
    ] {
        add(
            match id {
                "overview" => "manage-erpx/iam/overview",
                "users" => "manage-erpx/iam/users",
                "roles" => "manage-erpx/iam/roles",
                "groups" => "manage-erpx/iam/groups",
                "matrix" => "manage-erpx/iam/matrix",
                "connections" => "manage-erpx/iam/connections",
                "reviews" => "manage-erpx/iam/reviews",
                _ => "manage-erpx/iam/my-access",
            },
            format!("{root}/iam/{id}"),
            label,
            sel(&[]),
        );
    }
    add(
        "manage-erpx/executive",
        format!("{root}/executive"),
        "Platform Executive",
        sel(&[]),
    );
    for (source, path, label) in [
        ("home", "home", "Today"),
        ("talent", "people-organization/talent", "Talent"),
        ("marketing", "customers-sales/marketing", "Marketing"),
        (
            "ecommerce",
            "customers-sales/ecommerce",
            "E-commerce / Channels",
        ),
        ("planning", "production/planning", "Planning"),
        ("manufacturing", "production/manufacturing", "Manufacturing"),
        ("hospitality/setup", "pms/setup", "Hospitality setup"),
        ("pms/import", "pms/import", "Import"),
    ] {
        add(source, path.into(), label, sel(&[]));
    }
    add(
        "manufacturing",
        "production/manufacturing/settings/posting".into(),
        "Manufacturing posting setup",
        sel(&[("setup", "posting")]),
    );
    add(
        "manufacturing",
        "production/manufacturing/settings/initial-stock".into(),
        "Initial physical material count",
        sel(&[("setup", "initial-stock")]),
    );
    for (id, label) in [
        ("dashboard", "Today"),
        ("reservations", "Reservations"),
        ("front-desk", "Front desk"),
        ("rooms", "Rooms"),
        ("housekeeping", "Housekeeping"),
        ("guest-accounts", "Guest accounts"),
        ("cashier", "Cashier"),
        ("night-audit", "Night audit"),
        ("minibar", "Minibar & linen"),
        ("guests", "Guests"),
        ("reports", "Reports"),
        ("settings", "Settings"),
    ] {
        let source: &'static str = match id {
            "dashboard" => "pms/dashboard",
            "reservations" => "pms/reservations",
            "front-desk" => "pms/front-desk",
            "rooms" => "pms/rooms",
            "housekeeping" => "pms/housekeeping",
            "guest-accounts" => "pms/guest-accounts",
            "cashier" => "pms/cashier",
            "night-audit" => "pms/night-audit",
            "minibar" => "pms/minibar",
            "guests" => "pms/guests",
            "reports" => "pms/reports",
            _ => "pms/settings",
        };
        add(source, format!("pms/{id}"), label, sel(&[]));
    }
    rows.into_inner()
}

/// Legacy source prefixes and their registered workspace path, in TS
/// insertion order (`routePrefixes`).
pub const ROUTE_PREFIXES: &[(&str, &str)] = &[
    ("payroll", "people-organization/people/payroll"),
    ("people", "people-organization/people/directory"),
    ("people/settings", "people-organization/people/hr-settings"),
    ("people/payroll", "people-organization/people/payroll"),
    ("people/payslips", "people-organization/people/payslips"),
    (
        "people/organization",
        "people-organization/people/organization",
    ),
    ("people/roster", "people-organization/people/roster"),
    ("people/evaluation", "people-organization/people/evaluation"),
    ("people/access", "people-organization/people/users-access"),
    ("people/clearance", "people-organization/people/clearance"),
    (
        "people/hire-handoffs",
        "people-organization/people/hire-handoffs",
    ),
    ("people/move", "people-organization/people/move"),
    ("talent", "people-organization/talent"),
    ("benefits", "people-organization/benefits"),
    ("marketing", "customers-sales/marketing"),
    ("ecommerce", "customers-sales/ecommerce"),
    ("customers", "customers-sales/customers/directory"),
    ("crm", "customers-sales/sales/pipeline"),
    ("customer-followups", "customers-sales/sales/followups"),
    (
        "customer-identity",
        "customers-sales/customers/reviews/identity",
    ),
    (
        "customer-duplicates",
        "customers-sales/customers/reviews/duplicates",
    ),
    (
        "customer-access",
        "customers-sales/customers/reviews/access",
    ),
    ("support", "customers-sales/customers/service/cases"),
    (
        "support/incidents",
        "customers-sales/customers/service/incidents",
    ),
    (
        "support/sessions",
        "customers-sales/customers/service/sessions",
    ),
    ("support/sla", "customers-sales/customers/service/sla"),
    (
        "support/ticket-portal",
        "customers-sales/customers/service/portal",
    ),
    ("commerce/orders", "customers-sales/sales/documents/sales"),
    ("commerce", "customers-sales/sales/documents/sales"),
    ("procurement-rfqs", "purchasing/rfqs"),
    ("supplier-bills", "purchasing/supplier-bills"),
    ("landed-costs", "purchasing/landed-costs"),
    ("stock-counts", "inventory-quality/counts"),
    ("stock-transfers", "inventory-quality/transfers"),
    ("stock-transit", "inventory-quality/transit"),
    ("quality", "inventory-quality/quality"),
    ("projects", "projects-routines/projects"),
    ("staff-tasks", "projects-routines/tasks"),
    ("routine-templates", "projects-routines/routines"),
    ("operations", "projects-routines/operations"),
    ("field-service", "services/field-service"),
    ("requests", "services/desk"),
    ("assets", "services/assets/register"),
    ("maintenance", "services/assets/maintenance"),
    ("maintenance/plans", "services/assets/plans"),
    ("legal", "services/legal"),
    ("planning", "production/planning"),
    ("manufacturing", "production/manufacturing"),
    ("handbook", "knowledge/handbook/published"),
    ("learning", "knowledge/learning/assignments"),
    ("learn", "knowledge/guides"),
    ("future-features", "knowledge/roadmap"),
    ("executive", "insights/executive"),
    ("technology", "administration/technology"),
    ("settings", "administration"),
    ("agents", "administration/agents"),
    ("usage", "administration/usage"),
    ("finance", "finance/today"),
    ("finance/sales", "finance/documents/sales"),
    ("finance/invoices", "finance/documents/invoices"),
    ("expenses", "finance/documents/expenses"),
    ("finance/contracts", "finance/documents/contracts"),
    ("finance/due-drafts", "finance/documents/due-drafts"),
    ("finance/payments", "finance/cash/payments"),
    ("finance/bank", "finance/cash/bank"),
    ("finance/supplier-batches", "finance/cash/supplier-batches"),
    ("finance/refunds", "finance/cash/refunds"),
    ("finance/collections", "finance/cash/collections"),
    ("finance/accounting", "finance/accounting/journals"),
    ("finance/journals", "finance/accounting/journals"),
    ("finance/tax", "finance/accounting/tax"),
    ("finance/close", "finance/accounting/close"),
    ("finance/hotels", "finance/accounting/hotels"),
    (
        "finance/hotel-accounts",
        "finance/accounting/hotels/accounts",
    ),
    (
        "finance/hotel-documents",
        "finance/accounting/hotels/documents",
    ),
    ("finance/restaurants", "finance/accounting/restaurants"),
    ("finance/engines", "finance/accounting/engines"),
    ("finance/assets", "finance/accounting/assets"),
    ("finance/instruments", "finance/accounting/instruments"),
    (
        "finance/book-adjustments",
        "finance/accounting/book-adjustments",
    ),
    ("finance/reports", "finance/reports/company"),
    ("finance/group", "finance/reports/group"),
    ("finance/group-editions", "finance/reports/group-editions"),
    (
        "finance/hospitality-settings",
        "finance/setup/hospitality-settings",
    ),
    ("finance/hotel-import", "finance/setup/hotel-import"),
    ("finance/asset-policies", "finance/setup/asset-policies"),
    ("finance/thai-tax", "finance/setup/thai-tax"),
    ("finance/thai-documents", "finance/setup/thai-documents"),
    (
        "finance/statement-packages",
        "finance/reports/statement-packages",
    ),
    ("hospitality/setup", "pms/setup"),
    ("feed", "home"),
    ("manage-erpx", "erpx-management"),
    ("manage-erpx/billing/usage", "erpx-management/usage"),
    ("manage-erpx/iam", "erpx-management/iam"),
];

/// Parent workspace labels (`parentLabels`); only key membership is used by
/// the link normalization.
pub const PARENT_LABELS: &[(&str, &str)] = &[
    ("people-organization", "People & organization"),
    ("people-organization/people", "People"),
    ("people-organization/people/directory", "Employees"),
    (
        "people-organization/people/external",
        "External collaborators",
    ),
    ("people-organization/people/users-access", "Users & Access"),
    ("people-organization/people/hr-settings", "HR settings"),
    (
        "people-organization/people/evaluation",
        "Skills & performance",
    ),
    ("people-organization/people/payroll", "Payroll"),
    ("customers-sales", "Customers & sales"),
    ("customers-sales/sales", "Sales"),
    ("customers-sales/sales/documents", "Documents"),
    ("customers-sales/customers", "Customers"),
    ("customers-sales/customers/reviews", "Reviews"),
    ("customers-sales/customers/service", "Service"),
    ("purchasing", "Purchasing"),
    ("inventory-quality", "Inventory & quality"),
    ("projects-routines", "Projects & routines"),
    ("services", "Services"),
    ("services/assets", "Assets & maintenance"),
    ("services/legal", "Legal"),
    ("production", "Production"),
    ("knowledge", "Knowledge"),
    ("knowledge/handbook", "Handbook"),
    ("knowledge/learning", "Learning"),
    ("insights", "Insights"),
    ("administration", "Administration"),
    ("administration/technology", "Technology"),
    ("administration/technology/resources", "Resources"),
    ("administration/technology/directory", "Directory"),
    ("administration/technology/settings", "Access settings"),
    ("administration/approvals", "Approval routing"),
    ("administration/brand", "Brand"),
    ("work", "My work"),
    ("calendar", "Calendar"),
    ("inbox", "Messages"),
    ("finance", "Finance"),
    ("finance/today", "Today"),
    ("finance/documents", "Documents"),
    ("finance/documents/sales", "Sales & collections"),
    ("finance/cash", "Cash"),
    ("finance/accounting", "Accounting"),
    ("finance/reports", "Reports"),
    ("finance/setup", "Setup"),
    ("pos", "POS"),
    ("pms", "Hotel PMS"),
    ("erpx-management", "ERPX Management"),
    ("erpx-management/billing", "Customer billing"),
    ("erpx-management/iam", "Platform IAM"),
];

/// Record route definitions (`recordRoutes`: kind, route) in TS order.
pub const RECORD_ROUTES: &[(&str, &str)] = &[
    (
        "finance_group_edition",
        "record-details/finance_group_edition/:id",
    ),
    (
        "finance_group_ownership",
        "record-details/finance_group_ownership/:id",
    ),
    (
        "finance_group_acquisition",
        "record-details/finance_group_acquisition/:id",
    ),
    (
        "finance_group_pair",
        "record-details/finance_group_pair/:id",
    ),
    (
        "finance_group_sources",
        "record-details/finance_group_sources/:id",
    ),
    (
        "finance_group_source",
        "record-details/finance_group_source/:id",
    ),
    ("agent_pool", "record-details/agent_pool/:id"),
    ("agent_invocation", "record-details/agent_invocation/:id"),
    ("agent_session", "record-details/agent_session/:id"),
    (
        "finance_instrument",
        "record-details/finance_instrument/:id",
    ),
    (
        "finance_instrument_run",
        "record-details/finance_instrument_run/:id",
    ),
    (
        "finance_asset_policy",
        "record-details/finance_asset_policy/:id",
    ),
    (
        "finance_asset_policy_run",
        "record-details/finance_asset_policy_run/:id",
    ),
    (
        "finance_business_contract",
        "record-details/finance_business_contract/:id",
    ),
    (
        "finance_business_bill",
        "record-details/finance_business_bill/:id",
    ),
    (
        "finance_recognition",
        "record-details/finance_recognition/:id",
    ),
    (
        "finance_obligation",
        "record-details/finance_obligation/:id",
    ),
    ("bank_match_group", "record-details/bank_match_group/:id"),
    ("bank_profile", "record-details/bank_profile/:id"),
    ("collection_case", "record-details/collection_case/:id"),
    (
        "cash_forecast_sources",
        "record-details/cash_forecast_sources/:id",
    ),
    (
        "pms_snapshot_entry",
        "record-details/pms_snapshot_entry/:id",
    ),
    (
        "pms_booking_refund",
        "record-details/pms_booking_refund/:id",
    ),
    (
        "pms_counter_refund",
        "record-details/pms_counter_refund/:id",
    ),
    (
        "pms_control_sources",
        "record-details/pms_control_sources/:id",
    ),
    (
        "consolidation_elimination",
        "record-details/consolidation_elimination/:id",
    ),
    ("executive_sources", "record-details/executive_sources/:id"),
    ("executive_source", "record-details/executive_source/:id"),
    ("order", "commerce/orders/:id"),
    ("invoice", "finance/invoices/:id"),
    ("journal", "finance/journals/:id"),
    ("payment", "finance/payments/:id"),
    ("refund", "finance/refunds/:id"),
    ("supplier_batch", "finance/supplier-batches/:id"),
    ("finance_asset", "finance/assets/:id"),
    ("tax_document", "finance/thai-documents/:id"),
    ("vat_entry", "finance/tax/entries/:id"),
    ("vat_correction", "finance/tax/corrections/:id"),
    ("vat_package", "finance/tax/packages/:id"),
    ("statement_package", "finance/statement-packages/:id"),
    ("landed_cost", "landed-costs/:id"),
    ("request", "requests/:id"),
    ("expense", "expenses/:id"),
    ("leave", "tasks/people_payroll/:id"),
    ("staff_task", "staff-tasks/:id"),
    ("stock_count", "stock-counts/:id"),
    ("stock_transfer", "stock-transfers/:id"),
    ("stock_transit", "stock-transit/:id"),
    ("rfq", "procurement-rfqs/:id"),
    ("supplier_bill", "supplier-bills/:id"),
    ("customer", "customers/:id"),
    ("customer_identity", "customer-identity/:id"),
    ("customer_duplicate", "customer-duplicates/:id"),
    ("customer_access", "customer-access/:id"),
    ("customer_followup", "customer-followups/:id"),
    ("crm_lead", "crm/:id"),
    ("marketing_candidate", "marketing/:id"),
    ("support_ticket", "support/:id"),
    ("support_incident", "support/incidents/:id"),
    ("support_session", "support/sessions/:id"),
    ("field_service", "field-service/:id"),
    ("asset", "assets/:id"),
    ("maintenance", "maintenance/:id"),
    ("maintenance_plan", "maintenance/plans/:id"),
    ("quality_hold", "quality/:id"),
    ("manufacturing_order", "manufacturing/:id"),
    ("ecommerce_checkout", "ecommerce/:id"),
    ("person", "people/:id"),
    ("payroll_run", "people/payroll/runs/:id"),
    ("payslip", "people/payslips/:id"),
    ("overtime", "overtime/:id"),
    ("clearance", "people/clearance/:id"),
    ("learning_assignment", "learning/:id"),
    ("benefit_enrollment", "benefits/:id"),
    ("talent_application", "talent/:id"),
    ("project", "projects/:id"),
    ("routine_template", "routine-templates/:id"),
    ("handbook", "handbook/:id"),
    ("legal", "legal?record=:id"),
    ("pms_document", "pms/documents/:id"),
    ("operation", "operations/:id"),
    ("product", "record-details/product/:id"),
    ("party", "record-details/party/:id"),
    ("warehouse", "record-details/warehouse/:id"),
    ("stock_position", "record-details/stock_position/:id"),
    ("inventory_lot", "record-details/inventory_lot/:id"),
    ("trial_balance", "record-details/trial_balance/:id"),
    ("aging_bucket", "record-details/aging_bucket/:id"),
    ("payroll_month", "record-details/payroll_month/:id"),
    ("finance_report", "record-details/finance_report/:id"),
    ("finance_account", "record-details/finance_account/:id"),
    ("accrual_schedule", "record-details/accrual_schedule/:id"),
    ("accrual_run", "record-details/accrual_run/:id"),
    ("price_list", "record-details/price_list/:id"),
    ("reorder_policy", "record-details/reorder_policy/:id"),
    ("intercompany", "record-details/intercompany/:id"),
    ("consolidation", "record-details/consolidation/:id"),
    ("brand_draft", "record-details/brand_draft/:id"),
    ("brand_version", "record-details/brand_version/:id"),
    ("agent_version", "record-details/agent_version/:id"),
    ("agent_assignment", "record-details/agent_assignment/:id"),
    (
        "manufacturing_spec",
        "record-details/manufacturing_spec/:id",
    ),
    ("planning_scenario", "record-details/planning_scenario/:id"),
    ("ecommerce_listing", "record-details/ecommerce_listing/:id"),
    ("ecommerce_cart", "record-details/ecommerce_cart/:id"),
    ("ecommerce_channel", "record-details/ecommerce_channel/:id"),
    ("learning_course", "record-details/learning_course/:id"),
    ("benefit_plan", "record-details/benefit_plan/:id"),
    (
        "talent_requisition",
        "record-details/talent_requisition/:id",
    ),
    ("talent_candidate", "record-details/talent_candidate/:id"),
    ("bank_transaction", "record-details/bank_transaction/:id"),
    ("bank_statement", "record-details/bank_statement/:id"),
    ("finance_period", "finance/close?periodId=:id"),
    (
        "marketing_campaign_sources",
        "record-details/marketing_campaign_sources/:id",
    ),
    ("calculation_run", "record-details/calculation_run/:id"),
    ("pos_report", "record-details/pos_report/:id"),
    ("pos_sale", "pos?tab=sale&sale=:id"),
    ("statement_sources", "record-details/statement_sources/:id"),
    ("work_flow", "work/routing/:id"),
    (
        "inventory_movement",
        "record-details/inventory_movement/:id",
    ),
    ("finance_plan", "record-details/finance_plan/:id"),
    ("finance_book", "record-details/finance_book/:id"),
    (
        "finance_budget_sources",
        "record-details/finance_budget_sources/:id",
    ),
    (
        "finance_report_snapshot",
        "record-details/finance_report_snapshot/:id",
    ),
    (
        "finance_report_row",
        "record-details/finance_report_row/:id",
    ),
    ("workspace_record", "record-details/workspace_record/:id"),
];

fn has_prefix<'a>(pairs: &'a [(&str, &str)], key: &str) -> Option<&'a str> {
    pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn sorted_prefixes() -> &'static Vec<(&'static str, &'static str)> {
    static VALUE: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    VALUE.get_or_init(|| {
        let mut entries: Vec<(&'static str, &'static str)> = ROUTE_PREFIXES.to_vec();
        entries.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        entries
    })
}

/// `routePath`: longest legacy source prefix wins (stable for equal lengths).
pub fn route_path(source: &str) -> String {
    for (old, next) in sorted_prefixes() {
        if source == *old || source.starts_with(&format!("{old}/")) {
            return format!("{next}{}", &source[old.len()..]);
        }
    }
    source.to_owned()
}

fn destination_for_path(path: &str) -> Option<&'static Destination> {
    destinations().iter().find(|item| item.path == path)
}

/// `sourcePath`: registered workspace path back to its legacy source.
pub fn source_path(path: &str) -> String {
    let path = if path == "payroll" || path.starts_with("payroll/") {
        format!("people/{path}")
    } else {
        path.to_owned()
    };
    if let Some(order) = path
        .strip_prefix("purchasing/orders/")
        .map(|tail| format!("commerce/orders/{tail}"))
        .or_else(|| {
            ["quote", "sales"].iter().find_map(|kind| {
                path.strip_prefix(&format!("customers-sales/sales/documents/{kind}/"))
                    .map(|tail| format!("commerce/orders/{tail}"))
            })
        })
    {
        return order;
    }
    if let Some(exact) = destination_for_path(&path) {
        return exact.source.to_owned();
    }
    if PARENT_LABELS.iter().any(|(key, _)| *key == path) {
        let prefix = format!("{path}/");
        let mut children = destinations()
            .iter()
            .filter(|item| item.path.starts_with(&prefix));
        if let Some(first) = children.next() {
            let source = first.source;
            if children.all(|item| item.source == source) {
                return source.to_owned();
            }
        }
    }
    let mut entries: Vec<(&str, &str)> = ROUTE_PREFIXES.to_vec();
    entries.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    for (old, next) in entries {
        if path == next || path.starts_with(&format!("{next}/")) {
            return format!("{old}{}", &path[next.len()..]);
        }
    }
    path
}

/// `workspacePathParts` with no holding slug: the holding-host branch is
/// unreachable from `canonicalUiHref` (it always passes `null`).
fn workspace_parts(pathname: &str) -> Option<(String, String)> {
    let rest = pathname.strip_prefix("/holdings/")?;
    let mut segments = rest.splitn(2, '/');
    let slug = segments.next()?;
    if slug.is_empty() {
        return None;
    }
    let mut base = format!("/holdings/{slug}");
    let mut tail = segments.next().unwrap_or("");
    for scope in ["branches", "departments"] {
        if let Some(after) = tail.strip_prefix(&format!("{scope}/")) {
            let (id, more) = match after.split_once('/') {
                Some((id, more)) => (id, more),
                None => (after, ""),
            };
            if id.is_empty() {
                break;
            }
            base.push_str(&format!("/{scope}/{id}"));
            tail = more;
        } else {
            break;
        }
    }
    Some((base, tail.to_owned()))
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// Percent-decode like `decodeURIComponent`: strict `%XX` and UTF-8.
fn decode_uri_component(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = value.get(i + 1..i + 3)?;
            let byte = u8::from_str_radix(hex, 16).ok()?;
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Percent-encode like `encodeURIComponent`.
fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `supportTicketPortalEntry` (Support domain): route identity only.
fn support_ticket_portal_entry(path: &str) -> bool {
    const LANDING: &str = "customers-sales/customers/service/portal";
    if path == LANDING {
        return true;
    }
    let Some(rest) = path.strip_prefix(&format!("{LANDING}/")) else {
        return false;
    };
    let Some(binding) = decode_uri_component(rest) else {
        return false;
    };
    !binding.is_empty()
        && utf16_len(&binding) <= 200
        && ![".", "..", "new"].contains(&binding.as_str())
        && !binding.chars().any(|c| {
            matches!(c, '\\' | '/' | '?' | '#' | '%')
                || ('\u{0}'..='\u{1f}').contains(&c)
                || c == '\u{7f}'
        })
}

/// `talentHireSourceEntry` (Talent domain): accepted-hire source identity.
fn talent_hire_source_entry(path: &str) -> bool {
    talent_entry(
        path,
        "people-organization/people/hire-handoffs/",
        &[".", "..", "new", "consume"],
        true,
    )
}

/// `talentCandidatePrivacySourceEntry` (Talent domain).
fn talent_candidate_privacy_entry(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("people-organization/talent/candidates/") else {
        return false;
    };
    let Some((id, tail)) = rest.split_once("/privacy") else {
        return false;
    };
    matches!(tail, "" | "/overview") && talent_id_ok(id, &[".", "..", "new"])
}

fn talent_entry(path: &str, prefix: &str, reject: &[&str], overview: bool) -> bool {
    let Some(rest) = path.strip_prefix(prefix) else {
        return false;
    };
    let id = if overview && rest.ends_with("/overview") {
        &rest[..rest.len() - "/overview".len()]
    } else {
        rest
    };
    !id.contains('/') && talent_id_ok(id, reject)
}

fn talent_id_ok(id: &str, reject: &[&str]) -> bool {
    !id.is_empty()
        && !reject.contains(&id)
        && !id
            .chars()
            .any(|c| matches!(c, '%' | '\\' | '/' | '?' | '#') || ('\u{0}'..='\u{1f}').contains(&c))
}

fn default_record_section(kind: &str) -> &'static str {
    if kind == "person" {
        "profile"
    } else {
        "overview"
    }
}

/// `recordBasePath` with `routePath` as the mapper.
fn record_base_path(kind: &str, args: &QueryMap) -> String {
    let get = |key: &str| args.get(key).map(|v| v.to_owned());
    if kind == "order" && matches!(get("view").as_deref(), Some("purchase"))
        || kind == "order" && matches!(get("kind").as_deref(), Some("purchase"))
    {
        return "purchasing/orders/:id".into();
    }
    if kind == "order" && matches!(get("view").as_deref(), Some("quote"))
        || kind == "order" && matches!(get("type").as_deref(), Some("quote"))
    {
        return "customers-sales/sales/documents/quote/:id".into();
    }
    if kind == "order" {
        return "customers-sales/sales/documents/sales/:id".into();
    }
    if kind == "price_list" {
        return "customers-sales/sales/pricing/records/price_list/:id".into();
    }
    if kind == "legal" {
        return format!(
            "services/legal/{}/:id",
            get("kind").as_deref().unwrap_or("request")
        );
    }
    if kind == "finance_period" {
        return "finance/accounting/close/:id".into();
    }
    if kind == "pos_sale" {
        return "pos/receipts/:id".into();
    }
    if kind == "work_flow" {
        let view = if get("view").as_deref() == Some("department-approvals") {
            "department-approvals"
        } else {
            "routing"
        };
        return format!(
            "work/{view}/{}/:id",
            encode_uri_component(get("kind").as_deref().unwrap_or("request"))
        );
    }
    let route = has_prefix(RECORD_ROUTES, kind).unwrap_or("");
    if let Some(_rest) = route.strip_prefix("record-details/") {
        let root = if matches!(
            kind,
            "product" | "warehouse" | "stock_position" | "reorder_policy"
        ) || kind.starts_with("inventory_")
        {
            "inventory-quality"
        } else if kind == "party" {
            "customers-sales/customers"
        } else if kind.starts_with("executive_") {
            "insights/executive"
        } else if kind.starts_with("brand_") {
            "administration/brand"
        } else if kind.starts_with("agent_") {
            "administration/agents"
        } else if kind.starts_with("manufacturing_") {
            "production/manufacturing"
        } else if kind.starts_with("planning_") {
            "production/planning"
        } else if kind.starts_with("ecommerce_") {
            "customers-sales/ecommerce"
        } else if kind.starts_with("marketing_") {
            "customers-sales/marketing"
        } else if kind.starts_with("talent_") {
            "people-organization/talent"
        } else if kind.starts_with("learning_") {
            "knowledge/learning"
        } else if kind.starts_with("benefit_") {
            "people-organization/benefits"
        } else if kind.starts_with("payroll_") {
            "people-organization/people/payroll"
        } else if kind.starts_with("pos_") {
            "pos"
        } else if kind.starts_with("pms_") {
            "pms"
        } else if kind.starts_with("bank_")
            || matches!(kind, "collection_case" | "cash_forecast_sources")
        {
            "finance/cash"
        } else {
            "finance/accounting"
        };
        return format!("{root}/records/{kind}/:id");
    }
    route_path(route)
}

/// JS-object view of query params (`Object.fromEntries(url.searchParams)`):
/// last value wins, first-occurrence key order.
pub struct QueryMap {
    entries: Vec<(String, String)>,
}

impl QueryMap {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn set(&mut self, key: &str, value: String) {
        if let Some(slot) = self.entries.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value;
        } else {
            self.entries.push((key.to_owned(), value));
        }
    }
}

/// Minimal JS `URL` shape for `new URL(href, 'https://routes.invalid')`.
struct Url {
    absolute: bool,
    origin: String,
    hostname: String,
    pathname: String,
    params: Vec<(String, String)>,
    fragment: Option<String>,
}

fn is_dot_segment(segment: &str) -> bool {
    segment.eq_ignore_ascii_case(".") || segment.eq_ignore_ascii_case("%2e")
}

fn is_dotdot_segment(segment: &str) -> bool {
    segment.eq_ignore_ascii_case("..")
        || segment.eq_ignore_ascii_case("%2e%2e")
        || segment.eq_ignore_ascii_case(".%2e")
        || segment.eq_ignore_ascii_case("%2e.")
}

fn normalize_path(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut trailing = false;
    for segment in path.split('/').skip(1) {
        if is_dot_segment(segment) {
            trailing = true;
        } else if is_dotdot_segment(segment) {
            out.pop();
            trailing = true;
        } else {
            trailing = segment.is_empty();
            out.push(segment);
        }
    }
    let mut result = format!("/{}", out.join("/"));
    if trailing && !result.ends_with('/') {
        result.push('/');
    }
    result
}

fn percent_decode_lossy(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if value.get(i + 1..i + 3).is_some() => {
                match u8::from_str_radix(&value[i + 1..i + 3], 16) {
                    Ok(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_params(query: &str) -> Vec<(String, String)> {
    if query.is_empty() {
        return Vec::new();
    }
    query
        .split('&')
        .map(|piece| match piece.split_once('=') {
            Some((key, value)) => (percent_decode_lossy(key), percent_decode_lossy(value)),
            None => (percent_decode_lossy(piece), String::new()),
        })
        .collect()
}

/// `URLSearchParams` urlencoded serialization.
fn encode_param(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn pget<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn pset(params: &mut Vec<(String, String)>, key: &str, value: &str) {
    let mut replaced = false;
    params.retain_mut(|pair| {
        if pair.0 == key {
            if replaced {
                return false;
            }
            replaced = true;
            pair.1 = value.to_owned();
        }
        true
    });
    if !replaced {
        params.push((key.to_owned(), value.to_owned()));
    }
}

fn pdelete(params: &mut Vec<(String, String)>, key: &str) {
    params.retain(|(k, _)| k != key);
}

impl Url {
    fn search(&self) -> String {
        if self.params.is_empty() {
            String::new()
        } else {
            let joined = self
                .params
                .iter()
                .map(|(k, v)| format!("{}={}", encode_param(k), encode_param(v)))
                .collect::<Vec<_>>()
                .join("&");
            format!("?{joined}")
        }
    }
    fn hash(&self) -> String {
        match &self.fragment {
            Some(fragment) if !fragment.is_empty() => format!("#{fragment}"),
            _ => String::new(),
        }
    }
    fn render(&self) -> String {
        let origin = if self.absolute { &self.origin } else { "" };
        format!("{origin}{}{}{}", self.pathname, self.search(), self.hash())
    }
}

fn scheme_of(value: &str) -> Option<usize> {
    let colon = value.find(':')?;
    let scheme = &value[..colon];
    let mut chars = scheme.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return None,
    }
    if scheme
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        Some(colon)
    } else {
        None
    }
}

fn hostname_of(authority: &str) -> String {
    let host = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(rest) = host.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(host).to_owned();
    }
    host.split(':').next().unwrap_or(host).to_owned()
}

fn parse_url(href: &str) -> Option<Url> {
    let (before_fragment, fragment) = match href.split_once('#') {
        Some((before, frag)) => (before, Some(frag.to_owned())),
        None => (href, None),
    };
    let (path_head, query) = match before_fragment.split_once('?') {
        Some((path, query)) => (path.replace('\\', "/"), query),
        None => (before_fragment.replace('\\', "/"), ""),
    };
    let params = parse_params(query);
    let base_origin = "https://routes.invalid".to_owned();
    let (absolute, origin, hostname, pathname) = if let Some(colon) = scheme_of(&path_head) {
        let scheme = path_head[..colon].to_ascii_lowercase();
        let rest = &path_head[colon + 1..];
        if let Some(after) = rest.strip_prefix("//") {
            let (authority, path) = match after.find('/') {
                Some(idx) => (&after[..idx], &after[idx..]),
                None => (after, "/"),
            };
            let host = hostname_of(authority).to_ascii_lowercase();
            let origin = format!("{scheme}://{}", authority.to_ascii_lowercase());
            (
                matches!(scheme.as_str(), "http" | "https"),
                origin,
                host,
                normalize_path(path),
            )
        } else {
            // Same-special-scheme reference against the https base.
            let merged = if rest.starts_with('/') {
                rest.to_owned()
            } else {
                format!("/{rest}")
            };
            (
                false,
                base_origin,
                "routes.invalid".into(),
                normalize_path(&merged),
            )
        }
    } else if let Some(after) = path_head.strip_prefix("//") {
        let (authority, path) = match after.find('/') {
            Some(idx) => (&after[..idx], &after[idx..]),
            None => (after, "/"),
        };
        (
            false,
            format!("https://{}", authority.to_ascii_lowercase()),
            hostname_of(authority).to_ascii_lowercase(),
            normalize_path(path),
        )
    } else if path_head.starts_with('/') {
        (
            false,
            base_origin,
            "routes.invalid".into(),
            normalize_path(&path_head),
        )
    } else if path_head.is_empty() {
        (false, base_origin, "routes.invalid".into(), "/".into())
    } else {
        (
            false,
            base_origin,
            "routes.invalid".into(),
            normalize_path(&format!("/{path_head}")),
        )
    };
    Some(Url {
        absolute,
        origin,
        hostname,
        pathname,
        params,
        fragment,
    })
}

fn scope_end(segments: &[&str], start: usize) -> Option<usize> {
    match segments.get(start).copied() {
        Some("holding") => Some(start + 1),
        Some("branches") => {
            let id = segments.get(start + 1)?;
            if id.is_empty() {
                return None;
            }
            let mut end = start + 2;
            if segments.get(end).copied() == Some("departments") {
                let dept = segments.get(end + 1)?;
                if dept.is_empty() {
                    return None;
                }
                end += 2;
            }
            Some(end)
        }
        Some("departments") => {
            let id = segments.get(start + 1)?;
            if id.is_empty() {
                return None;
            }
            Some(start + 2)
        }
        _ => None,
    }
}

fn tail_ok(segments: &[&str], end: usize, tabs: &[&str]) -> bool {
    match segments.get(end..) {
        None => false,
        Some([]) | Some([""]) => true,
        Some([tab]) => tabs.contains(tab),
        Some(_) => false,
    }
}

/// Front-desk/standalone base match (`front` and `standalone` regexes).
fn front_base(pathname: &str) -> Option<String> {
    let segments: Vec<&str> = pathname.split('/').collect();
    // /front/<seg>/<seg>/(pos|pms)/<scope>[/<tab>]
    if segments.first().copied() == Some("") && segments.get(1).copied() == Some("front") {
        let a = segments.get(2).copied().unwrap_or("");
        let b = segments.get(3).copied().unwrap_or("");
        let kind = segments.get(4).copied().unwrap_or("");
        if !a.is_empty()
            && !b.is_empty()
            && matches!(kind, "pos" | "pms")
            && let Some(end) = scope_end(&segments, 5)
            && tail_ok(
                &segments,
                end,
                &["sale", "kitchen", "shifts", "history", "today", "dashboard"],
            )
        {
            return Some(segments[..end].join("/"));
        }
    }
    // /<seg>/<seg>/<scope>[/<tab>]
    let a = segments.get(1).copied().unwrap_or("");
    let b = segments.get(2).copied().unwrap_or("");
    if !a.is_empty()
        && !b.is_empty()
        && let Some(end) = scope_end(&segments, 3)
        && tail_ok(&segments, end, &["sale", "kitchen", "shifts", "history"])
    {
        return Some(segments[..end].join("/"));
    }
    None
}

fn truthy(value: Option<&str>) -> bool {
    value.is_some_and(|v| !v.is_empty())
}

/// Native port of `canonicalUiHref`: normalize newly generated links,
/// including scoped workspaces and retained filters. API resources and
/// command contracts keep their owner paths.
pub fn canonical_ui_href(href: &str) -> String {
    if href.is_empty() || href.starts_with("/api/") || href.starts_with('#') {
        return href.to_owned();
    }
    let absolute = href.starts_with("http://") || href.starts_with("https://");
    let Some(mut url) = parse_url(href) else {
        return href.to_owned();
    };
    if absolute
        && !(url.hostname == "jesadakorn.com"
            || url.hostname.ends_with(".jesadakorn.com")
            || url.hostname == "localhost"
            || url.hostname == "127.0.0.1")
    {
        return href.to_owned();
    }
    if let Some(base) = front_base(&url.pathname)
        && let Some(tab) = pget(&url.params, "tab").map(str::to_owned)
        && ["sale", "kitchen", "shifts", "history"].contains(&tab.as_str())
    {
        url.pathname = format!("{base}/{tab}");
        pdelete(&mut url.params, "tab");
        return url.render();
    }
    if url.pathname == "/platform" || url.pathname.starts_with("/platform/") {
        let path = url
            .pathname
            .strip_prefix("/platform")
            .unwrap_or("")
            .strip_prefix('/')
            .unwrap_or(url.pathname.strip_prefix("/platform").unwrap_or(""));
        let platform_path = if path == "home" || path.is_empty() {
            String::new()
        } else if path == "billing/usage" {
            "usage".into()
        } else if let Some(rest) = path.strip_prefix("billing") {
            format!("billing{rest}")
        } else {
            path.to_owned()
        };
        let origin = if url.absolute { &url.origin } else { "" };
        let separator = if platform_path.is_empty() { "" } else { "/" };
        let target = format!(
            "{origin}/holdings/erpx/erpx-management{separator}{platform_path}{}{}",
            url.search(),
            url.hash()
        );
        return canonical_ui_href(&target);
    }
    let Some((base, parts_path)) = workspace_parts(&url.pathname) else {
        return href.to_owned();
    };
    if parts_path.is_empty() {
        return href.to_owned();
    }
    if talent_hire_source_entry(&parts_path) || talent_candidate_privacy_entry(&parts_path) {
        return href.to_owned();
    }
    let portal_path = route_path(&parts_path);
    if support_ticket_portal_entry(&portal_path) {
        url.pathname = format!("{base}/{portal_path}");
        return url.render();
    }
    if let Some(section_capture) = parts_path
        .strip_prefix("people-organization/people/users-access")
        .and_then(|rest| match rest {
            "" => Some(None),
            "/users" => Some(Some("users")),
            "/organizations" => Some(Some("organizations")),
            "/teams" => Some(Some("teams")),
            "/roles" => Some(Some("roles")),
            _ => None,
        })
    {
        let requested = section_capture
            .map(str::to_owned)
            .or_else(|| pget(&url.params, "section").map(str::to_owned));
        let section = match requested.as_deref() {
            Some("users" | "roles" | "organizations" | "teams") => requested.unwrap(),
            _ => "users".to_owned(),
        };
        url.pathname = format!(
            "{base}/{}",
            match section.as_str() {
                "users" => "administration/technology/resources/accounts".to_owned(),
                "roles" => "administration/technology/settings/roles".to_owned(),
                other => format!("people-organization/people/external/{other}"),
            }
        );
        pdelete(&mut url.params, "view");
        pdelete(&mut url.params, "section");
        return url.render();
    }
    let exact = destination_for_path(&parts_path);
    let source = exact
        .map(|item| item.source.to_owned())
        .unwrap_or_else(|| source_path(&parts_path));
    let order_view: Option<&str> = if parts_path.starts_with("purchasing/orders/")
        || parts_path.starts_with("customers-sales/sales/documents/quote/")
        || parts_path.starts_with("customers-sales/sales/documents/sales/")
    {
        if parts_path.starts_with("purchasing/orders") {
            Some("purchase")
        } else if parts_path.ends_with("/quote") {
            Some("quote")
        } else {
            Some("sales")
        }
    } else {
        None
    };
    let mut query = QueryMap {
        entries: Vec::new(),
    };
    if let Some(item) = exact {
        for (key, value) in &item.selection {
            query.set(key, value.clone());
        }
    }
    for (key, value) in &url.params {
        query.set(key, value.clone());
    }
    if let Some(view) = order_view {
        query.set("view", view.to_owned());
    }
    if source == "work"
        && matches!(
            query.get("new"),
            Some("task" | "expense" | "purchase_request")
        )
    {
        let new = query.get("new").unwrap().to_owned();
        let route = match new.as_str() {
            "task" => "projects-routines/tasks/new",
            "expense" => "finance/documents/expenses/new",
            _ => "services/desk/new",
        };
        url.pathname = format!("{base}/{route}");
        if new == "purchase_request" {
            pset(&mut url.params, "kind", "purchase");
        }
        for key in ["new", "view", "queue", "type", "responsibility"] {
            pdelete(&mut url.params, key);
        }
        return url.render();
    }
    if source == "people" && truthy(query.get("new")) {
        query.set("view", "internal".into());
        if query.get("status").is_none() {
            query.set("status", "current".into());
        }
    }
    if source == "legal" && truthy(query.get("new")) && query.get("kind").is_none() {
        query.set("kind", "request".into());
    }
    if source == "sales"
        && query.get("view") == Some("documents")
        && truthy(query.get("new"))
        && query.get("type").is_none()
    {
        query.set("type", "sales".into());
    }
    if source == "finance/invoices" && truthy(query.get("new")) && query.get("kind").is_none() {
        query.set("kind", "receivable".into());
    }
    if source == "finance/sales" && query.get("new") == Some("invoice") {
        query.set("tab", "invoices".into());
    }
    if source == "people" && query.get("view") == Some("users") {
        let section = match query.get("section") {
            Some("users" | "roles" | "organizations" | "teams") => {
                query.get("section").unwrap().to_owned()
            }
            _ => "users".to_owned(),
        };
        url.pathname = format!(
            "{base}/{}",
            match section.as_str() {
                "users" => "administration/technology/resources/accounts".to_owned(),
                "roles" => "administration/technology/settings/roles".to_owned(),
                other => format!("people-organization/people/external/{other}"),
            }
        );
        pdelete(&mut url.params, "view");
        pdelete(&mut url.params, "section");
        return url.render();
    }
    let iam_section: Option<String> = if let Some(rest) = parts_path.strip_prefix("iam/") {
        Some(rest.to_owned())
    } else if parts_path == "iam" {
        Some("overview".into())
    } else if source == "people/settings"
        && matches!(
            query.get("section"),
            Some("attributes" | "roles" | "matrix" | "groups" | "reviews" | "connections")
        )
    {
        query.get("section").map(str::to_owned)
    } else {
        None
    };
    if let Some(section) = iam_section {
        if section == "my-access" {
            return "/my-access".into();
        }
        let normalized = if section == "mappings" {
            "groups"
        } else {
            section.as_str()
        };
        let route = if matches!(normalized, "overview" | "users") {
            "administration/technology/resources/accounts".to_owned()
        } else {
            format!(
                "administration/technology/{}/{normalized}",
                if normalized == "connections" {
                    "directory"
                } else {
                    "settings"
                }
            )
        };
        url.pathname = format!("{base}/{route}");
        for key in ["section", "view", "tab"] {
            pdelete(&mut url.params, key);
        }
        return url.render();
    }
    if source == "people"
        && (matches!(query.get("panel"), Some("schedule" | "move" | "settings"))
            || query.get("view") == Some("payroll"))
    {
        let route = match query.get("panel") {
            Some("schedule") => "people-organization/people/roster",
            Some("move") => "people-organization/people/move",
            Some("settings") => "people-organization/people/hr-settings",
            _ => "people-organization/people/payroll/dashboard",
        };
        url.pathname = format!("{base}/{route}");
        pdelete(&mut url.params, "panel");
        pdelete(&mut url.params, "view");
        return url.render();
    }
    if source == "work" && query.get("view").is_none() && truthy(query.get("queue")) {
        let queue = query.get("queue").unwrap().to_owned();
        let view = match queue.as_str() {
            "all" => "all",
            "completed" => "completed",
            "waiting" => "waiting",
            _ => "actions",
        };
        query.set("view", view.into());
    }
    if has_prefix(PARENT_LABELS, &parts_path).is_some()
        && !url.params.iter().any(|(key, _)| {
            [
                "view",
                "section",
                "tab",
                "step",
                "mode",
                "preset",
                "record",
                "sale",
                "periodId",
                "detailKind",
                "queue",
            ]
            .contains(&key.as_str())
        })
    {
        return href.to_owned();
    }
    let options: Vec<&Destination> = destinations()
        .iter()
        .filter(|item| {
            item.source == source
                && (source != "people"
                    || query.get("view").is_some()
                    || item
                        .selection
                        .iter()
                        .find(|(key, _)| *key == "view")
                        .map(|(_, value)| value.as_str())
                        != Some("unclassified"))
        })
        .collect();
    let selection_matches = |item: &Destination| {
        item.selection
            .iter()
            .all(|(key, value)| query.get(key) == Some(value.as_str()))
    };
    let mut selected: Option<&Destination> = None;
    for item in options.iter().filter(|item| selection_matches(item)) {
        if selected.is_none_or(|current| item.selection.len() > current.selection.len()) {
            selected = Some(item);
        }
    }
    let mut selected_parent: Option<String> = None;
    if selected.is_none() && !options.is_empty() {
        let partial: Vec<&Destination> = options
            .iter()
            .filter(|item| {
                item.selection.iter().all(|(key, value)| {
                    query.get(key).is_none() || query.get(key) == Some(value.as_str())
                })
            })
            .copied()
            .collect();
        if !partial.is_empty() {
            let missing = |item: &Destination| {
                item.selection
                    .iter()
                    .filter(|(key, _)| query.get(key).is_none())
                    .count()
            };
            let min_missing = partial.iter().map(|item| missing(item)).min().unwrap_or(0);
            let winners: Vec<&Destination> = partial
                .iter()
                .filter(|item| missing(item) == min_missing)
                .copied()
                .collect();
            if winners.len() == 1 {
                selected = Some(winners[0]);
            } else if !winners.is_empty() {
                let mut segments: Vec<&str> = winners[0].path.split('/').collect();
                while !segments.is_empty()
                    && !winners
                        .iter()
                        .all(|item| item.path.starts_with(&format!("{}/", segments.join("/"))))
                {
                    segments.pop();
                }
                if !segments.is_empty() {
                    selected_parent = Some(segments.join("/"));
                }
            }
        }
    }
    let mut path: String = selected
        .map(|item| item.path.clone())
        .or(selected_parent.clone())
        .unwrap_or_else(|| route_path(&source));
    let record_kind: Option<&'static str> = if source == "legal" && truthy(query.get("record")) {
        Some("legal")
    } else if source == "pos" && truthy(query.get("sale")) {
        Some("pos_sale")
    } else if source == "finance/close" && truthy(query.get("periodId")) {
        Some("finance_period")
    } else {
        None
    };
    if let Some(kind) = record_kind {
        let id = query
            .get("record")
            .or_else(|| query.get("sale"))
            .or_else(|| query.get("periodId"))
            .unwrap_or("")
            .to_owned();
        let section = query
            .get("section")
            .map(str::to_owned)
            .unwrap_or_else(|| "overview".into());
        path = format!(
            "{}/{section}",
            record_base_path(kind, &query).replacen(":id", &encode_uri_component(&id), 1)
        );
        for key in ["record", "sale", "periodId", "section", "kind", "tab"] {
            pdelete(&mut url.params, key);
        }
    } else if exact.is_none()
        && options.is_empty()
        && selected_parent.is_none()
        && !ROUTE_PREFIXES.iter().any(|(key, _)| *key == source)
    {
        for (kind, definition) in RECORD_ROUTES {
            if definition.contains('?') || *kind == "work_flow" {
                continue;
            }
            let old_prefix = definition.split(":id").next().unwrap_or("");
            let new_full = record_base_path(kind, &query);
            let new_prefix = new_full.split(":id").next().unwrap_or("");
            let rest: &str = if source.starts_with(old_prefix) {
                &source[old_prefix.len()..]
            } else if parts_path.starts_with(new_prefix) {
                &parts_path[new_prefix.len()..]
            } else {
                ""
            };
            let segments: Vec<&str> = rest.split('/').collect();
            let id = segments.first().copied().unwrap_or("");
            let section = segments.get(1).copied();
            if !id.is_empty()
                && segments.len() <= 2
                && ![
                    "new", "current", "archived", "settings", "history", "runs", "drafts",
                ]
                .contains(&id)
            {
                let next = if *kind == "project" {
                    query
                        .get("view")
                        .map(str::to_owned)
                        .or_else(|| section.map(str::to_owned))
                        .unwrap_or_else(|| "overview".into())
                } else if *kind == "person" {
                    query
                        .get("tab")
                        .map(str::to_owned)
                        .or_else(|| section.map(str::to_owned))
                        .unwrap_or_else(|| "profile".into())
                } else {
                    section
                        .map(str::to_owned)
                        .unwrap_or_else(|| default_record_section(kind).into())
                };
                path = format!("{new_prefix}{id}/{next}");
                if *kind == "order" {
                    for key in ["view", "kind", "type"] {
                        pdelete(&mut url.params, key);
                    }
                }
                if *kind == "project" {
                    pdelete(&mut url.params, "view");
                    pdelete(&mut url.params, "section");
                }
                if *kind == "person" {
                    pdelete(&mut url.params, "tab");
                    pdelete(&mut url.params, "section");
                }
                break;
            }
        }
    }
    let explorer_kinds = [
        "person",
        "position",
        "department",
        "team",
        "branch",
        "company",
        "level",
        "unassigned",
    ];
    let explorer_kind = explorer_kinds
        .iter()
        .find(|kind| truthy(query.get(kind)))
        .copied();
    if source == "people"
        && !matches!(
            query.get("view"),
            Some("external" | "unclassified" | "users")
        )
        && explorer_kind.is_some()
        && !truthy(query.get("new"))
        && !truthy(query.get("panel"))
    {
        let kind = explorer_kind.unwrap();
        let value = query.get(kind).unwrap().to_owned();
        let section = query
            .get("tab")
            .or_else(|| query.get("section"))
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if kind == "person" {
                    "profile".into()
                } else {
                    "overview".into()
                }
            })
            .to_lowercase()
            .replace(' ', "-");
        path = format!(
            "people-organization/people/directory/{kind}/{}/{section}",
            encode_uri_component(&value)
        );
        for key in explorer_kinds.iter().chain(["tab", "section"].iter()) {
            pdelete(&mut url.params, key);
        }
    }
    if source == "technology"
        && query.get("view") == Some("organization")
        && let Some(kind) = explorer_kind
    {
        let value = query.get(kind).unwrap().to_owned();
        let section = if query.get("section") == Some("operations") {
            "delivery".to_owned()
        } else {
            query
                .get("section")
                .map(str::to_owned)
                .unwrap_or_else(|| "policies".into())
        };
        path = format!(
            "administration/technology/organization/{kind}/{}/{section}",
            encode_uri_component(&value)
        );
        for key in explorer_kinds.iter().chain(["section", "detail"].iter()) {
            pdelete(&mut url.params, key);
        }
    }
    if truthy(query.get("detailKind")) && truthy(query.get("detailId")) && record_kind.is_none() {
        let detail_kind = query.get("detailKind").unwrap().to_owned();
        let detail_id = query.get("detailId").unwrap().to_owned();
        let collection = exact
            .map(|item| item.path.clone())
            .or_else(|| selected.map(|item| item.path.clone()))
            .unwrap_or_else(|| path.clone());
        path = if RECORD_ROUTES.iter().any(|(kind, _)| *kind == detail_kind) {
            let section = query
                .get("detailSection")
                .map(str::to_owned)
                .unwrap_or_else(|| default_record_section(&detail_kind).into());
            format!(
                "{}/{}",
                record_base_path(&detail_kind, &query).replacen(
                    ":id",
                    &encode_uri_component(&detail_id),
                    1
                ),
                section
            )
        } else {
            format!(
                "{collection}/records/{}/{}/overview",
                encode_uri_component(&detail_kind),
                encode_uri_component(&detail_id)
            )
        };
        for key in [
            "detailKind",
            "detailId",
            "detailArgs",
            "detailMode",
            "detailPage",
        ] {
            pdelete(&mut url.params, key);
        }
    }
    let mut selection_keys: Vec<&str> = Vec::new();
    for item in &options {
        for (key, _) in &item.selection {
            if !selection_keys.contains(key) {
                selection_keys.push(key);
            }
        }
    }
    for key in selection_keys {
        if source == "people"
            && matches!(query.get("view"), Some("external" | "unclassified"))
            && key == "status"
        {
            continue;
        }
        pdelete(&mut url.params, key);
    }
    url.pathname = format!("{base}/{path}");
    url.render()
}

fn word_chars(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `^(?:href|\w*Href|\w*_href)$` with JS `\w` = `[A-Za-z0-9_]`.
fn is_destination_key(key: &str) -> bool {
    key == "href"
        || key
            .strip_suffix("Href")
            .is_some_and(|prefix| prefix.is_empty() || word_chars(prefix))
        || key
            .strip_suffix("_href")
            .is_some_and(|prefix| prefix.is_empty() || word_chars(prefix))
}

fn js_slice_from(value: &str, units: usize) -> String {
    let mut skipped = 0usize;
    let mut out = String::new();
    for ch in value.chars() {
        if skipped >= units {
            out.push(ch);
        } else {
            skipped += ch.len_utf16();
        }
    }
    out
}

/// Native port of `canonicalDestinationLink`. Relative legacy source paths
/// are normalized through the workspace scope; API URLs stay intact.
pub fn canonical_destination_link(href: &str) -> String {
    if href.starts_with("/api/") {
        return href.to_owned();
    }
    if href.starts_with("/holdings/")
        || href.starts_with("/platform")
        || href.starts_with("http:")
        || href.starts_with("https:")
    {
        return canonical_ui_href(href);
    }
    let source = href
        .get(1..)
        .unwrap_or("")
        .split(['?', '#'])
        .next()
        .unwrap_or("");
    let prefixed = ROUTE_PREFIXES
        .iter()
        .any(|(key, _)| source == *key || source.starts_with(&format!("{key}/")));
    let scoped = [
        "work",
        "calendar",
        "inbox",
        "sales",
        "customers",
        "knowledge",
        "pos",
        "pms",
    ]
    .contains(&source);
    if !href.starts_with('/') || (!prefixed && !scoped) {
        return href.to_owned();
    }
    let base = "/holdings/__route_scope";
    let normalized = canonical_ui_href(&format!("{base}{href}"));
    js_slice_from(&normalized, base.encode_utf16().count())
}

/// Recursive `canonicalDestinationLinks`: only destination fields change;
/// command payload shapes and API URLs stay intact.
pub fn canonical_destination_links(value: &mut Value) {
    match value {
        Value::Array(items) => {
            for item in items {
                canonical_destination_links(item);
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if is_destination_key(key)
                    && let Value::String(href) = item
                {
                    *href = canonical_destination_link(href);
                } else {
                    canonical_destination_links(item);
                }
            }
        }
        _ => {}
    }
}

/// Decorates a `{data: ...}` response envelope (the retained routes' shape).
pub fn canonical_envelope(data: Value) -> Value {
    let mut value = Value::Object(Map::from_iter([("data".to_owned(), data)]));
    canonical_destination_links(&mut value);
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn destination_key_matches_the_ts_regex() {
        for key in [
            "href",
            "primaryHref",
            "details_href",
            "xHref",
            "Href",
            "_href",
        ] {
            assert!(is_destination_key(key), "{key}");
        }
        for key in ["hrefValue", "referral", "other_href_value"] {
            assert!(!is_destination_key(key), "{key}");
        }
    }

    #[test]
    fn registry_tables_are_populated() {
        // Counts mirror the TS registry (`destinations`, `routePrefixes`,
        // `parentLabels`, `recordRoutes`) at transcription time.
        assert_eq!(destinations().len(), 238);
        assert_eq!(ROUTE_PREFIXES.len(), 94);
        assert_eq!(PARENT_LABELS.len(), 48);
        assert_eq!(RECORD_ROUTES.len(), 126);
        assert!(
            destinations()
                .iter()
                .any(|d| d.path == "pms/settings" && d.source == "pms/settings")
        );
        assert_eq!(
            has_prefix(ROUTE_PREFIXES, "marketing"),
            Some("customers-sales/marketing")
        );
        assert_eq!(
            has_prefix(RECORD_ROUTES, "order"),
            Some("commerce/orders/:id")
        );
        assert_eq!(
            route_path("people/payroll/runs/r1"),
            "people-organization/people/payroll/runs/r1"
        );
    }

    #[test]
    fn api_and_unknown_links_are_untouched() {
        assert_eq!(
            canonical_destination_link("/api/public/booking/acme/catalog"),
            "/api/public/booking/acme/catalog"
        );
        assert_eq!(canonical_destination_link("/work/routing"), "/work/routing");
        assert_eq!(canonical_destination_link("relative/path"), "relative/path");
        assert_eq!(
            canonical_destination_link("https://example.com/work"),
            "https://example.com/work"
        );
        assert_eq!(
            canonical_destination_link("https://acme.jesadakorn.com/work?view=actions"),
            "https://acme.jesadakorn.com/work?view=actions"
        );
    }

    #[test]
    fn relative_work_and_sales_views_select_destinations() {
        assert_eq!(
            canonical_destination_link("/work?view=actions"),
            "/work/actions"
        );
        assert_eq!(
            canonical_destination_link("/sales?view=documents&type=quote"),
            "/customers-sales/sales/documents/quote"
        );
    }

    #[test]
    fn holding_scoped_links_keep_unrelated_query() {
        assert_eq!(
            canonical_destination_link("/holdings/acme/work?view=actions&keep=1"),
            "/holdings/acme/work/actions?keep=1"
        );
    }

    #[test]
    fn record_routes_gain_the_default_section() {
        assert_eq!(
            canonical_destination_link("/support/ticket-1"),
            "/customers-sales/customers/service/cases/ticket-1/overview"
        );
        assert_eq!(
            canonical_destination_link("/people/payroll/runs/r1"),
            "/people-organization/people/payroll/runs/r1/overview"
        );
        assert_eq!(
            canonical_ui_href("/holdings/acme/commerce/orders/o-1"),
            "/holdings/acme/customers-sales/sales/documents/sales/o-1/overview"
        );
    }

    #[test]
    fn record_kind_query_selects_the_record_path() {
        assert_eq!(
            canonical_ui_href("/holdings/acme/finance/accounting/close?periodId=2026-08"),
            "/holdings/acme/finance/accounting/close/2026-08/overview"
        );
        assert_eq!(
            canonical_ui_href("/holdings/acme/work?detailKind=person&detailId=p-9"),
            "/holdings/acme/people-organization/people/directory/p-9/profile"
        );
    }

    #[test]
    fn people_explorer_query_builds_the_directory_path() {
        assert_eq!(
            canonical_ui_href("/holdings/acme/people?person=p-1&tab=pay"),
            "/holdings/acme/people-organization/people/directory/person/p-1/pay"
        );
    }

    #[test]
    fn front_tab_and_platform_branches_normalize() {
        assert_eq!(
            canonical_ui_href("/front/acme/main/pms/branches/b1?tab=sale&x=1"),
            "/front/acme/main/pms/branches/b1/sale?x=1"
        );
        assert_eq!(
            canonical_destination_link("/platform/billing"),
            "/holdings/erpx/erpx-management/billing"
        );
    }

    #[test]
    fn support_portal_and_talent_entries_keep_owner_paths() {
        assert_eq!(
            canonical_ui_href("/holdings/acme/support/ticket-portal/binding-1"),
            "/holdings/acme/customers-sales/customers/service/portal/binding-1"
        );
        assert_eq!(
            canonical_ui_href("/holdings/acme/people-organization/people/hire-handoffs/h-1"),
            "/holdings/acme/people-organization/people/hire-handoffs/h-1"
        );
    }

    #[test]
    fn only_destination_fields_change_recursively() {
        let mut value = json!({
            "data": {
                "items": [{"href": "/work?view=actions", "title": "Work", "details_href": "/api/x"}],
                "nestedHref": {"href": "/sales?view=documents&type=sales"},
                "count": 3
            }
        });
        canonical_destination_links(&mut value);
        assert_eq!(value["data"]["items"][0]["href"], "/work/actions");
        assert_eq!(value["data"]["items"][0]["title"], "Work");
        assert_eq!(value["data"]["items"][0]["details_href"], "/api/x");
        assert_eq!(
            value["data"]["nestedHref"]["href"],
            "/customers-sales/sales/documents/sales"
        );
        assert_eq!(value["data"]["count"], 3);
    }

    #[test]
    fn envelope_has_exactly_the_data_key() {
        assert_eq!(
            canonical_envelope(json!({"href": "/work?view=waiting"})),
            json!({"data": {"href": "/work/waiting"}})
        );
    }
}
