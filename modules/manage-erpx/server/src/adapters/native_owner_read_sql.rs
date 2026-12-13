//! Owner-owned caller-unit read plans for Manage ERPX. Generated from the
//! retired TypeScript `beta_policy` point-read literal with the exact
//! positional payload. The mounted `/manage/command-plan` route resolves the
//! allow-listed kind here and returns the statement for the caller to prepare
//! and execute on its own open unit.
//!
//! The three beta_policy kinds are the closed projection union admitted by
//! the owner helper: `*`, `member_limit` and `branch_limit`. The three
//! point-by-key kinds are the byte-identical successors of the retired
//! `beta_slots` active probe and `beta_team_invitations` single-row reads
//! (the onboarding slot-owner read executes directly in the Rust onboarding
//! owner, so it carries no command-plan kind). The Company
//! provisioning kinds are the byte-identical successors of the retired private
//! attachment-owner source image and owner row reads. The capacity and AI-usage
//! kinds own the retired cross-owner member/invitation aggregate and the
//! Collaboration/People Payroll/Records/Finance usage UNION. The
//! `manage_rd_noop` kind owns the inert one-row placeholder statement
//! returned after a native owner write; it binds no values. No other kind or
//! SQL text can cross the wire. Reads carry no receipt/audit/outbox ledger.

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound and `bind_count` the number
/// of positional arguments the caller must send.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeManageReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the TypeScript `betaPolicyPointSql('*')` point read.
/// The caller binds `[company_id]`.
pub const ME_RD_BETA_POLICY_POINT_ALL: &str = "manage_rd_beta_policy_point_all";
const SQL_BETA_POLICY_POINT_ALL: &str = "SELECT * FROM beta_policy WHERE company_id=?";
const READ_BETA_POLICY_POINT_ALL: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_BETA_POLICY_POINT_ALL,
    sql: SQL_BETA_POLICY_POINT_ALL,
    bind_count: 1,
};

/// Native successor of the TypeScript `betaPolicyPointSql('member_limit')`
/// point read. The caller binds `[company_id]`.
pub const ME_RD_BETA_POLICY_POINT_MEMBER: &str = "manage_rd_beta_policy_point_member_limit";
const SQL_BETA_POLICY_POINT_MEMBER: &str =
    "SELECT member_limit FROM beta_policy WHERE company_id=?";
const READ_BETA_POLICY_POINT_MEMBER: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_BETA_POLICY_POINT_MEMBER,
    sql: SQL_BETA_POLICY_POINT_MEMBER,
    bind_count: 1,
};

/// Native successor of the TypeScript `betaPolicyPointSql('branch_limit')`
/// point read. The caller binds `[company_id]`.
pub const ME_RD_BETA_POLICY_POINT_BRANCH: &str = "manage_rd_beta_policy_point_branch_limit";
const SQL_BETA_POLICY_POINT_BRANCH: &str =
    "SELECT branch_limit FROM beta_policy WHERE company_id=?";
const READ_BETA_POLICY_POINT_BRANCH: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_BETA_POLICY_POINT_BRANCH,
    sql: SQL_BETA_POLICY_POINT_BRANCH,
    bind_count: 1,
};

/// Native successor of the TypeScript `betaPolicyStorageBytesSql` and
/// `betaPolicyLimitSql` Company-limit reads. The caller binds `[company_id]`.
pub const ME_RD_BETA_POLICY_POINT_STORAGE: &str = "manage_rd_beta_policy_point_storage";
const SQL_BETA_POLICY_POINT_STORAGE: &str =
    "SELECT storage_bytes FROM beta_policy WHERE company_id=?";
const READ_BETA_POLICY_POINT_STORAGE: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_BETA_POLICY_POINT_STORAGE,
    sql: SQL_BETA_POLICY_POINT_STORAGE,
    bind_count: 1,
};

/// Native successor of the TypeScript AI-gateway `binding` singleton read.
/// The caller binds no positional values.
pub const ME_RD_BETA_BOOTSTRAP_BINDING: &str = "manage_rd_beta_bootstrap_binding";
const SQL_BETA_BOOTSTRAP_BINDING: &str =
    "SELECT holding_id FROM beta_bootstrap WHERE singleton=1";
const READ_BETA_BOOTSTRAP_BINDING: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_BETA_BOOTSTRAP_BINDING,
    sql: SQL_BETA_BOOTSTRAP_BINDING,
    bind_count: 0,
};

/// Native successor of the TypeScript AI-gateway `scope` probe. The caller
/// binds `[holding_id]`.
pub const ME_RD_BETA_BOOTSTRAP_SCOPE: &str = "manage_rd_beta_bootstrap_scope";
const SQL_BETA_BOOTSTRAP_SCOPE: &str =
    "SELECT 1 FROM beta_bootstrap h WHERE h.singleton=1 AND h.holding_id=?";
const READ_BETA_BOOTSTRAP_SCOPE: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_BETA_BOOTSTRAP_SCOPE,
    sql: SQL_BETA_BOOTSTRAP_SCOPE,
    bind_count: 1,
};

/// Native successor of the TypeScript `runtimeBetaSlotActive` probe. The
/// caller binds `[holding_id]`; the active-state predicate is owner-owned.
pub const ME_RD_SLOT_ACTIVE: &str = "manage_rd_slot_active";
const SQL_SLOT_ACTIVE: &str = "SELECT 1 FROM beta_slots WHERE holding_id=? AND state='active'";
const READ_SLOT_ACTIVE: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_SLOT_ACTIVE,
    sql: SQL_SLOT_ACTIVE,
    bind_count: 1,
};

/// Native successor of the TypeScript `beta-team` invitation token lookup.
/// The caller binds `[token_hash]`.
pub const ME_RD_INVITATION_BY_TOKEN: &str = "manage_rd_invitation_by_token";
const SQL_INVITATION_BY_TOKEN: &str =
    "SELECT * FROM beta_team_invitations WHERE token_hash=?";
const READ_INVITATION_BY_TOKEN: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_INVITATION_BY_TOKEN,
    sql: SQL_INVITATION_BY_TOKEN,
    bind_count: 1,
};

/// Native successor of the TypeScript `beta-team` accepted-user lookup. The
/// caller binds `[id]`.
pub const ME_RD_INVITATION_ACCEPTED_USER: &str = "manage_rd_invitation_accepted_user";
const SQL_INVITATION_ACCEPTED_USER: &str =
    "SELECT accepted_user_id FROM beta_team_invitations WHERE id=?";
const READ_INVITATION_ACCEPTED_USER: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_INVITATION_ACCEPTED_USER,
    sql: SQL_INVITATION_ACCEPTED_USER,
    bind_count: 1,
};

/// Native successor of the TypeScript `companyProvisioningAttachmentReadSourceImage`
/// read. The caller binds `[target_id, company_id]`; the duplicated Company
/// predicate is retained byte for byte.
pub const ME_RD_COMPANY_PROVISIONING_ATTACHMENT_IMAGE: &str =
    "manage_rd_company_provisioning_attachment_image";
const SQL_COMPANY_PROVISIONING_ATTACHMENT_IMAGE: &str = "SELECT jsonb_build_object('provisioning',to_jsonb(provisioning),'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.version,event.id) FROM company_provisioning_events event WHERE event.company_id=provisioning.company_id AND event.holding_id=provisioning.holding_id))::text image FROM company_provisioning provisioning WHERE provisioning.company_id=? AND provisioning.company_id=?";
const READ_COMPANY_PROVISIONING_ATTACHMENT_IMAGE: NativeManageReadStatement =
    NativeManageReadStatement {
        kind: ME_RD_COMPANY_PROVISIONING_ATTACHMENT_IMAGE,
        sql: SQL_COMPANY_PROVISIONING_ATTACHMENT_IMAGE,
        bind_count: 2,
    };

/// Native successor of the TypeScript `attachments-finance-facts`
/// `readOwner12` owner row. The caller binds `[target_id, company_id]`; the
/// duplicated Company predicate is retained byte for byte.
pub const ME_RD_COMPANY_PROVISIONING_ATTACHMENT_OWNER: &str =
    "manage_rd_company_provisioning_attachment_owner";
const SQL_COMPANY_PROVISIONING_ATTACHMENT_OWNER: &str = "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM company_provisioning WHERE company_id=? AND company_id=?";
const READ_COMPANY_PROVISIONING_ATTACHMENT_OWNER: NativeManageReadStatement =
    NativeManageReadStatement {
        kind: ME_RD_COMPANY_PROVISIONING_ATTACHMENT_OWNER,
        sql: SQL_COMPANY_PROVISIONING_ATTACHMENT_OWNER,
        bind_count: 2,
    };

/// Native successor of the TypeScript `beta-team` invitation capacity read.
/// The caller binds `[company_id, now]`; the People Payroll member source and
/// Organization invitation pool source are closed owner fragments.
pub const ME_RD_BETA_TEAM_CAPACITY: &str = "manage_rd_beta_team_capacity";
const SQL_BETA_TEAM_CAPACITY: &str = "SELECT (SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=$1)+(SELECT count(*) FROM beta_team_invitations i JOIN organization_nodes b ON b.id=i.branch_id WHERE b.company_id=$1 AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at>$2)<member_limit ok FROM beta_policy WHERE company_id=$1";
const READ_BETA_TEAM_CAPACITY: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_BETA_TEAM_CAPACITY,
    sql: SQL_BETA_TEAM_CAPACITY,
    bind_count: 2,
};

/// Native successor of the TypeScript `beta-api` AI-usage UNION aggregate. The
/// caller binds `[company_id, month, company_id, month]`; every branch remains
/// the closed Collaboration, People Payroll, Records and Finance projection.
pub const ME_RD_BETA_AI_USAGE: &str = "manage_rd_beta_ai_usage";
const SQL_BETA_AI_USAGE: &str = "SELECT count(*) requests,sum(input_tokens) inputTokens,sum(output_tokens) outputTokens FROM (SELECT input_tokens,output_tokens FROM social_ai_usage WHERE company_id=? AND month=? UNION ALL SELECT input_tokens,output_tokens FROM (SELECT company_id,month,input_tokens,output_tokens FROM expense_ai_usage UNION ALL SELECT company_id,month,input_tokens,output_tokens FROM request_ai_usage UNION ALL SELECT company_id,month,input_tokens,output_tokens FROM finance_ai_usage) WHERE company_id=? AND month=?)";
const READ_BETA_AI_USAGE: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_BETA_AI_USAGE,
    sql: SQL_BETA_AI_USAGE,
    bind_count: 4,
};

/// Native successor of the Company provisioning attachment-read
/// current-assignment probe (plain). The caller binds
/// `[company_id, branch_id, department_id, ...current.args]`.
pub const ME_RD_ATTACHMENT_CURRENT_PLAIN: &str = "manage_rd_attachment_current_plain";
const SQL_ATTACHMENT_CURRENT_PLAIN: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_ATTACHMENT_CURRENT_PLAIN: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_ATTACHMENT_CURRENT_PLAIN,
    sql: SQL_ATTACHMENT_CURRENT_PLAIN,
    bind_count: 19,
};

/// Native successor of the Company provisioning attachment-read
/// current-assignment probe (hr). The caller binds
/// `[company_id, branch_id, department_id, ...current.args]`.
pub const ME_RD_ATTACHMENT_CURRENT_HR: &str = "manage_rd_attachment_current_hr";
const SQL_ATTACHMENT_CURRENT_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_ATTACHMENT_CURRENT_HR: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_ATTACHMENT_CURRENT_HR,
    sql: SQL_ATTACHMENT_CURRENT_HR,
    bind_count: 23,
};

/// Native successor of the Company provisioning attachment-read
/// current-assignment probe (authority). The caller binds
/// `[company_id, branch_id, department_id, ...current.args]`.
pub const ME_RD_ATTACHMENT_CURRENT_AUTHORITY: &str = "manage_rd_attachment_current_authority";
const SQL_ATTACHMENT_CURRENT_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const READ_ATTACHMENT_CURRENT_AUTHORITY: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_ATTACHMENT_CURRENT_AUTHORITY,
    sql: SQL_ATTACHMENT_CURRENT_AUTHORITY,
    bind_count: 25,
};

/// Native successor of the Company provisioning attachment-read
/// current-assignment probe (auth_hr). The caller binds
/// `[company_id, branch_id, department_id, ...current.args]`.
pub const ME_RD_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = "manage_rd_attachment_current_authority_hr";
const SQL_ATTACHMENT_CURRENT_AUTHORITY_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const READ_ATTACHMENT_CURRENT_AUTHORITY_HR: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
    sql: SQL_ATTACHMENT_CURRENT_AUTHORITY_HR,
    bind_count: 29,
};

/// Native successor of the TypeScript owner-write inert placeholder. The
/// caller binds no positional values; the returned statement is prepared on
/// the caller's unit so existing caller batches keep their shape.
pub const ME_RD_NOOP: &str = "manage_rd_noop";
const SQL_NOOP: &str = "SELECT 1";
const READ_NOOP: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_RD_NOOP,
    sql: SQL_NOOP,
    bind_count: 0,
};

const STATEMENTS: &[NativeManageReadStatement] = &[
    READ_BETA_POLICY_POINT_ALL,
    READ_BETA_POLICY_POINT_MEMBER,
    READ_BETA_POLICY_POINT_BRANCH,
    READ_BETA_POLICY_POINT_STORAGE,
    READ_BETA_BOOTSTRAP_BINDING,
    READ_BETA_BOOTSTRAP_SCOPE,
    READ_COMPANY_PROVISIONING_ATTACHMENT_OWNER,
    READ_SLOT_ACTIVE,
    READ_INVITATION_BY_TOKEN,
    READ_INVITATION_ACCEPTED_USER,
    READ_COMPANY_PROVISIONING_ATTACHMENT_IMAGE,
    READ_BETA_TEAM_CAPACITY,
    READ_BETA_AI_USAGE,
    READ_ATTACHMENT_CURRENT_PLAIN,
    READ_ATTACHMENT_CURRENT_HR,
    READ_ATTACHMENT_CURRENT_AUTHORITY,
    READ_ATTACHMENT_CURRENT_AUTHORITY_HR,
    READ_NOOP,
];

/// Resolve an allow-listed owner read kind. Any unregistered kind fails closed.
pub fn read_statement(kind: &str) -> Option<&'static NativeManageReadStatement> {
    STATEMENTS.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_point_reads_render_the_retired_literals_byte_for_byte() {
        let expected = [
            (ME_RD_BETA_POLICY_POINT_ALL, SQL_BETA_POLICY_POINT_ALL),
            (ME_RD_BETA_POLICY_POINT_MEMBER, SQL_BETA_POLICY_POINT_MEMBER),
            (ME_RD_BETA_POLICY_POINT_BRANCH, SQL_BETA_POLICY_POINT_BRANCH),
        ];
        for (kind, sql) in expected {
            let statement = read_statement(kind).expect("registered beta_policy point read");
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, 1);
            assert_eq!(sql.matches('?').count(), 1);
            assert!(sql.starts_with("SELECT "));
            assert!(sql.ends_with(" FROM beta_policy WHERE company_id=?"));
        }
        assert_eq!(STATEMENTS.len(), 18);
        assert_eq!(
            SQL_BETA_POLICY_POINT_ALL,
            "SELECT * FROM beta_policy WHERE company_id=?"
        );
        assert_eq!(
            SQL_BETA_POLICY_POINT_MEMBER,
            "SELECT member_limit FROM beta_policy WHERE company_id=?"
        );
        assert_eq!(
            SQL_BETA_POLICY_POINT_BRANCH,
            "SELECT branch_limit FROM beta_policy WHERE company_id=?"
        );
    }

    #[test]
    fn point_by_key_reads_render_the_retired_literals_byte_for_byte() {
        let expected = [
            (
                ME_RD_SLOT_ACTIVE,
                "SELECT 1 FROM beta_slots WHERE holding_id=? AND state='active'",
            ),
            (
                ME_RD_INVITATION_BY_TOKEN,
                "SELECT * FROM beta_team_invitations WHERE token_hash=?",
            ),
            (
                ME_RD_INVITATION_ACCEPTED_USER,
                "SELECT accepted_user_id FROM beta_team_invitations WHERE id=?",
            ),
        ];
        for (kind, sql) in expected {
            let statement = read_statement(kind).expect("registered point-by-key read");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, 1);
            assert_eq!(sql.matches('?').count(), 1);
            assert!(sql.starts_with("SELECT "));
        }
    }

    #[test]
    fn point_by_key_reads_are_select_only_without_locks_or_writes() {
        for kind in [
            ME_RD_SLOT_ACTIVE,
            ME_RD_INVITATION_BY_TOKEN,
            ME_RD_INVITATION_ACCEPTED_USER,
        ] {
            let statement = read_statement(kind).expect("registered point-by-key read");
            let sql = statement.sql.to_ascii_lowercase();
            assert!(!sql.contains(';'));
            assert!(!sql.contains("for update"));
            assert!(!sql.contains("lock "));
            assert!(!sql.contains("insert "));
            assert!(!sql.contains("update "));
            assert!(!sql.contains("delete "));
        }
    }

    #[test]
    fn company_provisioning_attachment_image_renders_the_retired_literal_byte_for_byte() {
        let statement = read_statement(ME_RD_COMPANY_PROVISIONING_ATTACHMENT_IMAGE)
            .expect("registered Company provisioning attachment image read");
        assert_eq!(statement.kind, ME_RD_COMPANY_PROVISIONING_ATTACHMENT_IMAGE);
        assert_eq!(statement.sql, SQL_COMPANY_PROVISIONING_ATTACHMENT_IMAGE);
        assert_eq!(statement.bind_count, 2);
        assert_eq!(statement.sql.matches('?').count(), 2);
        assert_eq!(statement.sql.len(), 385);
        assert!(statement.sql.starts_with("SELECT jsonb_build_object("));
        assert!(statement.sql.ends_with(
            "FROM company_provisioning provisioning WHERE provisioning.company_id=? AND provisioning.company_id=?"
        ));
    }

    #[test]
    fn bootstrap_and_storage_reads_render_the_retired_literals_byte_for_byte() {
        for (kind, sql, binds) in [
            (
                ME_RD_BETA_POLICY_POINT_STORAGE,
                "SELECT storage_bytes FROM beta_policy WHERE company_id=?",
                1,
            ),
            (
                ME_RD_BETA_BOOTSTRAP_BINDING,
                "SELECT holding_id FROM beta_bootstrap WHERE singleton=1",
                0,
            ),
            (
                ME_RD_BETA_BOOTSTRAP_SCOPE,
                "SELECT 1 FROM beta_bootstrap h WHERE h.singleton=1 AND h.holding_id=?",
                1,
            ),
            (
                ME_RD_COMPANY_PROVISIONING_ATTACHMENT_OWNER,
                "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM company_provisioning WHERE company_id=? AND company_id=?",
                2,
            ),
            (ME_RD_NOOP, "SELECT 1", 0),
        ] {
            let statement = read_statement(kind).expect("registered owner read");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert_eq!(sql.matches('?').count(), binds);
        }
    }

    #[test]
    fn beta_team_capacity_and_ai_usage_reads_render_the_retired_literals() {
        for (kind, sql, binds) in [
            (ME_RD_BETA_TEAM_CAPACITY, SQL_BETA_TEAM_CAPACITY, 2),
            (ME_RD_BETA_AI_USAGE, SQL_BETA_AI_USAGE, 4),
        ] {
            let statement = read_statement(kind).expect("registered beta team read");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
        }
        assert_eq!(
            SQL_BETA_TEAM_CAPACITY,
            "SELECT (SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=$1)+(SELECT count(*) FROM beta_team_invitations i JOIN organization_nodes b ON b.id=i.branch_id WHERE b.company_id=$1 AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at>$2)<member_limit ok FROM beta_policy WHERE company_id=$1"
        );
        assert_eq!(SQL_BETA_TEAM_CAPACITY.matches('$').count(), 4);
        assert_eq!(SQL_BETA_AI_USAGE.matches('?').count(), 4);
        assert!(SQL_BETA_AI_USAGE.starts_with("SELECT count(*) requests,"));
        assert!(SQL_BETA_AI_USAGE.ends_with("WHERE company_id=? AND month=?)"));
    }

    #[test]
    fn attachment_current_reads_render_the_retired_literals_byte_for_byte() {
        for (kind, sql, binds, length) in [
            (
                ME_RD_ATTACHMENT_CURRENT_PLAIN,
                SQL_ATTACHMENT_CURRENT_PLAIN,
                19,
                1154,
            ),
            (
                ME_RD_ATTACHMENT_CURRENT_HR,
                SQL_ATTACHMENT_CURRENT_HR,
                23,
                2233,
            ),
            (
                ME_RD_ATTACHMENT_CURRENT_AUTHORITY,
                SQL_ATTACHMENT_CURRENT_AUTHORITY,
                25,
                1400,
            ),
            (
                ME_RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
                SQL_ATTACHMENT_CURRENT_AUTHORITY_HR,
                29,
                2479,
            ),
        ] {
            let statement = read_statement(kind).expect("registered attachment current read");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert_eq!(sql.matches('?').count(), binds);
            assert_eq!(sql.len(), length);
            assert!(sql.starts_with("SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=?"));
            assert!(sql.contains(
                "iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"
            ));
            assert!(sql.contains(
                "iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"
            ));
        }
        assert!(SQL_ATTACHMENT_CURRENT_HR.contains("authority_seats"));
        assert!(SQL_ATTACHMENT_CURRENT_AUTHORITY.contains("active_work_contexts"));
        assert!(SQL_ATTACHMENT_CURRENT_AUTHORITY_HR.contains("authority_seats"));
        assert!(SQL_ATTACHMENT_CURRENT_AUTHORITY_HR.contains("active_work_contexts"));
        assert!(!SQL_ATTACHMENT_CURRENT_PLAIN.contains("authority_seats"));
        assert!(!SQL_ATTACHMENT_CURRENT_PLAIN.contains("active_work_contexts"));
        assert!(!SQL_ATTACHMENT_CURRENT_HR.contains("active_work_contexts"));
        assert!(!SQL_ATTACHMENT_CURRENT_AUTHORITY.contains("authority_seats"));
    }

    #[test]
    fn unadmitted_projections_fail_closed() {
        for kind in [
            "manage_rd_beta_policy_point_ai_monthly_limit",
            "manage_rd_beta_policy_point",
            "beta_policy_point_select",
            "manage_rd_slot_active_extra",
            "manage_rd_slot_owner",
            "manage_rd_invitation_by_email",
            "manage_rd_company_provisioning_attachment_image_extra",
            "manage_rd_company_provisioning_attachment_images",
        ] {
            assert!(read_statement(kind).is_none(), "{kind} must stay unregistered");
        }
    }

    #[test]
    fn owner_reads_are_select_only_without_locks_or_writes() {
        for statement in STATEMENTS {
            assert!(!statement.sql.contains(';'));
            assert!(!statement.sql.to_ascii_lowercase().contains("lock "));
            assert!(!statement.sql.to_ascii_lowercase().contains("for update"));
            assert!(!statement.sql.to_ascii_lowercase().contains("insert "));
            assert!(!statement.sql.to_ascii_lowercase().contains("update "));
            assert!(!statement.sql.to_ascii_lowercase().contains("delete "));
        }
    }
}
