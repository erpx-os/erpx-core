//! Generated SQL templates for the PMS dynamic read family.
//!
//! The owner plans these closed statements from typed flags and routing values;
//! no SQL is accepted from the wire. Release literals are substituted from the
//! same release artifact compiled into the native service.

pub const ROLLOUT_ACTIVE: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;
pub const ROLLOUT_ACTIVE_ISOLATED: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND __FINANCE_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND __POS_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;
pub const ROLLOUT_ACTIVE_UNBUILT: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)"#;
pub const HOME_TASKS: &str = r#"WITH operational AS MATERIALIZED (
    SELECT pr.*
    FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr CROSS JOIN (SELECT ?::text user_id) recipient
    WHERE pr.company_id=? AND (?::text IS NULL OR pr.branch_id=?) AND (?::text IS NULL OR pr.property_id=?)
      AND (
      (pr.kind='stay' AND __PERM_PMS_FRONTDESK__ AND ((pr.data->>'state'='reserved' AND pr.data->>'arrival'<=pr.business_date)
        OR (pr.data->>'state'='in_house' AND pr.data->>'departure'<=pr.business_date)))
      OR (pr.kind='task' AND pr.data->>'state' NOT IN ('done','superseded')
        AND (__PERM_PMS_HOUSEKEEPING__ OR __PERM_PMS_INSPECT__ OR __PERM_PMS_MAINTENANCE__))
      OR (pr.kind='room' AND pr.data->>'active'='true' AND pr.data->>'cleanliness' IN ('dirty','clean')
        AND NOT EXISTS(SELECT 1 FROM pms_records t WHERE t.property_id=pr.property_id AND t.kind='task'
          AND t.data_json::jsonb->>'roomId'=pr.id AND t.data_json::jsonb->>'state' NOT IN ('done','superseded'))
        AND ((__PERM_PMS_HOUSEKEEPING__ AND pr.data->>'cleanliness'='dirty') OR (__PERM_PMS_INSPECT__ AND pr.data->>'cleanliness'='clean')))
      OR (pr.kind='transfer' AND pr.data->>'state'='pending' AND ((__PERM_FINANCE_APPROVE__ AND NOT iam_same_person(pr.data->>'recordedBy',recipient.user_id,pr.company_id)) OR (__PERM_PMS_CASHIER__ AND iam_same_person(pr.data->>'recordedBy',recipient.user_id,pr.company_id))))
      OR (pr.kind IN ('refund','correction') AND pr.data->>'state' IN ('requested','pending')
        AND ((__PERM_PMS_APPROVE__ AND NOT iam_same_person(pr.data->>'requestedBy',recipient.user_id,pr.company_id)) OR (__PERM_PMS_CASHIER__ AND iam_same_person(pr.data->>'requestedBy',recipient.user_id,pr.company_id))))
      OR (pr.kind='refund' AND pr.data->>'state'='approved' AND __PERM_PMS_CASHIER__)
      OR (pr.kind='shift' AND ((pr.data->>'state'='open' AND __PERM_PMS_CASHIER__ AND iam_same_person(pr.data->>'userId',recipient.user_id,pr.company_id))
        OR (pr.data->>'state'='closed' AND (pr.data->>'variance')::bigint<>0 AND (__PERM_PMS_APPROVE__ OR __PERM_PMS_AUDIT__))))
      OR (pr.kind='night' AND pr.data->>'state'='blocked' AND __PERM_PMS_AUDIT__)
    )) SELECT pr.*,CASE WHEN pr.kind='stay' THEN CASE WHEN pr.data->>'state'='reserved' THEN 'arrivals' ELSE 'departures' END
    WHEN pr.kind='task' THEN CASE WHEN pr.data->>'state'='clean' THEN 'inspection' ELSE 'housekeeping' END
    WHEN pr.kind='room' THEN CASE WHEN pr.data->>'cleanliness'='clean' THEN 'inspection' ELSE 'housekeeping' END
    WHEN pr.kind='transfer' THEN 'transfers' WHEN pr.kind='correction' THEN 'corrections' WHEN pr.kind='refund' THEN 'refunds'
    WHEN pr.kind='shift' THEN CASE WHEN pr.data->>'state'='closed' THEN 'variance' ELSE 'shift' END ELSE 'night' END label,COALESCE((pr.kind='night' OR (pr.kind='shift' AND pr.data->>'state'='closed') OR pr.data->>'priority'='urgent'
    OR (pr.kind='stay' AND pr.data->>'state'='in_house' AND pr.data->>'departure'<pr.business_date)),FALSE) urgent,(CASE WHEN pr.kind='transfer' THEN __PERM_FINANCE_APPROVE__ AND NOT iam_same_person(pr.data->>'recordedBy',recipient.user_id,pr.company_id)
    WHEN pr.kind='refund' AND pr.data->>'state'='approved' THEN __PERM_PMS_CASHIER__
    WHEN pr.kind IN ('refund','correction') THEN __PERM_PMS_APPROVE__ AND NOT iam_same_person(pr.data->>'requestedBy',recipient.user_id,pr.company_id)
    WHEN pr.kind='shift' AND pr.data->>'state'='closed' THEN __PERM_PMS_APPROVE__
    WHEN pr.kind='task' AND pr.data->>'state'='clean' THEN __PERM_PMS_INSPECT__ AND NOT iam_same_person(pr.data->>'completedBy',recipient.user_id,pr.company_id)
    ELSE TRUE END) actionable,
      rr.data_json::jsonb->>'number' room_number,
      CASE WHEN COALESCE((pr.kind='night' OR (pr.kind='shift' AND pr.data->>'state'='closed') OR pr.data->>'priority'='urgent'
    OR (pr.kind='stay' AND pr.data->>'state'='in_house' AND pr.data->>'departure'<pr.business_date)),FALSE) THEN '0' ELSE '1' END || lpad(pr.updated_at::text,16,'0') page_key
    FROM operational pr CROSS JOIN (SELECT ?::text user_id) recipient
    LEFT JOIN pms_records rr ON rr.property_id=pr.property_id AND rr.id=pr.data->>'roomId' AND rr.kind='room'
    WHERE EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=recipient.user_id AND pa.company_id=pr.company_id
    AND pa.id=?::text
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    ))
    
    AND (?::text IS NULL OR (CASE WHEN pr.kind='stay' THEN CASE WHEN pr.data->>'state'='reserved' THEN 'arrivals' ELSE 'departures' END
    WHEN pr.kind='task' THEN CASE WHEN pr.data->>'state'='clean' THEN 'inspection' ELSE 'housekeeping' END
    WHEN pr.kind='room' THEN CASE WHEN pr.data->>'cleanliness'='clean' THEN 'inspection' ELSE 'housekeeping' END
    WHEN pr.kind='transfer' THEN 'transfers' WHEN pr.kind='correction' THEN 'corrections' WHEN pr.kind='refund' THEN 'refunds'
    WHEN pr.kind='shift' THEN CASE WHEN pr.data->>'state'='closed' THEN 'variance' ELSE 'shift' END ELSE 'night' END)=?)"#;
pub const HOME_TASKS_MINE: &str = r#"WITH operational AS MATERIALIZED (
    SELECT pr.*
    FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr CROSS JOIN (SELECT ?::text user_id) recipient
    WHERE pr.company_id=? AND (?::text IS NULL OR pr.branch_id=?) AND (?::text IS NULL OR pr.property_id=?)
      AND (
      (pr.kind='stay' AND __PERM_PMS_FRONTDESK__ AND ((pr.data->>'state'='reserved' AND pr.data->>'arrival'<=pr.business_date)
        OR (pr.data->>'state'='in_house' AND pr.data->>'departure'<=pr.business_date)))
      OR (pr.kind='task' AND pr.data->>'state' NOT IN ('done','superseded')
        AND (__PERM_PMS_HOUSEKEEPING__ OR __PERM_PMS_INSPECT__ OR __PERM_PMS_MAINTENANCE__))
      OR (pr.kind='room' AND pr.data->>'active'='true' AND pr.data->>'cleanliness' IN ('dirty','clean')
        AND NOT EXISTS(SELECT 1 FROM pms_records t WHERE t.property_id=pr.property_id AND t.kind='task'
          AND t.data_json::jsonb->>'roomId'=pr.id AND t.data_json::jsonb->>'state' NOT IN ('done','superseded'))
        AND ((__PERM_PMS_HOUSEKEEPING__ AND pr.data->>'cleanliness'='dirty') OR (__PERM_PMS_INSPECT__ AND pr.data->>'cleanliness'='clean')))
      OR (pr.kind='transfer' AND pr.data->>'state'='pending' AND ((__PERM_FINANCE_APPROVE__ AND NOT iam_same_person(pr.data->>'recordedBy',recipient.user_id,pr.company_id)) OR (__PERM_PMS_CASHIER__ AND iam_same_person(pr.data->>'recordedBy',recipient.user_id,pr.company_id))))
      OR (pr.kind IN ('refund','correction') AND pr.data->>'state' IN ('requested','pending')
        AND ((__PERM_PMS_APPROVE__ AND NOT iam_same_person(pr.data->>'requestedBy',recipient.user_id,pr.company_id)) OR (__PERM_PMS_CASHIER__ AND iam_same_person(pr.data->>'requestedBy',recipient.user_id,pr.company_id))))
      OR (pr.kind='refund' AND pr.data->>'state'='approved' AND __PERM_PMS_CASHIER__)
      OR (pr.kind='shift' AND ((pr.data->>'state'='open' AND __PERM_PMS_CASHIER__ AND iam_same_person(pr.data->>'userId',recipient.user_id,pr.company_id))
        OR (pr.data->>'state'='closed' AND (pr.data->>'variance')::bigint<>0 AND (__PERM_PMS_APPROVE__ OR __PERM_PMS_AUDIT__))))
      OR (pr.kind='night' AND pr.data->>'state'='blocked' AND __PERM_PMS_AUDIT__)
    )) SELECT pr.*,CASE WHEN pr.kind='stay' THEN CASE WHEN pr.data->>'state'='reserved' THEN 'arrivals' ELSE 'departures' END
    WHEN pr.kind='task' THEN CASE WHEN pr.data->>'state'='clean' THEN 'inspection' ELSE 'housekeeping' END
    WHEN pr.kind='room' THEN CASE WHEN pr.data->>'cleanliness'='clean' THEN 'inspection' ELSE 'housekeeping' END
    WHEN pr.kind='transfer' THEN 'transfers' WHEN pr.kind='correction' THEN 'corrections' WHEN pr.kind='refund' THEN 'refunds'
    WHEN pr.kind='shift' THEN CASE WHEN pr.data->>'state'='closed' THEN 'variance' ELSE 'shift' END ELSE 'night' END label,COALESCE((pr.kind='night' OR (pr.kind='shift' AND pr.data->>'state'='closed') OR pr.data->>'priority'='urgent'
    OR (pr.kind='stay' AND pr.data->>'state'='in_house' AND pr.data->>'departure'<pr.business_date)),FALSE) urgent,(CASE WHEN pr.kind='transfer' THEN __PERM_FINANCE_APPROVE__ AND NOT iam_same_person(pr.data->>'recordedBy',recipient.user_id,pr.company_id)
    WHEN pr.kind='refund' AND pr.data->>'state'='approved' THEN __PERM_PMS_CASHIER__
    WHEN pr.kind IN ('refund','correction') THEN __PERM_PMS_APPROVE__ AND NOT iam_same_person(pr.data->>'requestedBy',recipient.user_id,pr.company_id)
    WHEN pr.kind='shift' AND pr.data->>'state'='closed' THEN __PERM_PMS_APPROVE__
    WHEN pr.kind='task' AND pr.data->>'state'='clean' THEN __PERM_PMS_INSPECT__ AND NOT iam_same_person(pr.data->>'completedBy',recipient.user_id,pr.company_id)
    ELSE TRUE END) actionable,
      rr.data_json::jsonb->>'number' room_number,
      CASE WHEN COALESCE((pr.kind='night' OR (pr.kind='shift' AND pr.data->>'state'='closed') OR pr.data->>'priority'='urgent'
    OR (pr.kind='stay' AND pr.data->>'state'='in_house' AND pr.data->>'departure'<pr.business_date)),FALSE) THEN '0' ELSE '1' END || lpad(pr.updated_at::text,16,'0') page_key
    FROM operational pr CROSS JOIN (SELECT ?::text user_id) recipient
    LEFT JOIN pms_records rr ON rr.property_id=pr.property_id AND rr.id=pr.data->>'roomId' AND rr.kind='room'
    WHERE EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=recipient.user_id AND pa.company_id=pr.company_id
    AND pa.id=?::text
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    ))
    AND ((CASE WHEN pr.kind='transfer' THEN __PERM_FINANCE_APPROVE__ AND NOT iam_same_person(pr.data->>'recordedBy',recipient.user_id,pr.company_id)
    WHEN pr.kind='refund' AND pr.data->>'state'='approved' THEN __PERM_PMS_CASHIER__
    WHEN pr.kind IN ('refund','correction') THEN __PERM_PMS_APPROVE__ AND NOT iam_same_person(pr.data->>'requestedBy',recipient.user_id,pr.company_id)
    WHEN pr.kind='shift' AND pr.data->>'state'='closed' THEN __PERM_PMS_APPROVE__
    WHEN pr.kind='task' AND pr.data->>'state'='clean' THEN __PERM_PMS_INSPECT__ AND NOT iam_same_person(pr.data->>'completedBy',recipient.user_id,pr.company_id)
    ELSE TRUE END)) AND (pr.kind<>'task' OR pr.data->>'state'='clean' OR pr.data->>'assigneeId'=recipient.user_id OR COALESCE(pr.data->>'assigneeId','')='')
    AND (?::text IS NULL OR (CASE WHEN pr.kind='stay' THEN CASE WHEN pr.data->>'state'='reserved' THEN 'arrivals' ELSE 'departures' END
    WHEN pr.kind='task' THEN CASE WHEN pr.data->>'state'='clean' THEN 'inspection' ELSE 'housekeeping' END
    WHEN pr.kind='room' THEN CASE WHEN pr.data->>'cleanliness'='clean' THEN 'inspection' ELSE 'housekeeping' END
    WHEN pr.kind='transfer' THEN 'transfers' WHEN pr.kind='correction' THEN 'corrections' WHEN pr.kind='refund' THEN 'refunds'
    WHEN pr.kind='shift' THEN CASE WHEN pr.data->>'state'='closed' THEN 'variance' ELSE 'shift' END ELSE 'night' END)=?)"#;
pub const SOCIAL_RELEASE_NEW: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((TRUE AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) ELSE FALSE END)) OR (FALSE))))"#;
pub const SOCIAL_RELEASE_PROD_NEW: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) ELSE FALSE END)) OR (FALSE))))"#;
pub const SOCIAL_RELEASE_PROD_NEW_ISOLATED: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND __FINANCE_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND __POS_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) ELSE FALSE END)) OR (FALSE))))"#;
pub const SOCIAL_RELEASE_PROD_NEW_UNBUILT: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>social_purchase_actor.now_ms)))) ELSE FALSE END)) OR (FALSE))))"#;
pub const SOCIAL_RELEASE_SETTLE: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((TRUE AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) ELSE FALSE END)) OR (FALSE))))"#;
pub const SOCIAL_RELEASE_PROD_SETTLE: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) ELSE FALSE END)) OR (FALSE))))"#;
pub const SOCIAL_RELEASE_PROD_SETTLE_ISOLATED: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND __FINANCE_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND __POS_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) ELSE FALSE END)) OR (FALSE))))"#;
pub const SOCIAL_RELEASE_PROD_SETTLE_UNBUILT: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=social_pms_source.company_id AND purchase.package_id='pms' AND purchase.package_version=1 AND purchase.starts_at<=social_purchase_actor.now_ms AND purchase.state<>'inactive'))) ELSE FALSE END)) OR (FALSE))))"#;
pub const SOCIAL_RELEASE_HISTORY: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((TRUE AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) ELSE FALSE END)) OR (social_pms_source.kind IN('guest_account','transfer') AND iam_role_allows(social_purchase_actor.role,social_pms_source.company_id,'finance.read') AND TRUE AND (((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='finance' AND purchase.package_version=1))))))))"#;
pub const SOCIAL_RELEASE_PROD_HISTORY: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) ELSE FALSE END)) OR (social_pms_source.kind IN('guest_account','transfer') AND iam_role_allows(social_purchase_actor.role,social_pms_source.company_id,'finance.read') AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND (((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='finance' AND purchase.package_version=1))))))))"#;
pub const SOCIAL_RELEASE_PROD_HISTORY_ISOLATED: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND __FINANCE_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND __POS_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) ELSE FALSE END)) OR (social_pms_source.kind IN('guest_account','transfer') AND iam_role_allows(social_purchase_actor.role,social_pms_source.company_id,'finance.read') AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND __FINANCE_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND __POS_THB_ONLY__
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)) AND (((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='finance' AND purchase.package_version=1))))))))"#;
pub const SOCIAL_RELEASE_PROD_HISTORY_UNBUILT: &str = r#"WITH social_purchase_actor AS(SELECT ?::text role,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 WHERE NOT EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) social_pms_source CROSS JOIN social_purchase_actor WHERE social_pms_source.company_id=? AND social_pms_source.id IN(SELECT jsonb_array_elements_text(?::jsonb)) AND NOT (((EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='pms' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND (CASE social_pms_source.kind WHEN 'reservation' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'stay' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'room' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'block' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'task' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'guest_account' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'refund' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'correction' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'transfer' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'shift' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) WHEN 'night' THEN ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) ELSE FALSE END)) OR (social_pms_source.kind IN('guest_account','transfer') AND iam_role_allows(social_purchase_actor.role,social_pms_source.company_id,'finance.read') AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=social_pms_source.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND (((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1))) OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=social_pms_source.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=social_pms_source.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='finance' AND purchase.package_version=1))))))))"#;
pub const EXEC_METRIC_HOTEL_ROOMS: &str = r#"SELECT p.name label,count(*)::text value FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='room' GROUP BY p.id,p.name ORDER BY 1"#;
pub const EXEC_METRIC_OCCUPANCY_DEFAULT: &str = r#"SELECT 'Hotel occupancy' label,
        COALESCE(sum(CASE WHEN (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END),0)::text denominator,
        count(*) FILTER (WHERE NOT (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END))::text partial_count
      FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night'
        AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_OCCUPANCY_MONTH: &str = r#"SELECT substring(r.data_json::jsonb->>'date',1,7) label,
        COALESCE(sum(CASE WHEN (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END),0)::text denominator,
        count(*) FILTER (WHERE NOT (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END))::text partial_count
      FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night'
        AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_OCCUPANCY_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=p.branch_id AND n.company_id=p.company_id),'Unassigned branch') label,
        COALESCE(sum(CASE WHEN (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END),0)::text denominator,
        count(*) FILTER (WHERE NOT (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END))::text partial_count
      FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night'
        AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_OCCUPANCY_PROPERTY: &str = r#"SELECT p.name label,
        COALESCE(sum(CASE WHEN (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END),0)::text denominator,
        count(*) FILTER (WHERE NOT (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END))::text partial_count
      FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND r.kind='night'
        AND r.data_json::jsonb->>'state'='completed' AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_ADR_DEFAULT: &str = r#"WITH RECURSIVE scoped_properties AS (
        SELECT id,company_id,branch_id,name,config_json FROM pms_properties
        WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND config_json::jsonb->>'currency'=?
      ), candidate_entries AS (
        SELECT e.id,e.property_id,e.data_json::jsonb->>'date' business_date,
          e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'net' net_raw,
          e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
        FROM pms_records e JOIN scoped_properties p ON p.id=e.property_id
        WHERE e.kind='entry' AND e.data_json::jsonb->>'date' BETWEEN ? AND ?
          AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
      ), entry_lineage(entry_id,property_id,business_date,net_raw,current_id,source_key,original_id,visited) AS (
        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
        UNION ALL
        SELECT l.entry_id,l.property_id,l.business_date,l.net_raw,parent.id,
          parent.data_json::jsonb->>'sourceKey',parent.data_json::jsonb->>'originalId',l.visited||parent.id
        FROM entry_lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
        WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
      ), room_revenue AS (
        SELECT e.property_id,e.business_date,
          COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0) revenue_minor,
          count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$') invalid_revenue_count
        FROM candidate_entries e
        WHERE EXISTS(SELECT 1 FROM entry_lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')
        GROUP BY e.property_id,e.business_date
      ), audit_nights AS (
        SELECT r.id,r.property_id,p.branch_id,p.name,r.data_json::jsonb->>'date' business_date,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END capacity,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END sold,
          (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) valid_metrics
        FROM pms_records r JOIN scoped_properties p ON p.id=r.property_id
        WHERE r.kind='night' AND r.data_json::jsonb->>'state'='completed'
          AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      )
      SELECT 'Hotel ADR' label,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.revenue_minor,0::numeric) ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN n.sold ELSE 0::numeric END),0)::text denominator,
        (count(*) FILTER (WHERE NOT n.valid_metrics)+COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.invalid_revenue_count,0) ELSE 0 END),0))::text partial_count
      FROM audit_nights n JOIN scoped_properties p ON p.id=n.property_id
      LEFT JOIN room_revenue rr ON rr.property_id=n.property_id AND rr.business_date=n.business_date
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_ADR_MONTH: &str = r#"WITH RECURSIVE scoped_properties AS (
        SELECT id,company_id,branch_id,name,config_json FROM pms_properties
        WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND config_json::jsonb->>'currency'=?
      ), candidate_entries AS (
        SELECT e.id,e.property_id,e.data_json::jsonb->>'date' business_date,
          e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'net' net_raw,
          e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
        FROM pms_records e JOIN scoped_properties p ON p.id=e.property_id
        WHERE e.kind='entry' AND e.data_json::jsonb->>'date' BETWEEN ? AND ?
          AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
      ), entry_lineage(entry_id,property_id,business_date,net_raw,current_id,source_key,original_id,visited) AS (
        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
        UNION ALL
        SELECT l.entry_id,l.property_id,l.business_date,l.net_raw,parent.id,
          parent.data_json::jsonb->>'sourceKey',parent.data_json::jsonb->>'originalId',l.visited||parent.id
        FROM entry_lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
        WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
      ), room_revenue AS (
        SELECT e.property_id,e.business_date,
          COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0) revenue_minor,
          count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$') invalid_revenue_count
        FROM candidate_entries e
        WHERE EXISTS(SELECT 1 FROM entry_lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')
        GROUP BY e.property_id,e.business_date
      ), audit_nights AS (
        SELECT r.id,r.property_id,p.branch_id,p.name,r.data_json::jsonb->>'date' business_date,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END capacity,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END sold,
          (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) valid_metrics
        FROM pms_records r JOIN scoped_properties p ON p.id=r.property_id
        WHERE r.kind='night' AND r.data_json::jsonb->>'state'='completed'
          AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      )
      SELECT substring(n.business_date,1,7) label,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.revenue_minor,0::numeric) ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN n.sold ELSE 0::numeric END),0)::text denominator,
        (count(*) FILTER (WHERE NOT n.valid_metrics)+COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.invalid_revenue_count,0) ELSE 0 END),0))::text partial_count
      FROM audit_nights n JOIN scoped_properties p ON p.id=n.property_id
      LEFT JOIN room_revenue rr ON rr.property_id=n.property_id AND rr.business_date=n.business_date
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_ADR_BRANCH: &str = r#"WITH RECURSIVE scoped_properties AS (
        SELECT id,company_id,branch_id,name,config_json FROM pms_properties
        WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND config_json::jsonb->>'currency'=?
      ), candidate_entries AS (
        SELECT e.id,e.property_id,e.data_json::jsonb->>'date' business_date,
          e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'net' net_raw,
          e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
        FROM pms_records e JOIN scoped_properties p ON p.id=e.property_id
        WHERE e.kind='entry' AND e.data_json::jsonb->>'date' BETWEEN ? AND ?
          AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
      ), entry_lineage(entry_id,property_id,business_date,net_raw,current_id,source_key,original_id,visited) AS (
        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
        UNION ALL
        SELECT l.entry_id,l.property_id,l.business_date,l.net_raw,parent.id,
          parent.data_json::jsonb->>'sourceKey',parent.data_json::jsonb->>'originalId',l.visited||parent.id
        FROM entry_lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
        WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
      ), room_revenue AS (
        SELECT e.property_id,e.business_date,
          COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0) revenue_minor,
          count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$') invalid_revenue_count
        FROM candidate_entries e
        WHERE EXISTS(SELECT 1 FROM entry_lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')
        GROUP BY e.property_id,e.business_date
      ), audit_nights AS (
        SELECT r.id,r.property_id,p.branch_id,p.name,r.data_json::jsonb->>'date' business_date,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END capacity,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END sold,
          (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) valid_metrics
        FROM pms_records r JOIN scoped_properties p ON p.id=r.property_id
        WHERE r.kind='night' AND r.data_json::jsonb->>'state'='completed'
          AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      )
      SELECT COALESCE((SELECT n2.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n2 WHERE n2.id=p.branch_id AND n2.company_id=p.company_id),'Unassigned branch') label,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.revenue_minor,0::numeric) ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN n.sold ELSE 0::numeric END),0)::text denominator,
        (count(*) FILTER (WHERE NOT n.valid_metrics)+COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.invalid_revenue_count,0) ELSE 0 END),0))::text partial_count
      FROM audit_nights n JOIN scoped_properties p ON p.id=n.property_id
      LEFT JOIN room_revenue rr ON rr.property_id=n.property_id AND rr.business_date=n.business_date
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_ADR_PROPERTY: &str = r#"WITH RECURSIVE scoped_properties AS (
        SELECT id,company_id,branch_id,name,config_json FROM pms_properties
        WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND config_json::jsonb->>'currency'=?
      ), candidate_entries AS (
        SELECT e.id,e.property_id,e.data_json::jsonb->>'date' business_date,
          e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'net' net_raw,
          e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
        FROM pms_records e JOIN scoped_properties p ON p.id=e.property_id
        WHERE e.kind='entry' AND e.data_json::jsonb->>'date' BETWEEN ? AND ?
          AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
      ), entry_lineage(entry_id,property_id,business_date,net_raw,current_id,source_key,original_id,visited) AS (
        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
        UNION ALL
        SELECT l.entry_id,l.property_id,l.business_date,l.net_raw,parent.id,
          parent.data_json::jsonb->>'sourceKey',parent.data_json::jsonb->>'originalId',l.visited||parent.id
        FROM entry_lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
        WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
      ), room_revenue AS (
        SELECT e.property_id,e.business_date,
          COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0) revenue_minor,
          count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$') invalid_revenue_count
        FROM candidate_entries e
        WHERE EXISTS(SELECT 1 FROM entry_lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')
        GROUP BY e.property_id,e.business_date
      ), audit_nights AS (
        SELECT r.id,r.property_id,p.branch_id,p.name,r.data_json::jsonb->>'date' business_date,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END capacity,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END sold,
          (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) valid_metrics
        FROM pms_records r JOIN scoped_properties p ON p.id=r.property_id
        WHERE r.kind='night' AND r.data_json::jsonb->>'state'='completed'
          AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      )
      SELECT p.name label,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.revenue_minor,0::numeric) ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN n.sold ELSE 0::numeric END),0)::text denominator,
        (count(*) FILTER (WHERE NOT n.valid_metrics)+COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.invalid_revenue_count,0) ELSE 0 END),0))::text partial_count
      FROM audit_nights n JOIN scoped_properties p ON p.id=n.property_id
      LEFT JOIN room_revenue rr ON rr.property_id=n.property_id AND rr.business_date=n.business_date
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_REVPAR_DEFAULT: &str = r#"WITH RECURSIVE scoped_properties AS (
        SELECT id,company_id,branch_id,name,config_json FROM pms_properties
        WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND config_json::jsonb->>'currency'=?
      ), candidate_entries AS (
        SELECT e.id,e.property_id,e.data_json::jsonb->>'date' business_date,
          e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'net' net_raw,
          e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
        FROM pms_records e JOIN scoped_properties p ON p.id=e.property_id
        WHERE e.kind='entry' AND e.data_json::jsonb->>'date' BETWEEN ? AND ?
          AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
      ), entry_lineage(entry_id,property_id,business_date,net_raw,current_id,source_key,original_id,visited) AS (
        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
        UNION ALL
        SELECT l.entry_id,l.property_id,l.business_date,l.net_raw,parent.id,
          parent.data_json::jsonb->>'sourceKey',parent.data_json::jsonb->>'originalId',l.visited||parent.id
        FROM entry_lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
        WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
      ), room_revenue AS (
        SELECT e.property_id,e.business_date,
          COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0) revenue_minor,
          count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$') invalid_revenue_count
        FROM candidate_entries e
        WHERE EXISTS(SELECT 1 FROM entry_lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')
        GROUP BY e.property_id,e.business_date
      ), audit_nights AS (
        SELECT r.id,r.property_id,p.branch_id,p.name,r.data_json::jsonb->>'date' business_date,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END capacity,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END sold,
          (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) valid_metrics
        FROM pms_records r JOIN scoped_properties p ON p.id=r.property_id
        WHERE r.kind='night' AND r.data_json::jsonb->>'state'='completed'
          AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      )
      SELECT 'Hotel RevPAR' label,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.revenue_minor,0::numeric) ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN n.capacity ELSE 0::numeric END),0)::text denominator,
        (count(*) FILTER (WHERE NOT n.valid_metrics)+COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.invalid_revenue_count,0) ELSE 0 END),0))::text partial_count
      FROM audit_nights n JOIN scoped_properties p ON p.id=n.property_id
      LEFT JOIN room_revenue rr ON rr.property_id=n.property_id AND rr.business_date=n.business_date
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_REVPAR_MONTH: &str = r#"WITH RECURSIVE scoped_properties AS (
        SELECT id,company_id,branch_id,name,config_json FROM pms_properties
        WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND config_json::jsonb->>'currency'=?
      ), candidate_entries AS (
        SELECT e.id,e.property_id,e.data_json::jsonb->>'date' business_date,
          e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'net' net_raw,
          e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
        FROM pms_records e JOIN scoped_properties p ON p.id=e.property_id
        WHERE e.kind='entry' AND e.data_json::jsonb->>'date' BETWEEN ? AND ?
          AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
      ), entry_lineage(entry_id,property_id,business_date,net_raw,current_id,source_key,original_id,visited) AS (
        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
        UNION ALL
        SELECT l.entry_id,l.property_id,l.business_date,l.net_raw,parent.id,
          parent.data_json::jsonb->>'sourceKey',parent.data_json::jsonb->>'originalId',l.visited||parent.id
        FROM entry_lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
        WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
      ), room_revenue AS (
        SELECT e.property_id,e.business_date,
          COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0) revenue_minor,
          count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$') invalid_revenue_count
        FROM candidate_entries e
        WHERE EXISTS(SELECT 1 FROM entry_lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')
        GROUP BY e.property_id,e.business_date
      ), audit_nights AS (
        SELECT r.id,r.property_id,p.branch_id,p.name,r.data_json::jsonb->>'date' business_date,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END capacity,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END sold,
          (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) valid_metrics
        FROM pms_records r JOIN scoped_properties p ON p.id=r.property_id
        WHERE r.kind='night' AND r.data_json::jsonb->>'state'='completed'
          AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      )
      SELECT substring(n.business_date,1,7) label,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.revenue_minor,0::numeric) ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN n.capacity ELSE 0::numeric END),0)::text denominator,
        (count(*) FILTER (WHERE NOT n.valid_metrics)+COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.invalid_revenue_count,0) ELSE 0 END),0))::text partial_count
      FROM audit_nights n JOIN scoped_properties p ON p.id=n.property_id
      LEFT JOIN room_revenue rr ON rr.property_id=n.property_id AND rr.business_date=n.business_date
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_REVPAR_BRANCH: &str = r#"WITH RECURSIVE scoped_properties AS (
        SELECT id,company_id,branch_id,name,config_json FROM pms_properties
        WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND config_json::jsonb->>'currency'=?
      ), candidate_entries AS (
        SELECT e.id,e.property_id,e.data_json::jsonb->>'date' business_date,
          e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'net' net_raw,
          e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
        FROM pms_records e JOIN scoped_properties p ON p.id=e.property_id
        WHERE e.kind='entry' AND e.data_json::jsonb->>'date' BETWEEN ? AND ?
          AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
      ), entry_lineage(entry_id,property_id,business_date,net_raw,current_id,source_key,original_id,visited) AS (
        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
        UNION ALL
        SELECT l.entry_id,l.property_id,l.business_date,l.net_raw,parent.id,
          parent.data_json::jsonb->>'sourceKey',parent.data_json::jsonb->>'originalId',l.visited||parent.id
        FROM entry_lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
        WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
      ), room_revenue AS (
        SELECT e.property_id,e.business_date,
          COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0) revenue_minor,
          count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$') invalid_revenue_count
        FROM candidate_entries e
        WHERE EXISTS(SELECT 1 FROM entry_lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')
        GROUP BY e.property_id,e.business_date
      ), audit_nights AS (
        SELECT r.id,r.property_id,p.branch_id,p.name,r.data_json::jsonb->>'date' business_date,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END capacity,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END sold,
          (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) valid_metrics
        FROM pms_records r JOIN scoped_properties p ON p.id=r.property_id
        WHERE r.kind='night' AND r.data_json::jsonb->>'state'='completed'
          AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      )
      SELECT COALESCE((SELECT n2.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n2 WHERE n2.id=p.branch_id AND n2.company_id=p.company_id),'Unassigned branch') label,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.revenue_minor,0::numeric) ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN n.capacity ELSE 0::numeric END),0)::text denominator,
        (count(*) FILTER (WHERE NOT n.valid_metrics)+COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.invalid_revenue_count,0) ELSE 0 END),0))::text partial_count
      FROM audit_nights n JOIN scoped_properties p ON p.id=n.property_id
      LEFT JOIN room_revenue rr ON rr.property_id=n.property_id AND rr.business_date=n.business_date
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_REVPAR_PROPERTY: &str = r#"WITH RECURSIVE scoped_properties AS (
        SELECT id,company_id,branch_id,name,config_json FROM pms_properties
        WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND config_json::jsonb->>'currency'=?
      ), candidate_entries AS (
        SELECT e.id,e.property_id,e.data_json::jsonb->>'date' business_date,
          e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'net' net_raw,
          e.data_json::jsonb->>'sourceKey' source_key,e.data_json::jsonb->>'originalId' original_id
        FROM pms_records e JOIN scoped_properties p ON p.id=e.property_id
        WHERE e.kind='entry' AND e.data_json::jsonb->>'date' BETWEEN ? AND ?
          AND e.data_json::jsonb->>'kind' IN ('charge','adjustment')
      ), entry_lineage(entry_id,property_id,business_date,net_raw,current_id,source_key,original_id,visited) AS (
        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries
        UNION ALL
        SELECT l.entry_id,l.property_id,l.business_date,l.net_raw,parent.id,
          parent.data_json::jsonb->>'sourceKey',parent.data_json::jsonb->>'originalId',l.visited||parent.id
        FROM entry_lineage l JOIN pms_records parent ON parent.id=l.original_id AND parent.property_id=l.property_id AND parent.kind='entry'
        WHERE COALESCE(l.source_key,'') NOT LIKE 'night:%' AND NOT (parent.id=ANY(l.visited))
      ), room_revenue AS (
        SELECT e.property_id,e.business_date,
          COALESCE(sum(CASE WHEN e.net_raw ~ '^-?(0|[1-9][0-9]*)$' THEN e.net_raw::numeric ELSE 0::numeric END),0) revenue_minor,
          count(*) FILTER (WHERE e.net_raw IS NULL OR e.net_raw !~ '^-?(0|[1-9][0-9]*)$') invalid_revenue_count
        FROM candidate_entries e
        WHERE EXISTS(SELECT 1 FROM entry_lineage l WHERE l.entry_id=e.id AND l.source_key LIKE 'night:%')
        GROUP BY e.property_id,e.business_date
      ), audit_nights AS (
        SELECT r.id,r.property_id,p.branch_id,p.name,r.data_json::jsonb->>'date' business_date,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' THEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE 0::numeric END capacity,
          CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric ELSE 0::numeric END sold,
          (CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity') ~ '^[1-9][0-9]{0,8}$' AND (r.data_json::jsonb->'roomMetrics'->>'sold') ~ '^(0|[1-9][0-9]{0,8})$' THEN CASE WHEN (r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric>0 THEN (r.data_json::jsonb->'roomMetrics'->>'sold')::numeric<=(r.data_json::jsonb->'roomMetrics'->>'capacity')::numeric ELSE FALSE END ELSE FALSE END) valid_metrics
        FROM pms_records r JOIN scoped_properties p ON p.id=r.property_id
        WHERE r.kind='night' AND r.data_json::jsonb->>'state'='completed'
          AND r.data_json::jsonb->>'date' BETWEEN ? AND ?
      )
      SELECT p.name label,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.revenue_minor,0::numeric) ELSE 0::numeric END),0)::text numerator,
        COALESCE(sum(CASE WHEN n.valid_metrics THEN n.capacity ELSE 0::numeric END),0)::text denominator,
        (count(*) FILTER (WHERE NOT n.valid_metrics)+COALESCE(sum(CASE WHEN n.valid_metrics THEN COALESCE(rr.invalid_revenue_count,0) ELSE 0 END),0))::text partial_count
      FROM audit_nights n JOIN scoped_properties p ON p.id=n.property_id
      LEFT JOIN room_revenue rr ON rr.property_id=n.property_id AND rr.business_date=n.business_date
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_GUEST_ACCOUNT_BALANCE_DEFAULT: &str = r#"SELECT 'Open guest account balances' label,
        COALESCE(sum(l.debit_minor::numeric-l.credit_minor::numeric),0)::text value
      FROM pms_properties p
      JOIN pms_records f ON f.property_id=p.id AND f.kind='guest_account'
        AND f.data_json::jsonb->>'state' IN ('open','credit')
      JOIN pms_records e ON e.property_id=p.id AND e.kind='entry'
        AND e.data_json::jsonb->>'guestAccountId'=f.id
      JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
      JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=pp.journal_id AND j.status='posted'
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=j.id
        AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND p.config_json::jsonb->>'currency'=?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_GUEST_ACCOUNT_BALANCE_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=p.branch_id AND n.company_id=p.company_id),'Unassigned branch') label,
        COALESCE(sum(l.debit_minor::numeric-l.credit_minor::numeric),0)::text value
      FROM pms_properties p
      JOIN pms_records f ON f.property_id=p.id AND f.kind='guest_account'
        AND f.data_json::jsonb->>'state' IN ('open','credit')
      JOIN pms_records e ON e.property_id=p.id AND e.kind='entry'
        AND e.data_json::jsonb->>'guestAccountId'=f.id
      JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
      JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=pp.journal_id AND j.status='posted'
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=j.id
        AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND p.config_json::jsonb->>'currency'=?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_GUEST_ACCOUNT_BALANCE_PROPERTY: &str = r#"SELECT p.name label,
        COALESCE(sum(l.debit_minor::numeric-l.credit_minor::numeric),0)::text value
      FROM pms_properties p
      JOIN pms_records f ON f.property_id=p.id AND f.kind='guest_account'
        AND f.data_json::jsonb->>'state' IN ('open','credit')
      JOIN pms_records e ON e.property_id=p.id AND e.kind='entry'
        AND e.data_json::jsonb->>'guestAccountId'=f.id
      JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
      JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=pp.journal_id AND j.status='posted'
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.journal_id=j.id
        AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND p.config_json::jsonb->>'currency'=?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_GUEST_ACCOUNT_BALANCE_DEFAULT_ISOLATED: &str = r#"SELECT 'Open guest account balances' label,
        COALESCE(sum(l.debit_minor::numeric-l.credit_minor::numeric),0)::text value
      FROM pms_properties p
      JOIN pms_records f ON f.property_id=p.id AND f.kind='guest_account'
        AND f.data_json::jsonb->>'state' IN ('open','credit')
      JOIN pms_records e ON e.property_id=p.id AND e.kind='entry'
        AND e.data_json::jsonb->>'guestAccountId'=f.id
      JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
      JOIN jsonb_to_recordset(?::jsonb) AS l(journal_id text,account_id text,debit_minor bigint,credit_minor bigint) ON l.journal_id=pp.journal_id
        AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND p.config_json::jsonb->>'currency'=?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_GUEST_ACCOUNT_BALANCE_BRANCH_ISOLATED: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=p.branch_id AND n.company_id=p.company_id),'Unassigned branch') label,
        COALESCE(sum(l.debit_minor::numeric-l.credit_minor::numeric),0)::text value
      FROM pms_properties p
      JOIN pms_records f ON f.property_id=p.id AND f.kind='guest_account'
        AND f.data_json::jsonb->>'state' IN ('open','credit')
      JOIN pms_records e ON e.property_id=p.id AND e.kind='entry'
        AND e.data_json::jsonb->>'guestAccountId'=f.id
      JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
      JOIN jsonb_to_recordset(?::jsonb) AS l(journal_id text,account_id text,debit_minor bigint,credit_minor bigint) ON l.journal_id=pp.journal_id
        AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND p.config_json::jsonb->>'currency'=?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_GUEST_ACCOUNT_BALANCE_PROPERTY_ISOLATED: &str = r#"SELECT p.name label,
        COALESCE(sum(l.debit_minor::numeric-l.credit_minor::numeric),0)::text value
      FROM pms_properties p
      JOIN pms_records f ON f.property_id=p.id AND f.kind='guest_account'
        AND f.data_json::jsonb->>'state' IN ('open','credit')
      JOIN pms_records e ON e.property_id=p.id AND e.kind='entry'
        AND e.data_json::jsonb->>'guestAccountId'=f.id
      JOIN pms_postings pp ON pp.property_id=p.id AND pp.record_id=e.id
      JOIN jsonb_to_recordset(?::jsonb) AS l(journal_id text,account_id text,debit_minor bigint,credit_minor bigint) ON l.journal_id=pp.journal_id
        AND l.account_id=p.config_json::jsonb->'accounts'->>'receivable'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND p.config_json::jsonb->>'currency'=?
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_NIGHT_AUDIT_BLOCKERS_DEFAULT: &str = r#"SELECT 'Blocked Night Audit jobs' label,count(*)::text value
      FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
      JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id AND r.kind='night'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND j.business_date BETWEEN ? AND ? AND j.state='blocked'
        AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked'
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_NIGHT_AUDIT_BLOCKERS_MONTH: &str = r#"SELECT substring(j.business_date,1,7) label,count(*)::text value
      FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
      JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id AND r.kind='night'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND j.business_date BETWEEN ? AND ? AND j.state='blocked'
        AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked'
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_NIGHT_AUDIT_BLOCKERS_STATUS: &str = r#"SELECT COALESCE(j.error_code,'PMS_JOB_FAILED') label,count(*)::text value
      FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
      JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id AND r.kind='night'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND j.business_date BETWEEN ? AND ? AND j.state='blocked'
        AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked'
      GROUP BY 1 ORDER BY 1"#;
pub const EXEC_METRIC_NIGHT_AUDIT_BLOCKERS_PROPERTY: &str = r#"SELECT p.name label,count(*)::text value
      FROM pms_jobs j JOIN pms_properties p ON p.id=j.property_id
      JOIN pms_records r ON r.id=j.id AND r.property_id=j.property_id AND r.kind='night'
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?)
        AND j.business_date BETWEEN ? AND ? AND j.state='blocked'
        AND r.data_json::jsonb->>'date'=j.business_date AND r.data_json::jsonb->>'state'='blocked'
      GROUP BY 1 ORDER BY 1"#;
