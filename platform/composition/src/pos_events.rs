use erpx_platform_shared_server::public::CompanyId;
use erpx_pos_server::public::read::PosSaleRow;
use std::fmt;

pub const SETTLED_STATE: &str = "completed";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SettledSaleError {
    NotSettled,
    CompanyMismatch,
    Incomplete(&'static str),
}

impl fmt::Display for SettledSaleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSettled => write!(f, "sale is not settled"),
            Self::CompanyMismatch => write!(f, "sale company does not match expected company"),
            Self::Incomplete(field) => write!(f, "settled sale event is incomplete: {field}"),
        }
    }
}

impl std::error::Error for SettledSaleError {}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettledSaleEvent {
    pub sale_id: String,
    pub company_id: String,
    pub number: String,
    pub branch_id: String,
    pub business_date: String,
    pub currency: String,
    pub total_minor: i64,
    pub party_id: Option<String>,
    pub version: i64,
}

impl SettledSaleEvent {
    pub fn from_owner_row(
        row: &PosSaleRow,
        company_id: &CompanyId,
    ) -> Result<Self, SettledSaleError> {
        if row.state != SETTLED_STATE {
            return Err(SettledSaleError::NotSettled);
        }
        if blank(company_id.as_str()) || row.company_id != company_id.as_str() {
            return Err(SettledSaleError::CompanyMismatch);
        }
        for (field, value) in [
            ("id", row.id.as_str()),
            ("number", row.number.as_str()),
            ("branch_id", row.branch_id.as_str()),
            ("business_date", row.business_date.as_str()),
            ("currency", row.currency.as_str()),
        ] {
            if blank(value) {
                return Err(SettledSaleError::Incomplete(field));
            }
        }
        if row.total_minor < 0 {
            return Err(SettledSaleError::Incomplete("total_minor"));
        }
        if row.version < 1 {
            return Err(SettledSaleError::Incomplete("version"));
        }
        Ok(Self {
            sale_id: row.id.clone(),
            company_id: row.company_id.clone(),
            number: row.number.clone(),
            branch_id: row.branch_id.clone(),
            business_date: row.business_date.clone(),
            currency: row.currency.clone(),
            total_minor: row.total_minor,
            party_id: row
                .party_id
                .clone()
                .filter(|party| !blank(party)),
            version: row.version,
        })
    }

    pub fn key(&self) -> (&str, &str) {
        (&self.company_id, &self.sale_id)
    }

    pub fn reward_party(&self) -> Result<&str, SettledSaleError> {
        let party = self
            .party_id
            .as_deref()
            .filter(|party| !blank(party))
            .ok_or(SettledSaleError::Incomplete("party_id"))?;
        if self.total_minor <= 0 {
            return Err(SettledSaleError::Incomplete("total_minor"));
        }
        Ok(party)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn company() -> CompanyId {
        CompanyId::new("c1").expect("valid company")
    }

    fn row() -> PosSaleRow {
        PosSaleRow {
            id: "sale-1".into(),
            company_id: "c1".into(),
            branch_id: "b1".into(),
            register_id: "r1".into(),
            shift_id: "sh1".into(),
            number: "S-1".into(),
            business_date: "2026-12-22".into(),
            state: "completed".into(),
            currency: "THB".into(),
            party_id: None,
            subtotal_minor: 100,
            tax_minor: 7,
            discount_minor: 0,
            total_minor: 107,
            created_by: "u1".into(),
            created_at: 1,
            version: 3,
        }
    }

    #[test]
    fn settled_row_yields_stable_event() {
        let event = SettledSaleEvent::from_owner_row(&row(), &company()).expect("settled");
        assert_eq!(event.sale_id, "sale-1");
        assert_eq!(event.company_id, "c1");
        assert_eq!(event.number, "S-1");
        assert_eq!(event.total_minor, 107);
        assert_eq!(event.version, 3);
        assert_eq!(event.party_id, None);
        assert_eq!(event.key(), ("c1", "sale-1"));
    }

    #[test]
    fn unsettled_states_rejected() {
        for state in ["open", "held", "payment_pending", "cancelled", "merged"] {
            let mut sale = row();
            sale.state = state.into();
            assert_eq!(
                SettledSaleEvent::from_owner_row(&sale, &company()),
                Err(SettledSaleError::NotSettled),
                "{state}"
            );
        }
    }

    #[test]
    fn foreign_company_rejected() {
        let mut sale = row();
        sale.company_id = "c2".into();
        assert_eq!(
            SettledSaleEvent::from_owner_row(&sale, &company()),
            Err(SettledSaleError::CompanyMismatch)
        );
    }

    #[test]
    fn blank_identity_rejected() {
        let mut sale = row();
        sale.id = " ".into();
        assert_eq!(
            SettledSaleEvent::from_owner_row(&sale, &company()),
            Err(SettledSaleError::Incomplete("id"))
        );
        let mut sale = row();
        sale.number = String::new();
        assert_eq!(
            SettledSaleEvent::from_owner_row(&sale, &company()),
            Err(SettledSaleError::Incomplete("number"))
        );
        let mut sale = row();
        sale.currency = String::new();
        assert_eq!(
            SettledSaleEvent::from_owner_row(&sale, &company()),
            Err(SettledSaleError::Incomplete("currency"))
        );
    }

    #[test]
    fn invalid_amounts_rejected() {
        let mut sale = row();
        sale.total_minor = -1;
        assert_eq!(
            SettledSaleEvent::from_owner_row(&sale, &company()),
            Err(SettledSaleError::Incomplete("total_minor"))
        );
        let mut sale = row();
        sale.version = 0;
        assert_eq!(
            SettledSaleEvent::from_owner_row(&sale, &company()),
            Err(SettledSaleError::Incomplete("version"))
        );
    }

    #[test]
    fn blank_party_dropped_real_party_kept() {
        let mut sale = row();
        sale.party_id = Some(" ".into());
        let event = SettledSaleEvent::from_owner_row(&sale, &company()).expect("settled");
        assert_eq!(event.party_id, None);
        let mut sale = row();
        sale.party_id = Some("party-9".into());
        let event = SettledSaleEvent::from_owner_row(&sale, &company()).expect("settled");
        assert_eq!(event.party_id.as_deref(), Some("party-9"));
    }

    #[test]
    fn tuple_key_avoids_delimiter_collision() {
        let base = SettledSaleEvent::from_owner_row(&row(), &company()).expect("settled");
        let shifted = SettledSaleEvent {
            company_id: "c1:sale".into(),
            sale_id: "-1".into(),
            ..base.clone()
        };
        assert_ne!(base.key(), shifted.key());
        assert_eq!(shifted.key(), ("c1:sale", "-1"));
    }

    #[test]
    fn reward_boundary_requires_party_and_amount() {
        let event = SettledSaleEvent::from_owner_row(&row(), &company()).expect("settled");
        assert_eq!(
            event.reward_party(),
            Err(SettledSaleError::Incomplete("party_id"))
        );
        let mut sale = row();
        sale.party_id = Some("party-9".into());
        sale.total_minor = 0;
        let event = SettledSaleEvent::from_owner_row(&sale, &company()).expect("settled");
        assert_eq!(
            event.reward_party(),
            Err(SettledSaleError::Incomplete("total_minor"))
        );
        let mut sale = row();
        sale.party_id = Some("party-9".into());
        let event = SettledSaleEvent::from_owner_row(&sale, &company()).expect("settled");
        assert_eq!(event.reward_party(), Ok("party-9"));
    }
}


