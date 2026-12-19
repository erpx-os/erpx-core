use std::collections::BTreeMap;
use std::fmt;

pub const MAX_SAFE: i64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillingError {
    InvalidInput,
    Overflow,
}

impl BillingError {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidInput => "AI_BILLING_ATTRIBUTION_INVALID_INPUT",
            Self::Overflow => "AI_BILLING_ATTRIBUTION_OVERFLOW",
        }
    }
}

impl fmt::Display for BillingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for BillingError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProviderClass {
    Community,
    ErpxAi,
    Byok,
    Local,
}

impl ProviderClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Community => "community",
            Self::ErpxAi => "erpx_ai",
            Self::Byok => "byok",
            Self::Local => "local",
        }
    }

    pub fn parse(value: &str) -> Result<Self, BillingError> {
        match value {
            "community" => Ok(Self::Community),
            "erpx_ai" | "erpx-ai" | "erpx" => Ok(Self::ErpxAi),
            "byok" => Ok(Self::Byok),
            "local" => Ok(Self::Local),
            _ => Err(BillingError::InvalidInput),
        }
    }

    pub fn is_erpx_ai(self) -> bool {
        matches!(self, Self::ErpxAi)
    }
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

pub fn validate_tenant_id(value: &str) -> Result<(), BillingError> {
    if bounded(value, 120) {
        Ok(())
    } else {
        Err(BillingError::InvalidInput)
    }
}

fn in_range(value: i64) -> bool {
    (0..=MAX_SAFE).contains(&value)
}

fn checked_add(a: i64, b: i64) -> Result<i64, BillingError> {
    let sum = a.checked_add(b).ok_or(BillingError::Overflow)?;
    if !in_range(sum) {
        return Err(BillingError::Overflow);
    }
    Ok(sum)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageRecord {
    pub extension_id: String,
    pub provider: String,
    pub provider_class: ProviderClass,
    pub feature: String,
    pub succeeded: bool,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub units: BTreeMap<String, i64>,
    pub verified_cost_satang: i64,
    pub rated_charge_satang: i64,
    pub reconciled: bool,
}

impl UsageRecord {
    pub fn validate(&self) -> Result<(), BillingError> {
        if !bounded(&self.extension_id, 180)
            || !bounded(&self.provider, 120)
            || !bounded(&self.feature, 120)
            || !in_range(self.input_tokens)
            || !in_range(self.output_tokens)
            || !in_range(self.verified_cost_satang)
            || !in_range(self.rated_charge_satang)
            || self
                .units
                .iter()
                .any(|(key, value)| !bounded(key, 80) || !in_range(*value))
        {
            return Err(BillingError::InvalidInput);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalRecord {
    pub extension_id: String,
    pub provider: String,
    pub provider_class: ProviderClass,
    pub requests: i64,
    pub passed: i64,
}

impl EvalRecord {
    pub fn validate(&self) -> Result<(), BillingError> {
        if !bounded(&self.extension_id, 180)
            || !bounded(&self.provider, 120)
            || !in_range(self.requests)
            || !in_range(self.passed)
            || self.passed > self.requests
        {
            return Err(BillingError::InvalidInput);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub requests: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub units: BTreeMap<String, i64>,
    pub verified_cost_satang: i64,
    pub rated_charge_satang: i64,
    pub unverified_erpx_cost_satang: i64,
    pub eval_requests: i64,
    pub eval_passed: i64,
}

impl Totals {
    fn add(&mut self, other: &Totals) -> Result<(), BillingError> {
        self.requests = checked_add(self.requests, other.requests)?;
        self.succeeded = checked_add(self.succeeded, other.succeeded)?;
        self.failed = checked_add(self.failed, other.failed)?;
        self.input_tokens = checked_add(self.input_tokens, other.input_tokens)?;
        self.output_tokens = checked_add(self.output_tokens, other.output_tokens)?;
        self.verified_cost_satang =
            checked_add(self.verified_cost_satang, other.verified_cost_satang)?;
        self.rated_charge_satang =
            checked_add(self.rated_charge_satang, other.rated_charge_satang)?;
        self.unverified_erpx_cost_satang = checked_add(
            self.unverified_erpx_cost_satang,
            other.unverified_erpx_cost_satang,
        )?;
        self.eval_requests = checked_add(self.eval_requests, other.eval_requests)?;
        self.eval_passed = checked_add(self.eval_passed, other.eval_passed)?;
        for (key, value) in &other.units {
            let entry = self.units.entry(key.clone()).or_insert(0);
            *entry = checked_add(*entry, *value)?;
        }
        Ok(())
    }

    fn add_usage(&mut self, record: &UsageRecord) -> Result<(), BillingError> {
        self.requests = checked_add(self.requests, 1)?;
        if record.succeeded {
            self.succeeded = checked_add(self.succeeded, 1)?;
        } else {
            self.failed = checked_add(self.failed, 1)?;
        }
        self.input_tokens = checked_add(self.input_tokens, record.input_tokens)?;
        self.output_tokens = checked_add(self.output_tokens, record.output_tokens)?;
        for (key, value) in &record.units {
            let entry = self.units.entry(key.clone()).or_insert(0);
            *entry = checked_add(*entry, *value)?;
        }
        if record.provider_class.is_erpx_ai() {
            if record.succeeded && record.reconciled {
                self.verified_cost_satang =
                    checked_add(self.verified_cost_satang, record.verified_cost_satang)?;
                self.rated_charge_satang =
                    checked_add(self.rated_charge_satang, record.rated_charge_satang)?;
            } else {
                self.unverified_erpx_cost_satang = checked_add(
                    self.unverified_erpx_cost_satang,
                    record.verified_cost_satang,
                )?;
            }
        }
        Ok(())
    }

    fn add_eval(&mut self, record: &EvalRecord) -> Result<(), BillingError> {
        self.eval_requests = checked_add(self.eval_requests, record.requests)?;
        self.eval_passed = checked_add(self.eval_passed, record.passed)?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionProviderAttribution {
    pub extension_id: String,
    pub provider: String,
    pub provider_class: ProviderClass,
    pub totals: Totals,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionAttribution {
    pub extension_id: String,
    pub totals: Totals,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderAttribution {
    pub provider: String,
    pub provider_class: ProviderClass,
    pub totals: Totals,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderClassAttribution {
    pub provider_class: ProviderClass,
    pub totals: Totals,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BillingAttribution {
    pub by_extension_provider: Vec<ExtensionProviderAttribution>,
    pub by_extension: Vec<ExtensionAttribution>,
    pub by_provider: Vec<ProviderAttribution>,
    pub by_provider_class: Vec<ProviderClassAttribution>,
    pub total: Totals,
}

type Key = (String, String, ProviderClass);

pub fn attribute_usage(
    usage: &[UsageRecord],
    evals: &[EvalRecord],
) -> Result<BillingAttribution, BillingError> {
    let mut grouped: BTreeMap<Key, Totals> = BTreeMap::new();
    for record in usage {
        record.validate()?;
        let key = (
            record.extension_id.clone(),
            record.provider.clone(),
            record.provider_class,
        );
        grouped.entry(key).or_default().add_usage(record)?;
    }
    for record in evals {
        record.validate()?;
        let key = (
            record.extension_id.clone(),
            record.provider.clone(),
            record.provider_class,
        );
        grouped.entry(key).or_default().add_eval(record)?;
    }
    finish(grouped)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementRecord {
    pub provider: String,
    pub provider_class: ProviderClass,
    pub reference: String,
    pub total_cost_satang: i64,
}

impl StatementRecord {
    pub fn validate(&self) -> Result<(), BillingError> {
        if !bounded(&self.provider, 120)
            || !bounded(&self.reference, 180)
            || !in_range(self.total_cost_satang)
        {
            return Err(BillingError::InvalidInput);
        }
        Ok(())
    }
}

pub fn attribute_reconciled(
    usage: &[UsageRecord],
    evals: &[EvalRecord],
    statements: &[StatementRecord],
) -> Result<BillingAttribution, BillingError> {
    for statement in statements {
        statement.validate()?;
    }
    for record in usage {
        record.validate()?;
    }
    let mut totals: BTreeMap<(String, ProviderClass), i64> = BTreeMap::new();
    for statement in statements {
        let entry = totals
            .entry((statement.provider.clone(), statement.provider_class))
            .or_insert(0);
        *entry = checked_add(*entry, statement.total_cost_satang)?;
    }
    let mut flagged: BTreeMap<(String, ProviderClass), i64> = BTreeMap::new();
    for record in usage {
        if record.provider_class.is_erpx_ai() && record.succeeded && record.reconciled {
            let entry = flagged
                .entry((record.provider.clone(), record.provider_class))
                .or_insert(0);
            *entry = checked_add(*entry, record.verified_cost_satang)?;
        }
    }
    let adjusted: Vec<UsageRecord> = usage
        .iter()
        .map(|record| {
            let mut record = record.clone();
            if record.provider_class.is_erpx_ai() {
                let key = (record.provider.clone(), record.provider_class);
                let reconciles =
                    flagged.get(&key).is_some() && totals.get(&key) == flagged.get(&key);
                if !reconciles {
                    record.reconciled = false;
                }
            }
            record
        })
        .collect();
    attribute_usage(&adjusted, evals)
}

fn finish(grouped: BTreeMap<Key, Totals>) -> Result<BillingAttribution, BillingError> {
    let mut by_extension: BTreeMap<String, Totals> = BTreeMap::new();
    let mut by_provider: BTreeMap<(String, ProviderClass), Totals> = BTreeMap::new();
    let mut by_class: BTreeMap<ProviderClass, Totals> = BTreeMap::new();
    let mut total = Totals::default();
    for ((extension_id, provider, provider_class), totals) in &grouped {
        by_extension
            .entry(extension_id.clone())
            .or_default()
            .add(totals)?;
        by_provider
            .entry((provider.clone(), *provider_class))
            .or_default()
            .add(totals)?;
        by_class.entry(*provider_class).or_default().add(totals)?;
        total.add(totals)?;
    }
    Ok(BillingAttribution {
        by_extension_provider: grouped
            .into_iter()
            .map(|((extension_id, provider, provider_class), totals)| {
                ExtensionProviderAttribution {
                    extension_id,
                    provider,
                    provider_class,
                    totals,
                }
            })
            .collect(),
        by_extension: by_extension
            .into_iter()
            .map(|(extension_id, totals)| ExtensionAttribution {
                extension_id,
                totals,
            })
            .collect(),
        by_provider: by_provider
            .into_iter()
            .map(|((provider, provider_class), totals)| ProviderAttribution {
                provider,
                provider_class,
                totals,
            })
            .collect(),
        by_provider_class: by_class
            .into_iter()
            .map(|(provider_class, totals)| ProviderClassAttribution {
                provider_class,
                totals,
            })
            .collect(),
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn rec(
        extension_id: &str,
        provider: &str,
        provider_class: ProviderClass,
        succeeded: bool,
        input_tokens: i64,
        output_tokens: i64,
        verified_cost_satang: i64,
        rated_charge_satang: i64,
        reconciled: bool,
        units: &[(&str, i64)],
    ) -> UsageRecord {
        UsageRecord {
            extension_id: extension_id.into(),
            provider: provider.into(),
            provider_class,
            feature: "menu-generation".into(),
            succeeded,
            input_tokens,
            output_tokens,
            units: units.iter().map(|(k, v)| ((*k).into(), *v)).collect(),
            verified_cost_satang,
            rated_charge_satang,
            reconciled,
        }
    }

    fn eval(
        extension_id: &str,
        provider: &str,
        provider_class: ProviderClass,
        requests: i64,
        passed: i64,
    ) -> EvalRecord {
        EvalRecord {
            extension_id: extension_id.into(),
            provider: provider.into(),
            provider_class,
            requests,
            passed,
        }
    }

    fn fixture() -> (Vec<UsageRecord>, Vec<EvalRecord>) {
        (
            vec![
                rec(
                    "ext-a",
                    "prov-erpx",
                    ProviderClass::ErpxAi,
                    true,
                    100,
                    50,
                    1_000,
                    1_100,
                    true,
                    &[("images", 2)],
                ),
                rec(
                    "ext-a",
                    "prov-erpx",
                    ProviderClass::ErpxAi,
                    true,
                    10,
                    5,
                    400,
                    440,
                    false,
                    &[("images", 1)],
                ),
                rec(
                    "ext-a",
                    "prov-erpx",
                    ProviderClass::ErpxAi,
                    false,
                    20,
                    0,
                    300,
                    330,
                    true,
                    &[],
                ),
                rec(
                    "ext-a",
                    "prov-byok",
                    ProviderClass::Byok,
                    true,
                    30,
                    10,
                    999,
                    999,
                    true,
                    &[("requests", 1)],
                ),
                rec(
                    "ext-a",
                    "prov-local",
                    ProviderClass::Local,
                    true,
                    40,
                    20,
                    888,
                    888,
                    true,
                    &[("requests", 1)],
                ),
                rec(
                    "ext-a",
                    "prov-community",
                    ProviderClass::Community,
                    true,
                    50,
                    25,
                    777,
                    777,
                    true,
                    &[("requests", 1)],
                ),
                rec(
                    "ext-b",
                    "prov-erpx",
                    ProviderClass::ErpxAi,
                    true,
                    10,
                    10,
                    2_000,
                    2_200,
                    true,
                    &[("images", 3)],
                ),
            ],
            vec![
                eval("ext-a", "prov-erpx", ProviderClass::ErpxAi, 10, 8),
                eval("ext-c", "prov-local", ProviderClass::Local, 3, 1),
            ],
        )
    }

    #[test]
    fn provider_class_labels_round_trip() {
        for (class, label) in [
            (ProviderClass::Community, "community"),
            (ProviderClass::ErpxAi, "erpx_ai"),
            (ProviderClass::Byok, "byok"),
            (ProviderClass::Local, "local"),
        ] {
            assert_eq!(class.as_str(), label);
            assert_eq!(ProviderClass::parse(label).unwrap(), class);
        }
        assert_eq!(ProviderClass::parse("erpx").unwrap(), ProviderClass::ErpxAi);
        assert_eq!(
            ProviderClass::parse("erpx-ai").unwrap(),
            ProviderClass::ErpxAi
        );
        assert_eq!(
            ProviderClass::parse("unknown").unwrap_err(),
            BillingError::InvalidInput
        );
        assert!(ProviderClass::ErpxAi.is_erpx_ai());
        assert!(!ProviderClass::Community.is_erpx_ai());
        assert!(!ProviderClass::Byok.is_erpx_ai());
        assert!(!ProviderClass::Local.is_erpx_ai());
    }

    #[test]
    fn totals_per_extension_attribute_only_reconciled_erpx_cost() {
        let (usage, evals) = fixture();
        let out = attribute_usage(&usage, &evals).unwrap();
        let ext_a = out
            .by_extension
            .iter()
            .find(|row| row.extension_id == "ext-a")
            .unwrap();
        assert_eq!(ext_a.totals.requests, 6);
        assert_eq!(ext_a.totals.succeeded, 5);
        assert_eq!(ext_a.totals.failed, 1);
        assert_eq!(ext_a.totals.input_tokens, 250);
        assert_eq!(ext_a.totals.output_tokens, 110);
        assert_eq!(ext_a.totals.units.get("images"), Some(&3));
        assert_eq!(ext_a.totals.units.get("requests"), Some(&3));
        assert_eq!(ext_a.totals.verified_cost_satang, 1_000);
        assert_eq!(ext_a.totals.rated_charge_satang, 1_100);
        assert_eq!(ext_a.totals.unverified_erpx_cost_satang, 700);
        assert_eq!(ext_a.totals.eval_requests, 10);
        assert_eq!(ext_a.totals.eval_passed, 8);
        let ext_b = out
            .by_extension
            .iter()
            .find(|row| row.extension_id == "ext-b")
            .unwrap();
        assert_eq!(ext_b.totals.verified_cost_satang, 2_000);
        assert_eq!(ext_b.totals.rated_charge_satang, 2_200);
        assert_eq!(ext_b.totals.unverified_erpx_cost_satang, 0);
    }

    #[test]
    fn totals_per_provider_class_separate_community_erpx_byok_local() {
        let (usage, evals) = fixture();
        let out = attribute_usage(&usage, &evals).unwrap();
        let classes: Vec<ProviderClass> = out
            .by_provider_class
            .iter()
            .map(|row| row.provider_class)
            .collect();
        assert_eq!(
            classes,
            vec![
                ProviderClass::Community,
                ProviderClass::ErpxAi,
                ProviderClass::Byok,
                ProviderClass::Local
            ]
        );
        let by_class = |class: ProviderClass| {
            out.by_provider_class
                .iter()
                .find(|row| row.provider_class == class)
                .unwrap()
                .totals
                .clone()
        };
        let community = by_class(ProviderClass::Community);
        assert_eq!(community.requests, 1);
        assert_eq!(community.verified_cost_satang, 0);
        assert_eq!(community.rated_charge_satang, 0);
        let erpx = by_class(ProviderClass::ErpxAi);
        assert_eq!(erpx.requests, 4);
        assert_eq!(erpx.verified_cost_satang, 3_000);
        assert_eq!(erpx.rated_charge_satang, 3_300);
        assert_eq!(erpx.unverified_erpx_cost_satang, 700);
        let byok = by_class(ProviderClass::Byok);
        assert_eq!(byok.requests, 1);
        assert_eq!(byok.verified_cost_satang, 0);
        assert_eq!(byok.rated_charge_satang, 0);
        assert_eq!(byok.unverified_erpx_cost_satang, 0);
        let local = by_class(ProviderClass::Local);
        assert_eq!(local.requests, 1);
        assert_eq!(local.verified_cost_satang, 0);
        assert_eq!(local.rated_charge_satang, 0);
        assert_eq!(local.eval_requests, 3);
        assert_eq!(local.eval_passed, 1);
    }

    #[test]
    fn totals_per_provider_and_extension_provider_are_grouped_and_sorted() {
        let (usage, evals) = fixture();
        let out = attribute_usage(&usage, &evals).unwrap();
        assert_eq!(out.by_extension_provider.len(), 6);
        let first = &out.by_extension_provider[0];
        assert_eq!(first.extension_id, "ext-a");
        assert_eq!(first.provider, "prov-byok");
        let last = out.by_extension_provider.last().unwrap();
        assert_eq!(last.extension_id, "ext-c");
        assert_eq!(last.provider, "prov-local");
        assert_eq!(last.totals.requests, 0);
        assert_eq!(last.totals.eval_requests, 3);
        let erpx_provider = out
            .by_provider
            .iter()
            .find(|row| row.provider == "prov-erpx")
            .unwrap();
        assert_eq!(erpx_provider.provider_class, ProviderClass::ErpxAi);
        assert_eq!(erpx_provider.totals.requests, 4);
        assert_eq!(erpx_provider.totals.verified_cost_satang, 3_000);
        assert_eq!(out.total.requests, 7);
        assert_eq!(out.total.succeeded, 6);
        assert_eq!(out.total.failed, 1);
        assert_eq!(out.total.verified_cost_satang, 3_000);
        assert_eq!(out.total.rated_charge_satang, 3_300);
        assert_eq!(out.total.unverified_erpx_cost_satang, 700);
        assert_eq!(out.total.eval_requests, 13);
        assert_eq!(out.total.eval_passed, 9);
    }

    #[test]
    fn input_order_does_not_change_attribution() {
        let (mut usage, mut evals) = fixture();
        let forward = attribute_usage(&usage, &evals).unwrap();
        usage.reverse();
        evals.reverse();
        let reversed = crate::public::billing::attribute_usage(&usage, &evals).unwrap();
        assert_eq!(forward, reversed);
    }

    #[test]
    fn empty_input_yields_zero_totals() {
        let out = attribute_usage(&[], &[]).unwrap();
        assert!(out.by_extension_provider.is_empty());
        assert!(out.by_extension.is_empty());
        assert!(out.by_provider.is_empty());
        assert!(out.by_provider_class.is_empty());
        assert_eq!(out.total, Totals::default());
    }

    #[test]
    fn invalid_and_overflowing_records_are_rejected() {
        let mut bad = rec(
            "ext-a",
            "prov-erpx",
            ProviderClass::ErpxAi,
            true,
            -1,
            0,
            0,
            0,
            true,
            &[],
        );
        assert_eq!(
            attribute_usage(std::slice::from_ref(&bad), &[]).unwrap_err(),
            BillingError::InvalidInput
        );
        bad.extension_id = "  ".into();
        bad.input_tokens = 0;
        assert_eq!(
            attribute_usage(std::slice::from_ref(&bad), &[])
                .unwrap_err()
                .code(),
            "AI_BILLING_ATTRIBUTION_INVALID_INPUT"
        );
        let bad_eval = eval("ext-a", "prov-erpx", ProviderClass::ErpxAi, 1, 2);
        assert_eq!(
            attribute_usage(&[], &[bad_eval]).unwrap_err(),
            BillingError::InvalidInput
        );
        let big = vec![
            rec(
                "ext-a",
                "prov-erpx",
                ProviderClass::ErpxAi,
                true,
                MAX_SAFE,
                0,
                0,
                0,
                true,
                &[],
            ),
            rec(
                "ext-a",
                "prov-erpx",
                ProviderClass::ErpxAi,
                true,
                MAX_SAFE,
                0,
                0,
                0,
                true,
                &[],
            ),
        ];
        assert_eq!(
            attribute_usage(&big, &[]).unwrap_err(),
            BillingError::Overflow
        );
    }

    fn stmt(provider: &str, provider_class: ProviderClass, reference: &str, total: i64) -> StatementRecord {
        StatementRecord {
            provider: provider.into(),
            provider_class,
            reference: reference.into(),
            total_cost_satang: total,
        }
    }

    #[test]
    fn complete_statement_keeps_verified_and_rated_amounts() {
        let (usage, evals) = fixture();
        let statements = vec![stmt("prov-erpx", ProviderClass::ErpxAi, "stmt-2026-11", 3_000)];
        let reconciled = attribute_reconciled(&usage, &evals, &statements).unwrap();
        let direct = attribute_usage(&usage, &evals).unwrap();
        assert_eq!(reconciled, direct);
        assert_eq!(reconciled.total.verified_cost_satang, 3_000);
        assert_eq!(reconciled.total.rated_charge_satang, 3_300);
        assert_eq!(reconciled.total.unverified_erpx_cost_satang, 700);
    }

    #[test]
    fn missing_statement_moves_flagged_cost_to_unverified() {
        let (usage, evals) = fixture();
        let out = attribute_reconciled(&usage, &evals, &[]).unwrap();
        assert_eq!(out.total.requests, 7);
        assert_eq!(out.total.verified_cost_satang, 0);
        assert_eq!(out.total.rated_charge_satang, 0);
        assert_eq!(out.total.unverified_erpx_cost_satang, 3_700);
        let erpx = out
            .by_provider_class
            .iter()
            .find(|row| row.provider_class == ProviderClass::ErpxAi)
            .unwrap();
        assert_eq!(erpx.totals.verified_cost_satang, 0);
        assert_eq!(erpx.totals.unverified_erpx_cost_satang, 3_700);
    }

    #[test]
    fn mismatched_statement_total_blocks_verification() {
        let (usage, evals) = fixture();
        let statements = vec![stmt("prov-erpx", ProviderClass::ErpxAi, "stmt-2026-11", 2_999)];
        let out = attribute_reconciled(&usage, &evals, &statements).unwrap();
        assert_eq!(out.total.verified_cost_satang, 0);
        assert_eq!(out.total.rated_charge_satang, 0);
        assert_eq!(out.total.unverified_erpx_cost_satang, 3_700);
    }

    #[test]
    fn split_statements_summing_to_flagged_total_reconcile() {
        let (usage, evals) = fixture();
        let statements = vec![
            stmt("prov-erpx", ProviderClass::ErpxAi, "stmt-2026-11-a", 1_000),
            stmt("prov-erpx", ProviderClass::ErpxAi, "stmt-2026-11-b", 2_000),
        ];
        let out = attribute_reconciled(&usage, &evals, &statements).unwrap();
        assert_eq!(out.total.verified_cost_satang, 3_000);
        assert_eq!(out.total.rated_charge_satang, 3_300);
    }

    #[test]
    fn statement_for_other_provider_does_not_verify() {
        let (usage, evals) = fixture();
        let statements = vec![stmt("prov-local", ProviderClass::Local, "stmt-local", 3_000)];
        let out = attribute_reconciled(&usage, &evals, &statements).unwrap();
        assert_eq!(out.total.verified_cost_satang, 0);
        assert_eq!(out.total.unverified_erpx_cost_satang, 3_700);
    }

    #[test]
    fn invalid_and_overflowing_statements_are_rejected() {
        let (usage, evals) = fixture();
        let bad = vec![stmt("prov-erpx", ProviderClass::ErpxAi, "stmt-x", -1)];
        assert_eq!(
            attribute_reconciled(&usage, &evals, &bad).unwrap_err(),
            BillingError::InvalidInput
        );
        let bad = vec![stmt("prov-erpx", ProviderClass::ErpxAi, "  ", 3_000)];
        assert_eq!(
            attribute_reconciled(&usage, &evals, &bad).unwrap_err(),
            BillingError::InvalidInput
        );
        let big = vec![
            stmt("prov-erpx", ProviderClass::ErpxAi, "stmt-a", MAX_SAFE),
            stmt("prov-erpx", ProviderClass::ErpxAi, "stmt-b", MAX_SAFE),
        ];
        assert_eq!(
            attribute_reconciled(&usage, &evals, &big).unwrap_err(),
            BillingError::Overflow
        );
    }
}
