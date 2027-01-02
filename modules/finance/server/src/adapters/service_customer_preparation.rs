//! Finance-owned physical customer references and creation delta. Composition
//! retains IAM, both Commercial purchases and the Workflow ledger in this unit.
use super::field_service_customer::unit;
use crate::domain::service_customer_preparation::{ServiceCustomerParty, ServiceCustomerResult};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
#[derive(Clone, PartialEq, Eq)]
struct Image {
    parties: Vec<(String, String)>,
    money: Vec<(String, String)>,
}
#[derive(Clone, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
pub struct ServiceCustomerReference {
    pub id: String,
    pub code: String,
    pub name: String,
    pub currency: String,
}
#[derive(Clone, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
pub struct ServiceCustomerCurrency {
    pub code: String,
    pub name: String,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceCustomerCurrent {
    pub company_id: String,
    pub id: String,
    pub kind: String,
    pub status: String,
    pub code: String,
    pub name: String,
    pub currency: String,
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "SERVICE_CUSTOMER_SOURCE_CHANGED",
        "The original Service customer, Finance reference or receipt changed before completion.",
    )
    .into()
}
async fn reference_images(
    c: &mut PgConnection,
    company: &CompanyId,
    sql: &'static str,
    key: &str,
    bytes: &mut usize,
) -> Result<Vec<(String, String)>, Error> {
    let mut stream = sqlx::query(sql).bind(company.as_str()).fetch(c);
    let mut images = Vec::new();
    while let Some(row) = stream.try_next().await? {
        let image: Option<String> = row.try_get("image")?;
        let image = image.ok_or_else(changed)?;
        *bytes = bytes.checked_add(image.len()).ok_or_else(changed)?;
        if images.len() >= 20000 || *bytes > 16 * 1024 * 1024 {
            return Err(changed());
        }
        images.push((row.try_get(key)?, image));
    }
    Ok(images)
}
async fn capture(c: &mut PgConnection, company: &CompanyId) -> Result<Image, Error> {
    let mut bytes = 0;
    let parties=reference_images(&mut *c,company,"SELECT id,CASE WHEN octet_length(to_jsonb(p)::text)<=65536 THEN to_jsonb(p)::text END image FROM finance_parties p WHERE company_id=$1 ORDER BY id LIMIT 20001 FOR SHARE OF p","id",&mut bytes).await?;
    let mut money=reference_images(&mut *c,company,"SELECT 'settings'::text kind,CASE WHEN octet_length(to_jsonb(s)::text)<=65536 THEN to_jsonb(s)::text END image FROM company_money_settings s WHERE company_id=$1 FOR SHARE OF s","kind",&mut bytes).await?;
    money.extend(reference_images(&mut *c,company,"SELECT 'scale:'||currency kind,CASE WHEN octet_length(to_jsonb(s)::text)<=65536 THEN to_jsonb(s)::text END image FROM company_currency_scales s WHERE company_id=$1 ORDER BY currency LIMIT 20001 FOR SHARE OF s","kind",&mut bytes).await?);
    if money.len() > 20000 {
        return Err(changed());
    }
    money.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Image { parties, money })
}

pub async fn lock_service_customer_sources(c: &mut PgConnection, write: bool) -> Result<(), Error> {
    if !sqlx::Connection::is_in_transaction(c) {
        return Err(changed());
    }
    if write {
        sqlx::query("LOCK TABLE finance_parties IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *c)
            .await?;
    } else {
        sqlx::query("LOCK TABLE finance_parties IN SHARE MODE")
            .execute(&mut *c)
            .await?;
    }
    sqlx::query("LOCK TABLE company_money_settings,company_currency_scales IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}
pub struct CurrentServiceCustomerReferences {
    unit: Unit,
    company: CompanyId,
    image: Image,
}
impl CurrentServiceCustomerReferences {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit || capture(c, &self.company).await? != self.image {
            return Err(changed());
        }
        Ok(())
    }
    /// Canonical database images feed the opaque preparation context digest;
    /// callers expose only the typed reference projection, never these images.
    pub fn context_image(&self) -> Value {
        json!([
            self.image
                .parties
                .iter()
                .map(|(_, s)| s)
                .collect::<Vec<_>>(),
            self.image.money
        ])
    }
    pub fn customers(&self) -> Result<Vec<ServiceCustomerReference>, Error> {
        self.image
            .parties
            .iter()
            .filter_map(|(id, image)| {
                let parsed = serde_json::from_str::<Value>(image).map_err(|_| changed());
                match parsed {
                    Err(e) => Some(Err(e)),
                    Ok(v) if v["kind"] == "customer" && v["status"] == "active" => Some((|| {
                        let string =
                            |key: &str| v[key].as_str().map(str::to_owned).ok_or_else(changed);
                        Ok(ServiceCustomerReference {
                            id: id.clone(),
                            code: string("code")?,
                            name: string("name")?,
                            currency: string("currency")?,
                        })
                    })(
                    )),
                    _ => None,
                }
            })
            .collect()
    }
    /// Current confirmation is intentionally distinct from the immutable
    /// creation receipt, including a later blocked customer or changed label.
    pub fn customer(&self, id: &str) -> Result<Option<ServiceCustomerCurrent>, Error> {
        let Some((_, image)) = self.image.parties.iter().find(|(key, _)| key == id) else {
            return Ok(None);
        };
        let v: Value = serde_json::from_str(image).map_err(|_| changed())?;
        if v["company_id"] != self.company.as_str()
            || v["kind"] != "customer"
            || !matches!(v["status"].as_str(), Some("active" | "blocked"))
        {
            return Err(changed());
        }
        let string = |key: &str| v[key].as_str().map(str::to_owned).ok_or_else(changed);
        Ok(Some(ServiceCustomerCurrent {
            company_id: self.company.as_str().into(),
            id: id.into(),
            kind: "customer".into(),
            status: string("status")?,
            code: string("code")?,
            name: string("name")?,
            currency: string("currency")?,
        }))
    }
    fn configured_scales(&self) -> Result<std::collections::BTreeMap<String, i64>, Error> {
        let mut scales = std::collections::BTreeMap::new();
        for (kind, image) in &self.image.money {
            if kind.starts_with("scale:") {
                let v: Value = serde_json::from_str(image).map_err(|_| changed())?;
                scales.insert(
                    v["currency"].as_str().ok_or_else(changed)?.to_owned(),
                    v["scale"].as_i64().ok_or_else(changed)?,
                );
            }
        }
        Ok(scales)
    }
    pub fn currency_scale(&self, currency: &str) -> Result<u8, Error> {
        let rules =
            super::postgres_journal_facts::embedded_currency_rules().map_err(|_| changed())?;
        let scales = self.configured_scales()?;
        rules
            .scale(currency, scales.get(currency).copied())
            .map_err(|_| {
                BusinessError::invalid(
                    "CURRENCY_SCALE_REQUIRED",
                    "Configure a current ISO currency scale.",
                )
                .into()
            })
    }
    pub fn currencies(&self) -> Result<Vec<ServiceCustomerCurrency>, Error> {
        #[derive(Deserialize)]
        struct Catalogue {
            currencies: Vec<Definition>,
        }
        #[derive(Deserialize)]
        struct Definition {
            code: String,
            name: String,
        }
        let catalogue: Catalogue = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/iso-4217-current.json"
        ))
        .map_err(|_| changed())?;
        let rules =
            super::postgres_journal_facts::embedded_currency_rules().map_err(|_| changed())?;
        let scales = self.configured_scales()?;
        Ok(catalogue
            .currencies
            .into_iter()
            .filter(|d| rules.scale(&d.code, scales.get(&d.code).copied()).ok() == Some(2))
            .map(|d| ServiceCustomerCurrency {
                code: d.code,
                name: d.name,
            })
            .collect())
    }
}
pub async fn read_service_customer_references(
    c: &mut PgConnection,
    company: &CompanyId,
) -> Result<CurrentServiceCustomerReferences, Error> {
    Ok(CurrentServiceCustomerReferences {
        unit: unit(c).await?,
        company: company.clone(),
        image: capture(c, company).await?,
    })
}
pub struct PreparedServiceCustomer {
    before: CurrentServiceCustomerReferences,
    id: String,
    party: ServiceCustomerParty,
    minor: i64,
    now: i64,
}
impl PreparedServiceCustomer {
    pub fn result(&self) -> ServiceCustomerResult {
        ServiceCustomerResult {
            id: self.id.clone(),
            party: self.party.clone(),
            credit_limit_minor: self.minor,
        }
    }
    pub async fn persist(
        self,
        c: &mut PgConnection,
    ) -> Result<RetainedServiceCustomerCreation, Error> {
        self.before.require_current(c).await?;
        let expected = json!({"id":self.id,"company_id":self.before.company.as_str(),"kind":"customer","code":self.party.code,"name":self.party.name,"currency":self.party.currency,"tax_registration":self.party.tax_registration,"payment_terms_days":self.party.payment_terms_days,"credit_limit_minor":self.minor,"status":"active","version":1,"created_at":self.now,"updated_at":self.now,"person_id":null,"phone":null,"address_json":{},"notification_email":null,"notification_consent":"unknown","merged_into_id":null,"merged_at":null,"merged_by":null});
        let expected: String = sqlx::query_scalar(
            "SELECT to_jsonb(jsonb_populate_record(NULL::finance_parties,$1::jsonb))::text",
        )
        .bind(expected.to_string())
        .fetch_one(&mut *c)
        .await?;
        sqlx::query("INSERT INTO finance_parties(id,company_id,kind,code,name,currency,tax_registration,payment_terms_days,credit_limit_minor,created_at,updated_at)VALUES($1,$2,'customer',$3,$4,$5,$6,$7,$8,$9,$9)").bind(&self.id).bind(self.before.company.as_str()).bind(&self.party.code).bind(&self.party.name).bind(&self.party.currency).bind(&self.party.tax_registration).bind(i64::from(self.party.payment_terms_days)).bind(self.minor).bind(self.now).execute(&mut *c).await?;
        let image = capture(c, &self.before.company).await?;
        if image.money != self.before.image.money
            || image
                .parties
                .iter()
                .filter(|(id, _)| id != &self.id)
                .cloned()
                .collect::<Vec<_>>()
                != self.before.image.parties
            || image
                .parties
                .iter()
                .find(|(id, _)| id == &self.id)
                .map(|(_, raw)| raw)
                != Some(&expected)
        {
            return Err(changed());
        }
        let result = self.result();
        let retained = RetainedServiceCustomerCreation {
            unit: self.before.unit,
            company: self.before.company,
            image,
            result,
        };
        retained.require_current(c).await?;
        Ok(retained)
    }
}
pub struct RetainedServiceCustomerCreation {
    unit: Unit,
    company: CompanyId,
    image: Image,
    result: ServiceCustomerResult,
}
impl RetainedServiceCustomerCreation {
    pub fn result(&self) -> &ServiceCustomerResult {
        &self.result
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit || capture(c, &self.company).await? != self.image {
            return Err(changed());
        }
        Ok(())
    }
}
pub fn prepare_service_customer(
    before: CurrentServiceCustomerReferences,
    id: String,
    mut party: ServiceCustomerParty,
    now: i64,
) -> Result<PreparedServiceCustomer, Error> {
    party.validate_fields().map_err(|_| {
        BusinessError::invalid(
            "SERVICE_CUSTOMER_INPUT_INVALID",
            "Use a valid customer input.",
        )
    })?;
    // Retained TS checks the duplicate customer code before the creation
    // money-scale and credit conversion inside `createParty`.
    for (_, raw) in &before.image.parties {
        let row: Value = serde_json::from_str(raw).map_err(|_| changed())?;
        if row["kind"] == "customer" && row["code"] == party.code {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "SERVICE_CUSTOMER_CODE_EXISTS",
                "This customer code is already in use. Choose a different customer code.",
            )
            .into());
        }
    }
    if !id.starts_with("party-")
        || id.chars().count() > 200
        || !(0..=9_007_199_254_740_991).contains(&now)
        || before.image.parties.iter().any(|(old, _)| old == &id)
    {
        return Err(changed());
    }
    party.currency = party.currency.to_uppercase();
    if before.currency_scale(&party.currency)? != 2 {
        return Err(BusinessError::invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        )
        .into());
    }
    let minor = party.credit_minor().map_err(|_| {
        BusinessError::invalid(
            "INVALID_MONEY",
            "Use an exact, bounded two-decimal credit limit.",
        )
    })?;
    Ok(PreparedServiceCustomer {
        before,
        id,
        party,
        minor,
        now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Retained TS `references()` reads every `finance_parties` row for the
    // company (`ORDER BY id`, image `to_jsonb(p)::text`) plus the money
    // settings/scale rows; `changed()` is its mismatch outcome throughout.
    fn business(error: Error) -> BusinessError {
        match error {
            Error::Business(error) => error,
            Error::Persistence(_) => panic!("expected a business error"),
        }
    }
    fn party_row(
        company: &str,
        kind: &str,
        status: &str,
        code: &str,
        name: &str,
        currency: &str,
    ) -> String {
        json!({"company_id":company,"kind":kind,"status":status,"code":code,"name":name,"currency":currency})
            .to_string()
    }
    fn scale_row(currency: &str, scale: i64) -> String {
        json!({"company_id":"company-1","currency":currency,"scale":scale}).to_string()
    }
    fn refs() -> CurrentServiceCustomerReferences {
        CurrentServiceCustomerReferences {
            unit: ("db".into(), 1, "7".into(), "boot".into()),
            company: CompanyId::new("company-1").expect("company id"),
            image: Image {
                parties: vec![
                    (
                        "party-1".into(),
                        party_row("company-1", "customer", "active", "CUST-1", "Acme", "THB"),
                    ),
                    (
                        "party-2".into(),
                        party_row(
                            "company-1",
                            "customer",
                            "blocked",
                            "CUST-2",
                            "Blocked Co",
                            "USD",
                        ),
                    ),
                    (
                        "party-3".into(),
                        party_row(
                            "company-1",
                            "supplier",
                            "active",
                            "SUP-1",
                            "Supply Co",
                            "THB",
                        ),
                    ),
                ],
                money: vec![
                    ("settings".into(), "{\"company_id\":\"company-1\"}".into()),
                    ("scale:JPY".into(), scale_row("JPY", 2)),
                    ("scale:XAU".into(), scale_row("XAU", 2)),
                ],
            },
        }
    }
    fn party(code: &str) -> ServiceCustomerParty {
        ServiceCustomerParty {
            kind: "customer".into(),
            code: code.into(),
            name: "New Co".into(),
            currency: "THB".into(),
            tax_registration: None,
            payment_terms_days: 30,
            credit_limit: "0".into(),
        }
    }
    fn prepare_error(
        before: CurrentServiceCustomerReferences,
        id: &str,
        party: ServiceCustomerParty,
        now: i64,
    ) -> BusinessError {
        match prepare_service_customer(before, id.into(), party, now) {
            Ok(_) => panic!("prepare must fail"),
            Err(error) => business(error),
        }
    }

    #[test]
    fn service_customer_preparation_changed_error_is_exact() {
        let error = business(changed());
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
        assert_eq!(
            error.message,
            "The original Service customer, Finance reference or receipt changed before completion."
        );
    }

    // Retained TS preparation lists exactly the active customers
    // (`kind==='customer'&&status==='active'`) as id/code/name/currency.
    #[test]
    fn service_customer_preparation_customers_filters_active_customers_only() {
        let customers = refs().customers().expect("customers");
        assert_eq!(customers.len(), 1);
        assert_eq!(customers[0].id, "party-1");
        assert_eq!(customers[0].code, "CUST-1");
        assert_eq!(customers[0].name, "Acme");
        assert_eq!(customers[0].currency, "THB");
    }

    #[test]
    fn service_customer_preparation_customers_rejects_broken_active_image() {
        let mut broken = refs();
        broken.image.parties[0].1 =
            "{\"company_id\":\"company-1\",\"kind\":\"customer\",\"status\":\"active\",\"code\":\"CUST-1\",\"currency\":\"THB\"}".into();
        let error = business(broken.customers().err().expect("must fail"));
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
        let mut invalid = refs();
        invalid.image.parties[0].1 = "not-json".into();
        let error = business(invalid.customers().err().expect("must fail"));
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
        let mut codeless = refs();
        codeless.image.parties[0].1 =
            "{\"company_id\":\"company-1\",\"kind\":\"customer\",\"status\":\"active\",\"name\":\"Acme\",\"currency\":\"THB\"}".into();
        let error = business(codeless.customers().err().expect("must fail"));
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
    }

    // Retained TS confirmation is the current party row: active stays
    // `active`, any other admitted status reads as `blocked`; a non-customer
    // or foreign-company row is a source change, an absent id is none.
    #[test]
    fn service_customer_preparation_customer_confirmation_states() {
        let refs = refs();
        let active = refs.customer("party-1").expect("active").expect("present");
        assert_eq!(active.company_id, "company-1");
        assert_eq!(active.id, "party-1");
        assert_eq!(active.kind, "customer");
        assert_eq!(active.status, "active");
        assert_eq!(active.code, "CUST-1");
        assert_eq!(active.name, "Acme");
        assert_eq!(active.currency, "THB");
        let value = serde_json::to_value(&active).expect("serialize");
        assert_eq!(value["companyId"], "company-1");
        assert!(value.get("company_id").is_none());
        let blocked = refs.customer("party-2").expect("blocked").expect("present");
        assert_eq!(blocked.status, "blocked");
        assert!(refs.customer("party-9").expect("absent").is_none());
        let error = business(refs.customer("party-3").err().expect("supplier"));
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
        let mut merged = super::tests::refs();
        merged.image.parties[0].1 =
            party_row("company-1", "customer", "merged", "CUST-1", "Acme", "THB");
        let error = business(merged.customer("party-1").err().expect("merged"));
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
        let mut foreign = super::tests::refs();
        foreign.image.parties[0].1 =
            party_row("company-2", "customer", "active", "CUST-1", "Acme", "THB");
        let error = business(foreign.customer("party-1").err().expect("foreign"));
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
    }

    // Retained TS keeps only catalogue currencies whose resolved scale is 2
    // (`currencyScale`: a fixed ISO scale wins over the configured scale);
    // a configured scale alone never admits an unknown currency.
    #[test]
    fn service_customer_preparation_currencies_require_catalogue_scale_two() {
        let mut refs = refs();
        refs.image
            .money
            .push(("scale:ZZZ".into(), scale_row("ZZZ", 2)));
        let currencies: Vec<(String, String)> = refs
            .currencies()
            .expect("currencies")
            .into_iter()
            .map(|currency| (currency.code, currency.name))
            .collect();
        assert!(currencies.contains(&("THB".into(), "Baht".into())));
        assert!(currencies.contains(&("USD".into(), "US Dollar".into())));
        assert!(currencies.contains(&("XAU".into(), "Gold".into())));
        assert!(!currencies.iter().any(|(code, _)| code == "JPY"));
        assert!(!currencies.iter().any(|(code, _)| code == "ZZZ"));
    }

    #[test]
    fn service_customer_preparation_currency_scale_errors_are_exact() {
        let refs = refs();
        assert_eq!(refs.currency_scale("JPY").expect("fixed scale"), 0);
        assert_eq!(refs.currency_scale("THB").expect("fixed scale"), 2);
        assert_eq!(refs.currency_scale("XAU").expect("configured scale"), 2);
        let error = business(refs.currency_scale("ZZZ").err().expect("unknown"));
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "CURRENCY_SCALE_REQUIRED");
        assert_eq!(error.message, "Configure a current ISO currency scale.");
        let mut broken = super::tests::refs();
        broken.image.money[1].1 =
            "{\"company_id\":\"company-1\",\"currency\":\"JPY\",\"scale\":\"2\"}".into();
        let error = business(broken.currency_scale("JPY").err().expect("broken"));
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
    }

    // Retained TS image is `[party sources, money rows]` in captured order;
    // the opaque context digest feeds only on these strings, never on ids.
    #[test]
    fn service_customer_preparation_context_image_is_exact() {
        let refs = refs();
        let parties: Vec<String> = refs
            .image
            .parties
            .iter()
            .map(|(_, raw)| raw.clone())
            .collect();
        assert_eq!(refs.context_image(), json!([parties, refs.image.money]));
    }

    #[test]
    fn service_customer_preparation_prepare_happy_path() {
        let mut party = party("NEW-1");
        party.currency = "thb".into();
        party.tax_registration = Some("0101".into());
        party.payment_terms_days = 45;
        party.credit_limit = "12.34".into();
        let prepared =
            prepare_service_customer(refs(), "party-new".into(), party, 7).expect("prepare");
        let result = prepared.result();
        assert_eq!(result.id, "party-new");
        assert_eq!(result.party.currency, "THB");
        assert_eq!(result.party.code, "NEW-1");
        assert_eq!(result.party.name, "New Co");
        assert_eq!(result.party.tax_registration.as_deref(), Some("0101"));
        assert_eq!(result.party.payment_terms_days, 45);
        assert_eq!(result.party.credit_limit, "12.34");
        assert_eq!(result.credit_limit_minor, 1234);
    }

    // Retained TS checks `SERVICE_CUSTOMER_CODE_EXISTS` before `run()` reaches
    // the money-scale and credit conversion in `createParty`, for both active
    // and blocked existing customers.
    #[test]
    fn service_customer_preparation_duplicate_code_precedes_scale_and_credit() {
        let mut jpy = party("CUST-1");
        jpy.currency = "JPY".into();
        let error = prepare_error(refs(), "party-new", jpy, 7);
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "SERVICE_CUSTOMER_CODE_EXISTS");
        assert_eq!(
            error.message,
            "This customer code is already in use. Choose a different customer code."
        );
        let mut unknown = party("CUST-1");
        unknown.currency = "ZZZ".into();
        let error = prepare_error(refs(), "party-new", unknown, 7);
        assert_eq!(error.code, "SERVICE_CUSTOMER_CODE_EXISTS");
        let mut bad_credit = party("CUST-2");
        bad_credit.credit_limit = "1.234".into();
        let error = prepare_error(refs(), "party-new", bad_credit, 7);
        assert_eq!(error.code, "SERVICE_CUSTOMER_CODE_EXISTS");
    }

    // Retained TS duplicate check matches customers only: a supplier code
    // never blocks creating a customer with the same code.
    #[test]
    fn service_customer_preparation_prepare_ignores_non_customer_code() {
        let prepared = prepare_service_customer(refs(), "party-new".into(), party("SUP-1"), 7)
            .expect("supplier code does not block");
        assert_eq!(prepared.result().party.code, "SUP-1");
    }

    #[test]
    fn service_customer_preparation_prepare_scale_and_money_errors() {
        let mut jpy = party("NEW-1");
        jpy.currency = "JPY".into();
        let error = prepare_error(refs(), "party-new", jpy, 7);
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "FINANCE_CURRENCY_SCALE_UNSUPPORTED");
        assert_eq!(
            error.message,
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document."
        );
        let mut unknown = party("NEW-1");
        unknown.currency = "ZZZ".into();
        let error = prepare_error(refs(), "party-new", unknown, 7);
        assert_eq!(error.code, "CURRENCY_SCALE_REQUIRED");
        let mut fraction = party("NEW-1");
        fraction.credit_limit = "1.234".into();
        let error = prepare_error(refs(), "party-new", fraction, 7);
        assert_eq!(error.code, "INVALID_MONEY");
        assert_eq!(
            error.message,
            "Use an exact, bounded two-decimal credit limit."
        );
        let mut overflow = party("NEW-1");
        overflow.credit_limit = "99999999999999.99".into();
        let error = prepare_error(refs(), "party-new", overflow, 7);
        assert_eq!(error.code, "INVALID_MONEY");
    }

    #[test]
    fn service_customer_preparation_prepare_input_and_identity_guards() {
        let mut supplier = party("NEW-1");
        supplier.kind = "supplier".into();
        let error = prepare_error(refs(), "party-new", supplier, 7);
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "SERVICE_CUSTOMER_INPUT_INVALID");
        let error = prepare_error(refs(), "party-new", party(""), 7);
        assert_eq!(error.code, "SERVICE_CUSTOMER_INPUT_INVALID");
        let mut terms = party("NEW-1");
        terms.payment_terms_days = 366;
        let error = prepare_error(refs(), "party-new", terms, 7);
        assert_eq!(error.code, "SERVICE_CUSTOMER_INPUT_INVALID");
        let error = prepare_error(refs(), "cust-1", party("NEW-1"), 7);
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
        let error = prepare_error(refs(), "party-1", party("NEW-1"), 7);
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
        let error = prepare_error(refs(), "party-new", party("NEW-1"), -1);
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
        let error = prepare_error(refs(), "party-new", party("NEW-1"), 9_007_199_254_740_992);
        assert_eq!(error.code, "SERVICE_CUSTOMER_SOURCE_CHANGED");
    }

    // Retained TS parses the customer input (`kind` literal) before the
    // duplicate-code check in `withServiceCustomerCommand`.
    #[test]
    fn service_customer_preparation_invalid_fields_precede_duplicate_code() {
        let mut invalid = party("CUST-1");
        invalid.kind = "supplier".into();
        let error = prepare_error(refs(), "party-new", invalid, 7);
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "SERVICE_CUSTOMER_INPUT_INVALID");
        assert_eq!(error.message, "Use a valid customer input.");
    }

    // Retained TS checks the duplicate code before `run()` generates the
    // party id; an existing-id collision is a source change only after
    // creation. The Rust id guard therefore follows the duplicate check.
    #[test]
    fn service_customer_preparation_duplicate_code_precedes_identity_guards() {
        let error = prepare_error(refs(), "party-1", party("CUST-1"), 7);
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "SERVICE_CUSTOMER_CODE_EXISTS");
        let error = prepare_error(refs(), "cust-1", party("CUST-1"), 7);
        assert_eq!(error.code, "SERVICE_CUSTOMER_CODE_EXISTS");
    }
}
