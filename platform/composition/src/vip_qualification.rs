use crate::pos_events::SettledSaleEvent;
use crate::vip_reward::{
    QualifiedVipRule, VipActor, VipQualificationFuture, VipRewardQualificationPort,
};
use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState,
};
use erpx_agent_server::public::workspace_revision::WorkspaceDocument;
use erpx_crm_server::public::vip_reward::{RewardError, RewardGrant};
use std::collections::BTreeSet;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn bounded(value: &str) -> bool {
    value.trim() == value
        && !value.trim().is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

fn unpadded(value: &str) -> bool {
    value.trim() == value
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PublishedVipRule {
    company_id: String,
    branch_id: Option<String>,
    rule_id: String,
    rule_revision: i64,
    currency: String,
    min_total_minor: i64,
}

impl PublishedVipRule {
    pub(crate) fn from_published_workspace(
        menu: Option<&MenuDefinition>,
        document: Option<&WorkspaceDocument>,
        approved: &BTreeSet<String>,
        branch_id: Option<String>,
        rule_id: &str,
        currency: &str,
        min_total_minor: i64,
    ) -> Result<Option<Self>, RewardError> {
        if !bounded(rule_id)
            || !bounded(currency)
            || min_total_minor <= 0
            || branch_id.as_deref().is_some_and(|branch| !bounded(branch))
        {
            return Err(RewardError::Invalid);
        }
        let (Some(menu), Some(document)) = (menu, document) else {
            return Ok(None);
        };
        if menu.state != MenuDefinitionState::Published
            || !(1..=MAX_SAFE).contains(&menu.version)
            || !bounded(&menu.id)
            || !bounded(&menu.company_id)
            || document.state != MenuDefinitionState::Published
            || !(1..=MAX_SAFE).contains(&document.version)
            || !bounded(&document.id)
            || document.company_id != menu.company_id
            || document.menu_id != menu.id
        {
            return Ok(None);
        }
        let fields = ApprovedFields::new(approved.iter().cloned());
        if fields.len() != approved.len()
            || menu.validate_approved(&fields).is_err()
            || document
                .validate_for_version(menu, &fields, document.version)
                .is_err()
        {
            return Ok(None);
        }
        Ok(Some(Self {
            company_id: menu.company_id.clone(),
            branch_id,
            rule_id: rule_id.to_owned(),
            rule_revision: document.version,
            currency: currency.to_owned(),
            min_total_minor,
        }))
    }
}

pub(crate) struct TrustedVipQualification {
    rule: Option<PublishedVipRule>,
    settled: SettledSaleEvent,
}

impl TrustedVipQualification {
    pub(crate) fn new(rule: Option<PublishedVipRule>, settled: SettledSaleEvent) -> Self {
        Self { rule, settled }
    }

    fn qualifies(&self, actor: &VipActor, reward: &RewardGrant) -> bool {
        let Some(rule) = &self.rule else {
            return false;
        };
        let branch_scope = rule.branch_id.as_deref().is_none_or(|branch| branch == reward.branch_id)
            && (actor.org_wide || actor.branch_id.as_deref() == Some(reward.branch_id.as_str()));
        reward.validate().is_ok()
            && [
                reward.company_id.as_str(),
                reward.branch_id.as_str(),
                reward.sale_id.as_str(),
                reward.party_id.as_str(),
                reward.rule_id.as_str(),
                reward.graph_run_id.as_str(),
                reward.approval_id.as_str(),
                reward.manager_id.as_str(),
                reward.currency.as_str(),
            ]
            .iter()
            .all(|&value| unpadded(value))
            && bounded(&actor.user_id)
            && bounded(&actor.company_id)
            && actor.user_id == reward.manager_id
            && actor.company_id == reward.company_id
            && rule.company_id == reward.company_id
            && self.settled.company_id == reward.company_id
            && !blank(&self.settled.number)
            && unpadded(&self.settled.number)
            && !blank(&self.settled.business_date)
            && unpadded(&self.settled.business_date)
            && !blank(&self.settled.branch_id)
            && self.settled.branch_id == reward.branch_id
            && branch_scope
            && self.settled.sale_id == reward.sale_id
            && self.settled.version == reward.sale_version
            && self.settled.reward_party() == Ok(reward.party_id.as_str())
            && self.settled.currency == reward.currency
            && rule.currency == reward.currency
            && self.settled.total_minor == reward.total_minor
            && reward.total_minor > 0
            && reward.total_minor >= rule.min_total_minor
            && rule.rule_id == reward.rule_id
            && rule.rule_revision == reward.rule_revision
    }
}

impl VipRewardQualificationPort for TrustedVipQualification {
    fn qualify<'a>(
        &'a mut self,
        actor: &'a VipActor,
        reward: &'a RewardGrant,
    ) -> VipQualificationFuture<'a> {
        Box::pin(async move {
            Ok(self.qualifies(actor, reward).then(|| {
                let rule = self.rule.as_ref().expect("qualifies requires a rule");
                QualifiedVipRule {
                    rule_id: rule.rule_id.clone(),
                    rule_revision: rule.rule_revision,
                }
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_agent_server::public::supplementary_menu::{
        MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use erpx_agent_server::public::workspace_revision::{
        DocumentNode, NodePropValue, PageDocument,
    };
    use std::collections::BTreeMap;
    use std::task::{Context, Poll, Waker};

    fn approved() -> BTreeSet<String> {
        ["vip.reward_note".to_owned()].into_iter().collect()
    }

    fn menu(state: MenuDefinitionState) -> MenuDefinition {
        MenuDefinition {
            id: "menu-vip-reward".to_owned(),
            company_id: "company-1".to_owned(),
            title: "VIP rewards".to_owned(),
            version: 2,
            state,
            storage: MenuStorageBinding {
                collection: "ext_vip_rewards".to_owned(),
            },
            fields: vec![MenuField {
                name: "note".to_owned(),
                label: "Note".to_owned(),
                kind: MenuFieldKind::Text,
                required: false,
                validation: None,
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: "vip.reward_note".to_owned(),
            }],
        }
    }

    fn document(state: MenuDefinitionState, version: i64) -> WorkspaceDocument {
        let mut leaf = DocumentNode {
            id: "node-note".to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some("note".to_owned()),
            label: Some("Note".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        leaf.props
            .insert("field".to_owned(), NodePropValue::Text("note".to_owned()));
        leaf.props
            .insert("label".to_owned(), NodePropValue::Text("Note".to_owned()));
        leaf.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        let section = DocumentNode {
            id: "node-main".to_owned(),
            component: "section".to_owned(),
            field: None,
            label: Some("Main".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: vec![leaf],
        };
        WorkspaceDocument {
            id: "workspace-vip".to_owned(),
            company_id: "company-1".to_owned(),
            title: "VIP rewards".to_owned(),
            version,
            state,
            menu_id: "menu-vip-reward".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Rewards".to_owned(),
                route: "ext/vip-rewards".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn published_rule() -> Option<PublishedVipRule> {
        PublishedVipRule::from_published_workspace(
            Some(&menu(MenuDefinitionState::Published)),
            Some(&document(MenuDefinitionState::Published, 2)),
            &approved(),
            Some("branch-1".to_owned()),
            "rule-1",
            "THB",
            12_500,
        )
        .expect("published rule input is valid")
    }

    fn reward() -> RewardGrant {
        RewardGrant {
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            sale_id: "sale-1".to_owned(),
            party_id: "party-1".to_owned(),
            rule_id: "rule-1".to_owned(),
            graph_run_id: "graph-run-1".to_owned(),
            approval_id: "approval-1".to_owned(),
            manager_id: "manager-1".to_owned(),
            currency: "THB".to_owned(),
            sale_version: 1,
            rule_revision: 2,
            total_minor: 12_500,
        }
    }

    fn settled() -> SettledSaleEvent {
        SettledSaleEvent {
            sale_id: "sale-1".to_owned(),
            company_id: "company-1".to_owned(),
            number: "S-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            business_date: "2026-12-22".to_owned(),
            currency: "THB".to_owned(),
            total_minor: 12_500,
            party_id: Some("party-1".to_owned()),
            version: 1,
        }
    }

    fn actor() -> VipActor {
        VipActor {
            user_id: "manager-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            org_wide: false,
        }
    }

    fn qualify(
        port: &mut TrustedVipQualification,
        actor: &VipActor,
        reward: &RewardGrant,
    ) -> Result<Option<QualifiedVipRule>, RewardError> {
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = port.qualify(actor, reward);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("qualification future must be ready"),
        }
    }

    fn trusted() -> TrustedVipQualification {
        TrustedVipQualification::new(published_rule(), settled())
    }

    #[test]
    fn exact_threshold_and_current_revision_qualify() {
        let mut port = trusted();
        assert_eq!(
            qualify(&mut port, &actor(), &reward()),
            Ok(Some(QualifiedVipRule {
                rule_id: "rule-1".to_owned(),
                rule_revision: 2,
            }))
        );
    }

    #[test]
    fn missing_or_unpublished_configuration_fails_closed() {
        let published_menu = menu(MenuDefinitionState::Published);
        let published_doc = document(MenuDefinitionState::Published, 2);
        let load = |menu: Option<&MenuDefinition>,
                    document: Option<&WorkspaceDocument>,
                    approved: &BTreeSet<String>| {
            PublishedVipRule::from_published_workspace(
                menu,
                document,
                approved,
                Some("branch-1".to_owned()),
                "rule-1",
                "THB",
                12_500,
            )
        };
        assert_eq!(load(None, Some(&published_doc), &approved()), Ok(None));
        assert_eq!(load(Some(&published_menu), None, &approved()), Ok(None));
        for state in [MenuDefinitionState::Draft, MenuDefinitionState::Disabled] {
            assert_eq!(
                load(Some(&menu(state)), Some(&published_doc), &approved()),
                Ok(None)
            );
            assert_eq!(
                load(
                    Some(&published_menu),
                    Some(&document(state, 2)),
                    &approved()
                ),
                Ok(None)
            );
        }
        assert_eq!(
            load(
                Some(&published_menu),
                Some(&document(MenuDefinitionState::Published, 0)),
                &approved()
            ),
            Ok(None)
        );
        let mut foreign_doc = published_doc.clone();
        foreign_doc.company_id = "company-2".to_owned();
        assert_eq!(
            load(Some(&published_menu), Some(&foreign_doc), &approved()),
            Ok(None)
        );
        let mut foreign_menu_doc = published_doc.clone();
        foreign_menu_doc.menu_id = "menu-other".to_owned();
        assert_eq!(
            load(Some(&published_menu), Some(&foreign_menu_doc), &approved()),
            Ok(None)
        );
        assert_eq!(
            load(Some(&published_menu), Some(&published_doc), &BTreeSet::new()),
            Ok(None)
        );
        let mut port = TrustedVipQualification::new(None, settled());
        assert_eq!(qualify(&mut port, &actor(), &reward()), Ok(None));
    }

    #[test]
    fn invalid_rule_input_is_rejected() {
        let published_menu = menu(MenuDefinitionState::Published);
        let published_doc = document(MenuDefinitionState::Published, 2);
        for (rule_id, currency, min_total) in [
            ("", "THB", 1),
            ("rule-1", "", 1),
            ("rule-1", "THB", 0),
            ("rule-1", "THB", -1),
            ("ru\u{1}le-1", "THB", 1),
        ] {
            assert_eq!(
                PublishedVipRule::from_published_workspace(
                    Some(&published_menu),
                    Some(&published_doc),
                    &approved(),
                    None,
                    rule_id,
                    currency,
                    min_total,
                ),
                Err(RewardError::Invalid)
            );
        }
        assert_eq!(
            PublishedVipRule::from_published_workspace(
                Some(&published_menu),
                Some(&published_doc),
                &approved(),
                Some("  ".to_owned()),
                "rule-1",
                "THB",
                1,
            ),
            Err(RewardError::Invalid)
        );
        for rule_id in ["x".repeat(201), "\u{1f980}".repeat(101)] {
            assert_eq!(
                PublishedVipRule::from_published_workspace(
                    Some(&published_menu),
                    Some(&published_doc),
                    &approved(),
                    None,
                    &rule_id,
                    "THB",
                    1,
                ),
                Err(RewardError::Invalid)
            );
        }
        for rule_id in ["x".repeat(181), "\u{1f980}".repeat(100)] {
            assert!(matches!(
                PublishedVipRule::from_published_workspace(
                    Some(&published_menu),
                    Some(&published_doc),
                    &approved(),
                    None,
                    &rule_id,
                    "THB",
                    1,
                ),
                Ok(Some(_))
            ));
        }
    }

    #[test]
    fn unsafe_menu_or_document_version_is_unpublished() {
        let mut unsafe_menu = menu(MenuDefinitionState::Published);
        unsafe_menu.version = MAX_SAFE + 1;
        assert_eq!(
            PublishedVipRule::from_published_workspace(
                Some(&unsafe_menu),
                Some(&document(MenuDefinitionState::Published, 2)),
                &approved(),
                None,
                "rule-1",
                "THB",
                1,
            ),
            Ok(None)
        );
        assert_eq!(
            PublishedVipRule::from_published_workspace(
                Some(&menu(MenuDefinitionState::Published)),
                Some(&document(MenuDefinitionState::Published, MAX_SAFE + 1)),
                &approved(),
                None,
                "rule-1",
                "THB",
                1,
            ),
            Ok(None)
        );
    }

    #[test]
    fn incomplete_settled_event_is_denied() {
        for mutate in [
            (|e: &mut SettledSaleEvent| e.number = String::new()) as fn(&mut SettledSaleEvent),
            (|e: &mut SettledSaleEvent| e.business_date = "  ".to_owned())
                as fn(&mut SettledSaleEvent),
        ] {
            let mut incomplete = settled();
            mutate(&mut incomplete);
            let mut port = TrustedVipQualification::new(published_rule(), incomplete);
            assert_eq!(qualify(&mut port, &actor(), &reward()), Ok(None));
        }
    }

    #[test]
    fn mismatched_company_branch_sale_and_party_are_denied() {
        let mut port = trusted();
        let mut foreign_company = actor();
        foreign_company.company_id = "company-2".to_owned();
        assert_eq!(qualify(&mut port, &foreign_company, &reward()), Ok(None));

        let mut non_manager = actor();
        non_manager.user_id = "cashier-1".to_owned();
        assert_eq!(qualify(&mut port, &non_manager, &reward()), Ok(None));

        let mut overlong_actor = actor();
        overlong_actor.user_id = "m".repeat(201);
        assert_eq!(qualify(&mut port, &overlong_actor, &reward()), Ok(None));

        let mut foreign_branch = actor();
        foreign_branch.branch_id = Some("branch-2".to_owned());
        assert_eq!(qualify(&mut port, &foreign_branch, &reward()), Ok(None));

        let mut unscoped = actor();
        unscoped.branch_id = None;
        assert_eq!(qualify(&mut port, &unscoped, &reward()), Ok(None));

        let mut other_rule_branch = TrustedVipQualification::new(
            PublishedVipRule::from_published_workspace(
                Some(&menu(MenuDefinitionState::Published)),
                Some(&document(MenuDefinitionState::Published, 2)),
                &approved(),
                Some("branch-2".to_owned()),
                "rule-1",
                "THB",
                12_500,
            )
            .expect("published rule input is valid"),
            settled(),
        );
        assert_eq!(
            qualify(&mut other_rule_branch, &actor(), &reward()),
            Ok(None)
        );

        let mut reward = reward();
        reward.sale_id = "sale-2".to_owned();
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));

        let mut reward = self::reward();
        reward.party_id = "party-2".to_owned();
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));

        let mut no_party = settled();
        no_party.party_id = None;
        let mut port = TrustedVipQualification::new(published_rule(), no_party);
        assert_eq!(qualify(&mut port, &actor(), &self::reward()), Ok(None));

        let mut reward = self::reward();
        reward.branch_id = String::new();
        let mut port = trusted();
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));
    }

    #[test]
    fn mismatched_currency_amount_version_and_revision_are_denied() {
        let mut port = trusted();
        let mut reward = reward();
        reward.currency = "USD".to_owned();
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));

        let mut reward = self::reward();
        reward.total_minor = 12_499;
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));

        let mut above_threshold = PublishedVipRule::from_published_workspace(
            Some(&menu(MenuDefinitionState::Published)),
            Some(&document(MenuDefinitionState::Published, 2)),
            &approved(),
            Some("branch-1".to_owned()),
            "rule-1",
            "THB",
            12_501,
        )
        .expect("published rule input is valid");
        let mut strict = TrustedVipQualification::new(above_threshold, settled());
        assert_eq!(qualify(&mut strict, &actor(), &self::reward()), Ok(None));

        let mut reward = self::reward();
        reward.sale_version = 2;
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));

        let mut reward = self::reward();
        reward.rule_revision = 1;
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));

        let mut reward = self::reward();
        reward.rule_id = "rule-2".to_owned();
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));

        let mut reward = self::reward();
        reward.total_minor = 0;
        assert_eq!(qualify(&mut port, &actor(), &reward), Ok(None));
    }

    #[test]
    fn org_wide_actor_and_company_wide_rule_qualify() {
        let company_wide = PublishedVipRule::from_published_workspace(
            Some(&menu(MenuDefinitionState::Published)),
            Some(&document(MenuDefinitionState::Published, 2)),
            &approved(),
            None,
            "rule-1",
            "THB",
            12_500,
        )
        .expect("published rule input is valid");
        let mut port = TrustedVipQualification::new(company_wide, settled());
        let mut org_wide = actor();
        org_wide.branch_id = None;
        org_wide.org_wide = true;
        assert_eq!(
            qualify(&mut port, &org_wide, &reward()),
            Ok(Some(QualifiedVipRule {
                rule_id: "rule-1".to_owned(),
                rule_revision: 2,
            }))
        );
    }

    #[test]
    fn padded_reward_identifiers_are_denied() {
        let mut port = trusted();
        for mutate in [
            (|r: &mut RewardGrant| r.company_id = " company-1".to_owned())
                as fn(&mut RewardGrant),
            (|r: &mut RewardGrant| r.branch_id = "branch-1 ".to_owned())
                as fn(&mut RewardGrant),
            (|r: &mut RewardGrant| r.sale_id = " sale-1".to_owned())
                as fn(&mut RewardGrant),
            (|r: &mut RewardGrant| r.party_id = "party-1 ".to_owned())
                as fn(&mut RewardGrant),
            (|r: &mut RewardGrant| r.rule_id = " rule-1".to_owned())
                as fn(&mut RewardGrant),
            (|r: &mut RewardGrant| r.graph_run_id = " graph-run-1".to_owned())
                as fn(&mut RewardGrant),
            (|r: &mut RewardGrant| r.approval_id = "approval-1 ".to_owned())
                as fn(&mut RewardGrant),
            (|r: &mut RewardGrant| r.manager_id = " manager-1".to_owned())
                as fn(&mut RewardGrant),
            (|r: &mut RewardGrant| r.currency = "THB ".to_owned())
                as fn(&mut RewardGrant),
        ] {
            let mut padded = reward();
            mutate(&mut padded);
            assert_eq!(qualify(&mut port, &actor(), &padded), Ok(None));
        }
        let mut padded_settled = settled();
        padded_settled.sale_id = " sale-1".to_owned();
        let mut padded_sale_port = TrustedVipQualification::new(published_rule(), padded_settled);
        let mut padded_reward = reward();
        padded_reward.sale_id = " sale-1".to_owned();
        assert_eq!(
            qualify(&mut padded_sale_port, &actor(), &padded_reward),
            Ok(None)
        );
    }

    #[test]
    fn padded_rule_input_is_rejected_and_unpublished() {
        let published_menu = menu(MenuDefinitionState::Published);
        let published_doc = document(MenuDefinitionState::Published, 2);
        for (rule_id, currency, branch_id) in [
            (" rule-1", "THB", None),
            ("rule-1 ", "THB", None),
            ("rule-1", " THB", None),
            ("rule-1", "THB ", None),
            ("rule-1", "THB", Some(" branch-1".to_owned())),
        ] {
            assert_eq!(
                PublishedVipRule::from_published_workspace(
                    Some(&published_menu),
                    Some(&published_doc),
                    &approved(),
                    branch_id,
                    rule_id,
                    currency,
                    1,
                ),
                Err(RewardError::Invalid)
            );
        }
        let mut padded_menu = published_menu.clone();
        padded_menu.company_id = " company-1".to_owned();
        let mut padded_doc = published_doc.clone();
        padded_doc.company_id = " company-1".to_owned();
        assert_eq!(
            PublishedVipRule::from_published_workspace(
                Some(&padded_menu),
                Some(&padded_doc),
                &approved(),
                None,
                "rule-1",
                "THB",
                1,
            ),
            Ok(None)
        );
        let mut padded_doc = published_doc;
        padded_doc.id = " workspace-vip".to_owned();
        assert_eq!(
            PublishedVipRule::from_published_workspace(
                Some(&published_menu),
                Some(&padded_doc),
                &approved(),
                None,
                "rule-1",
                "THB",
                1,
            ),
            Ok(None)
        );
    }

    #[test]
    fn foreign_company_rule_and_future_revision_are_denied() {
        let mut foreign_menu = menu(MenuDefinitionState::Published);
        foreign_menu.company_id = "company-2".to_owned();
        let mut foreign_doc = document(MenuDefinitionState::Published, 2);
        foreign_doc.company_id = "company-2".to_owned();
        let foreign_rule = PublishedVipRule::from_published_workspace(
            Some(&foreign_menu),
            Some(&foreign_doc),
            &approved(),
            Some("branch-1".to_owned()),
            "rule-1",
            "THB",
            12_500,
        )
        .expect("published rule input is valid");
        let mut foreign = TrustedVipQualification::new(foreign_rule, settled());
        assert_eq!(qualify(&mut foreign, &actor(), &reward()), Ok(None));

        let mut port = trusted();
        let mut future = reward();
        future.rule_revision = 3;
        assert_eq!(qualify(&mut port, &actor(), &future), Ok(None));
    }
}
