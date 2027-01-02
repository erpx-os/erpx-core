#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RewardGrant {
    pub company_id: String,
    pub branch_id: String,
    pub sale_id: String,
    pub party_id: String,
    pub rule_id: String,
    pub graph_run_id: String,
    pub approval_id: String,
    pub manager_id: String,
    pub currency: String,
    pub sale_version: i64,
    pub rule_revision: i64,
    pub total_minor: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RewardError {
    Invalid,
    Denied,
    Conflict,
    Unavailable,
}

fn valid(value: &str) -> bool {
    !value.is_empty()
        && value == value.trim()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

impl RewardGrant {
    pub fn validate(&self) -> Result<(), RewardError> {
        if !valid(&self.company_id)
            || !valid(&self.branch_id)
            || !valid(&self.sale_id)
            || !valid(&self.party_id)
            || !valid(&self.rule_id)
            || !valid(&self.graph_run_id)
            || !valid(&self.approval_id)
            || !valid(&self.manager_id)
            || !valid(&self.currency)
            || self.sale_version <= 0
            || self.rule_revision <= 0
            || self.total_minor <= 0
        {
            return Err(RewardError::Invalid);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant() -> RewardGrant {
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
            rule_revision: 1,
            total_minor: 100,
        }
    }

    #[test]
    fn accepts_nonblank_identity_and_positive_values() {
        assert_eq!(grant().validate(), Ok(()));
    }

    #[test]
    fn rejects_blank_control_and_overlong_identity() {
        let setters: [fn(&mut RewardGrant, String); 9] = [
            |g, v| g.company_id = v,
            |g, v| g.branch_id = v,
            |g, v| g.sale_id = v,
            |g, v| g.party_id = v,
            |g, v| g.rule_id = v,
            |g, v| g.graph_run_id = v,
            |g, v| g.approval_id = v,
            |g, v| g.manager_id = v,
            |g, v| g.currency = v,
        ];
        for set in setters {
            for bad in ["", "   ", "\t\n", "a\u{0001}", "\u{0001}", " x", "x ", " x "] {
                let mut g = grant();
                set(&mut g, bad.to_owned());
                assert_eq!(g.validate(), Err(RewardError::Invalid));
            }
            let mut g = grant();
            set(&mut g, "x".repeat(201));
            assert_eq!(g.validate(), Err(RewardError::Invalid));
        }
    }

    #[test]
    fn rejects_padded_tenant_sale_and_approval_identity() {
        let setters: [fn(&mut RewardGrant, String); 3] = [
            |g, v| g.company_id = v,
            |g, v| g.sale_id = v,
            |g, v| g.approval_id = v,
        ];
        for set in setters {
            for padded in [" x", "x ", " x ", "\u{2003}x\u{3000}"] {
                let mut g = grant();
                set(&mut g, padded.to_owned());
                assert_ne!(g, grant());
                assert_eq!(g.validate(), Err(RewardError::Invalid));
            }
        }
        let mut g = grant();
        g.company_id = "บริษัท-๑".to_owned();
        g.sale_id = "sale-🚀".to_owned();
        g.approval_id = "อนุมัติ-๑".to_owned();
        assert_eq!(g.validate(), Ok(()));
    }

    #[test]
    fn rejects_nonpositive_version_revision_and_amount() {
        for bad in [0, -1] {
            let mut g = grant();
            g.sale_version = bad;
            assert_eq!(g.validate(), Err(RewardError::Invalid));
            let mut g = grant();
            g.rule_revision = bad;
            assert_eq!(g.validate(), Err(RewardError::Invalid));
            let mut g = grant();
            g.total_minor = bad;
            assert_eq!(g.validate(), Err(RewardError::Invalid));
        }
    }

    #[test]
    fn unchanged_retry_keeps_identity_across_revisions() {
        let g = grant();
        let retry = g.clone();
        assert_eq!(retry, g);
        assert_eq!(retry.validate(), Ok(()));
        assert_eq!(
            (retry.company_id.as_str(), retry.sale_id.as_str()),
            (g.company_id.as_str(), g.sale_id.as_str())
        );
        let mut revised = g.clone();
        revised.sale_version = 2;
        revised.rule_revision = 3;
        revised.total_minor = 250;
        assert_ne!(revised, g);
        assert_eq!(revised.validate(), Ok(()));
        assert_eq!(
            (revised.company_id.as_str(), revised.sale_id.as_str()),
            (g.company_id.as_str(), g.sale_id.as_str())
        );
        let mut other = g.clone();
        other.sale_id = "sale-2".to_owned();
        assert_ne!(
            (other.company_id.as_str(), other.sale_id.as_str()),
            (g.company_id.as_str(), g.sale_id.as_str())
        );
    }
}
