/** Closed Finance caller-unit lock registry.
 *
 * The axum `finance/lock-plan` route resolves one registered kind to these
 * exact statements; the TypeScript caller batches the returned statement on
 * its already-open unit so lock order and serializable effects are unchanged.
 * Dynamic table/mode selections are enumerated here as closed variants. */

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

pub const FINANCE_LOCK_CHARTS_DIMENSIONS_SHARE: &str = "finance_lock_charts_dimensions_share";
pub const FINANCE_LOCK_COMMAND_RECEIPTS_SRE: &str = "finance_lock_command_receipts_sre";
pub const FINANCE_LOCK_ASSETS_SHARE: &str = "finance_lock_assets_share";
pub const FINANCE_LOCK_ASSETS_ONLY_SHARE: &str = "finance_lock_assets_only_share";
pub const FINANCE_LOCK_SALES_EDITOR_SOURCES_SHARE: &str = "finance_lock_sales_editor_sources_share";
pub const FINANCE_LOCK_CHARTS_SETTINGS_SHARE: &str = "finance_lock_charts_settings_share";
pub const FINANCE_LOCK_COMPANY_PACKAGE_GRANTS_SRE: &str = "finance_lock_company_package_grants_sre";
pub const FINANCE_LOCK_RECEIPTS_INVENTORY_SRE: &str = "finance_lock_receipts_inventory_sre";
pub const FINANCE_LOCK_ASSIGNMENTS_ROWS: &str = "finance_lock_assignments_rows";
pub const FINANCE_LOCK_JOURNALS_BENEFITS_SHARE: &str = "finance_lock_journals_benefits_share";
pub const FINANCE_LOCK_INVOICE_ROWU: &str = "finance_lock_invoice_rowu";
pub const FINANCE_LOCK_PARTIES_ROWU: &str = "finance_lock_parties_rowu";
pub const FINANCE_LOCK_CUSTOMER_RECEIPT_ROWU: &str = "finance_lock_customer_receipt_rowu";
pub const FINANCE_LOCK_SALES_INVOICE_PREPARE_ROWS: &str = "finance_lock_sales_invoice_prepare_rows";
pub const FINANCE_LOCK_AI_POLICIES_ROWU: &str = "finance_lock_ai_policies_rowu";
pub const FINANCE_LOCK_ASSETS_ROWU: &str = "finance_lock_assets_rowu";
pub const FINANCE_LOCK_ASSET_DISPOSALS_ROWU: &str = "finance_lock_asset_disposals_rowu";
pub const FINANCE_LOCK_DUE_DRAFTS_ROWU_SKIP: &str = "finance_lock_due_drafts_rowu_skip";
pub const FINANCE_LOCK_REPORTING_REVISIONS_ROWU: &str = "finance_lock_reporting_revisions_rowu";
pub const FINANCE_LOCK_WITHHOLDING_PACKAGES_ROWU: &str = "finance_lock_withholding_packages_rowu";
pub const FINANCE_LOCK_WITHHOLDING_ASSESSMENTS_ROWU: &str =
    "finance_lock_withholding_assessments_rowu";
pub const FINANCE_LOCK_WITHHOLDING_REMITTANCES_ROWU: &str =
    "finance_lock_withholding_remittances_rowu";
pub const FINANCE_LOCK_CHARTS_THB_ROWS: &str = "finance_lock_charts_thb_rows";
pub const FINANCE_LOCK_ACCOUNTS_ID_ROWS: &str = "finance_lock_accounts_id_rows";
pub const FINANCE_LOCK_ACCOUNTS_CODE_ROWS: &str = "finance_lock_accounts_code_rows";
pub const FINANCE_LOCK_INVOICES_PAYMENTS_SHARE: &str = "finance_lock_invoices_payments_share";
pub const FINANCE_LOCK_JOURNALS_CALCULATION_SHARE: &str = "finance_lock_journals_calculation_share";
pub const FINANCE_LOCK_JOURNALS_CHARTS_SHARE: &str = "finance_lock_journals_charts_share";
pub const FINANCE_LOCK_COMMAND_RECEIPTS_SHARE: &str = "finance_lock_command_receipts_share";
pub const FINANCE_LOCK_MONEY_SNAPSHOTS_SHARE: &str = "finance_lock_money_snapshots_share";
pub const FINANCE_LOCK_MONEY_PEOPLE_SHARE: &str = "finance_lock_money_people_share";
pub const FINANCE_LOCK_ACCOUNTS_CATEGORY_ROWS: &str = "finance_lock_accounts_category_rows";
pub const FINANCE_LOCK_PERIODS_OPEN_ROWS: &str = "finance_lock_periods_open_rows";
pub const FINANCE_LOCK_BANK_TRANSACTIONS_B_ROWU: &str = "finance_lock_bank_transactions_b_rowu";
pub const FINANCE_LOCK_PARTIES_ROWS: &str = "finance_lock_parties_rows";
pub const FINANCE_LOCK_JOURNALS_ROWS: &str = "finance_lock_journals_rows";
pub const FINANCE_LOCK_INVOICES_ROWS: &str = "finance_lock_invoices_rows";
pub const FINANCE_LOCK_PERIODS_OPEN_DATES_ROWS: &str = "finance_lock_periods_open_dates_rows";
pub const FINANCE_LOCK_CHARTS_BASE_ROWS: &str = "finance_lock_charts_base_rows";
pub const FINANCE_LOCK_BANK_TRANSACTIONS_S_ROWU: &str = "finance_lock_bank_transactions_s_rowu";
pub const FINANCE_LOCK_JOURNALS_ACCOUNTS_SHARE: &str = "finance_lock_journals_accounts_share";
pub const FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS: &str = "finance_lock_assignments_actor_rows";
pub const FINANCE_LOCK_PAYMENTS_ROWX: &str = "finance_lock_payments_rowx";
pub const FINANCE_LOCK_CHARTS_ROWX: &str = "finance_lock_charts_rowx";
pub const FINANCE_LOCK_PERIODS_ROWX: &str = "finance_lock_periods_rowx";
pub const FINANCE_LOCK_COMPANY_FX_RATES_ROWX: &str = "finance_lock_company_fx_rates_rowx";
pub const FINANCE_LOCK_PARTIES_CORRECTIONS_SHARE: &str = "finance_lock_parties_corrections_share";
pub const FINANCE_LOCK_ACCOUNTS_SRE: &str = "finance_lock_accounts_sre";
pub const FINANCE_LOCK_BANK_STATEMENTS_SRE: &str = "finance_lock_bank_statements_sre";
pub const FINANCE_LOCK_BOOK_RULES_SHARE: &str = "finance_lock_book_rules_share";
pub const FINANCE_LOCK_PARTIES_PAYMENTS_SHARE: &str = "finance_lock_parties_payments_share";
pub const FINANCE_LOCK_REFUND_OBLIGATIONS_SRE: &str = "finance_lock_refund_obligations_sre";
pub const FINANCE_LOCK_REFUND_OBLIGATIONS_ROWU: &str = "finance_lock_refund_obligations_rowu";
pub const FINANCE_LOCK_INVOICES_SALES_SHARE: &str = "finance_lock_invoices_sales_share";
pub const FINANCE_LOCK_CUSTOMER_RECEIPTS_SHARE: &str = "finance_lock_customer_receipts_share";
pub const FINANCE_LOCK_SALES_DEFAULTS_SRE: &str = "finance_lock_sales_defaults_sre";
pub const FINANCE_LOCK_SALES_DEFAULTS_ROWU: &str = "finance_lock_sales_defaults_rowu";
pub const FINANCE_LOCK_SALES_DEFAULTS_ROWS: &str = "finance_lock_sales_defaults_rows";
pub const FINANCE_LOCK_ACTIVE_WORK_CONTEXTS_EXCL: &str = "finance_lock_active_work_contexts_excl";
pub const FINANCE_LOCK_SUPPLIER_BATCHES_SRE: &str = "finance_lock_supplier_batches_sre";
pub const FINANCE_LOCK_COMPANY_MONEY_SETTINGS_SHARE: &str =
    "finance_lock_company_money_settings_share";
pub const FINANCE_LOCK_INVOICES_SUPPLY_SHARE: &str = "finance_lock_invoices_supply_share";
pub const FINANCE_LOCK_TAX_IDENTITIES_SRE: &str = "finance_lock_tax_identities_sre";
pub const FINANCE_LOCK_ASSETS_FINANCE_SHARE: &str = "finance_lock_assets_finance_share";
pub const FINANCE_LOCK_ASSETS_FINANCE_SRE: &str = "finance_lock_assets_finance_sre";
pub const FINANCE_LOCK_JOURNALS_MONEY_SHARE: &str = "finance_lock_journals_money_share";
pub const FINANCE_LOCK_JOURNALS_MONEY_SRE: &str = "finance_lock_journals_money_sre";
pub const FINANCE_LOCK_WRITER_CHART_SRE: &str = "finance_lock_writer_chart_sre";
pub const FINANCE_LOCK_WRITER_CHART_ROWX: &str = "finance_lock_writer_chart_rowx";
pub const FINANCE_LOCK_WRITER_ACCOUNT_SRE: &str = "finance_lock_writer_account_sre";
pub const FINANCE_LOCK_WRITER_ACCOUNT_ROWX: &str = "finance_lock_writer_account_rowx";
pub const FINANCE_LOCK_WRITER_PERIOD_SRE: &str = "finance_lock_writer_period_sre";
pub const FINANCE_LOCK_WRITER_PERIOD_ROWX: &str = "finance_lock_writer_period_rowx";
pub const FINANCE_LOCK_WRITER_RATE_SRE: &str = "finance_lock_writer_rate_sre";
pub const FINANCE_LOCK_WRITER_RATE_ROWX: &str = "finance_lock_writer_rate_rowx";
pub const FINANCE_LOCK_SALES_DEFAULTS_ROWX: &str = "finance_lock_sales_defaults_rowx";
pub const FINANCE_LOCK_DOCUMENT_INVOICE_ROWS: &str = "finance_lock_document_invoice_rows";
pub const FINANCE_LOCK_DOCUMENT_JOURNAL_ROWS: &str = "finance_lock_document_journal_rows";
pub const FINANCE_LOCK_DOCUMENT_PAYMENT_ROWS: &str = "finance_lock_document_payment_rows";
pub const FINANCE_LOCK_DOCUMENT_REFUND_ROWS: &str = "finance_lock_document_refund_rows";
pub const FINANCE_LOCK_DOCUMENT_SUPPLIER_BATCH_ROWS: &str =
    "finance_lock_document_supplier_batch_rows";
pub const FINANCE_LOCK_PACKAGE_OBLIGATIONS_SHARE: &str = "finance_lock_package_obligations_share";
pub const FINANCE_LOCK_BANK_MATCH_GROUPS_ROWU: &str = "finance_lock_bank_match_groups_rowu";
pub const FINANCE_LOCK_BOOK_RULES_ROWU: &str = "finance_lock_book_rules_rowu";
pub const FINANCE_LOCK_POS_ACCOUNT_BY_ID_ROWS: &str = "finance_lock_pos_account_by_id_rows";
pub const FINANCE_LOCK_POS_BANK_ACCOUNTS_ROWU: &str = "finance_lock_pos_bank_accounts_rowu";
pub const FINANCE_LOCK_PARTIES_SHARE: &str = "finance_lock_parties_share";
pub const FINANCE_LOCK_PARTIES_SRE: &str = "finance_lock_parties_sre";
pub const FINANCE_LOCK_COMMERCE_POSTING_SETUP_SHARE: &str =
    "finance_lock_commerce_posting_setup_share";
pub const FINANCE_LOCK_ADVISORY_XACT_HASHED: &str = "finance_lock_advisory_xact_hashed";
pub const FINANCE_LOCK_PERFORMANCE_COMPENSATION_SHARE: &str =
    "finance_lock_performance_compensation_share";
pub const FINANCE_LOCK_POSTING_SETUP_READ_SHARE: &str = "finance_lock_posting_setup_read_share";
pub const FINANCE_LOCK_PAYROLL_FINAL_PAY_JOURNALS_SHARE: &str =
    "finance_lock_payroll_final_pay_journals_share";
pub const FINANCE_LOCK_MARKETING_EXPENSE_JOURNALS_SHARE: &str =
    "finance_lock_marketing_expense_journals_share";
pub const FINANCE_LOCK_REFUND_INSTRUCTIONS_SHARE: &str = "finance_lock_refund_instructions_share";
pub const FINANCE_LOCK_LEGAL_INVOICE_ATTACHMENT_SRE: &str =
    "finance_lock_legal_invoice_attachment_sre";
pub const FINANCE_LOCK_INVENTORY_ATTACHMENT_SRE: &str = "finance_lock_inventory_attachment_sre";
pub const FINANCE_LOCK_COMMERCE_ATTACHMENT_SRE: &str = "finance_lock_commerce_attachment_sre";

pub const FINANCE_LOCK_SOURCE_PAYMENT_WRITER_SRE: &str = "finance_lock_source_payment_writer_sre";
pub const FINANCE_LOCK_SOURCE_SUPPLIER_CORRECTION_JOURNALS_SRE: &str =
    "finance_lock_source_supplier_correction_journals_sre";
pub const FINANCE_LOCK_SOURCE_SUPPLIER_CORRECTION_CHARTS_SHARE: &str =
    "finance_lock_source_supplier_correction_charts_share";

pub const FINANCE_LOCK_COMMERCE_OWNER_REFS_SHARE: &str = "finance_lock_commerce_owner_refs_share";
pub const FINANCE_LOCK_COMMERCE_OWNER_DOCS_SRE: &str = "finance_lock_commerce_owner_docs_sre";
pub const FINANCE_LOCK_COMMERCE_OWNER_INSTRUCTIONS_SHARE: &str =
    "finance_lock_commerce_owner_instructions_share";
pub const FINANCE_LOCK_SALES_GOODS_POSTING_SOURCES_SHARE: &str =
    "finance_lock_sales_goods_posting_sources_share";
pub const FINANCE_LOCK_PRODUCT_SALES_DEFAULTS_SHARE: &str =
    "finance_lock_product_sales_defaults_share";
pub const FINANCE_LOCK_PRODUCT_MONEY_SNAPSHOTS_SRE: &str =
    "finance_lock_product_money_snapshots_sre";
pub const FINANCE_LOCK_PAYROLL_OTHER_CHARTS_SHARE: &str = "finance_lock_payroll_other_charts_share";
pub const FINANCE_LOCK_PAYROLL_OTHER_EVIDENCE_SHARE: &str =
    "finance_lock_payroll_other_evidence_share";
pub const FINANCE_LOCK_PAYROLL_OTHER_EVIDENCE_SRE: &str = "finance_lock_payroll_other_evidence_sre";
pub const FINANCE_LOCK_PAYROLL_OTHER_SETTINGS_SHARE: &str =
    "finance_lock_payroll_other_settings_share";
pub const FINANCE_LOCK_INVENTORY_JOURNALS_EFFECTS_SRE: &str =
    "finance_lock_inventory_journals_effects_sre";

/// Native successor of the deferred book-boundary statement `SET CONSTRAINTS finance_book_projection IMMEDIATE`.
pub const FINANCE_LOCK_BOOK_PROJECTION_IMMEDIATE: &str = "finance_lock_book_projection_immediate";
const SQL_READ_LCK_BOOK_PROJECTION_IMMEDIATE: &str =
    "SET CONSTRAINTS finance_book_projection IMMEDIATE";
const READ_LCK_BOOK_PROJECTION_IMMEDIATE: NativeLockStatement = NativeLockStatement {
    kind: FINANCE_LOCK_BOOK_PROJECTION_IMMEDIATE,
    sql: SQL_READ_LCK_BOOK_PROJECTION_IMMEDIATE,
    bind_count: 0,
};

/// Native successor of the deferred book-boundary statement `SET CONSTRAINTS finance_book_projection DEFERRED`.
pub const FINANCE_LOCK_BOOK_PROJECTION_DEFERRED: &str = "finance_lock_book_projection_deferred";
const SQL_READ_LCK_BOOK_PROJECTION_DEFERRED: &str =
    "SET CONSTRAINTS finance_book_projection DEFERRED";
const READ_LCK_BOOK_PROJECTION_DEFERRED: NativeLockStatement = NativeLockStatement {
    kind: FINANCE_LOCK_BOOK_PROJECTION_DEFERRED,
    sql: SQL_READ_LCK_BOOK_PROJECTION_DEFERRED,
    bind_count: 0,
};

/// Native successor of the deferred book-boundary statement `SET CONSTRAINTS ALL IMMEDIATE`.
pub const FINANCE_LOCK_ALL_CONSTRAINTS_IMMEDIATE: &str = "finance_lock_all_constraints_immediate";
const SQL_READ_LCK_ALL_CONSTRAINTS_IMMEDIATE: &str = "SET CONSTRAINTS ALL IMMEDIATE";
const READ_LCK_ALL_CONSTRAINTS_IMMEDIATE: NativeLockStatement = NativeLockStatement {
    kind: FINANCE_LOCK_ALL_CONSTRAINTS_IMMEDIATE,
    sql: SQL_READ_LCK_ALL_CONSTRAINTS_IMMEDIATE,
    bind_count: 0,
};

/// Native successor of the retired `attachment-read-sources` closed Finance
/// File owner LOCK TABLE. The table list is the fixed deduped union of the
/// 29 `financeAttachmentReadTables` values and the 18 related tables in that
/// exact order; no binds.
pub const FINANCE_LOCK_ATTACHMENT_READ_SOURCES_SRE: &str =
    "finance_lock_attachment_read_sources_sre";
const LOCKS: &[NativeLockStatement] = &[
    NativeLockStatement {
        kind: FINANCE_LOCK_CHARTS_DIMENSIONS_SHARE,
        sql: r#"LOCK TABLE finance_charts,finance_accounts,finance_periods,finance_dimension_definitions,finance_dimension_values,finance_book_rules,finance_book_account_mappings,finance_book_adjustments,company_money_settings,company_currency_scales,company_fx_rates IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMMAND_RECEIPTS_SRE,
        sql: r#"LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ASSETS_SHARE,
        sql: r#"LOCK TABLE finance_assets,finance_asset_events,finance_asset_depreciations,finance_asset_disposals,finance_asset_policy_editions,finance_asset_policy_runs,finance_due_drafts,finance_journals,finance_journal_lines,finance_book_postings,finance_book_rules,finance_book_account_mappings,money_transaction_snapshots IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_CHARTS_SETTINGS_SHARE,
        sql: r#"LOCK TABLE finance_charts,finance_accounts,finance_periods,company_money_settings,company_currency_scales,company_fx_rates IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMMERCE_OWNER_REFS_SHARE,
        sql: r#"LOCK TABLE finance_parties,finance_charts,finance_accounts,finance_sales_defaults,finance_periods,finance_book_rules,finance_book_account_mappings,finance_dimension_definitions,finance_dimension_values,company_money_settings,company_currency_scales,company_fx_rates IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMMERCE_OWNER_DOCS_SRE,
        sql: r#"LOCK TABLE finance_invoices,finance_journals,finance_journal_lines,finance_book_postings,finance_payments,finance_allocations,finance_refund_obligations,money_transaction_snapshots IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMMERCE_OWNER_INSTRUCTIONS_SHARE,
        sql: r#"LOCK TABLE finance_supplier_instructions IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SALES_GOODS_POSTING_SOURCES_SHARE,
        sql: r#"LOCK TABLE finance_customer_receipts,finance_invoice_line_versions,finance_financial_events,finance_payment_reversals IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PRODUCT_SALES_DEFAULTS_SHARE,
        sql: r#"LOCK TABLE finance_charts,finance_accounts,finance_sales_defaults,company_money_settings,company_currency_scales,company_fx_rates IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PRODUCT_MONEY_SNAPSHOTS_SRE,
        sql: r#"LOCK TABLE money_transaction_snapshots IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PAYROLL_OTHER_CHARTS_SHARE,
        sql: r#"LOCK TABLE finance_charts IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PAYROLL_OTHER_EVIDENCE_SHARE,
        sql: r#"LOCK TABLE finance_accounts,finance_bank_statements,finance_bank_transactions,finance_journals,finance_journal_lines,finance_financial_events,finance_book_postings,money_transaction_snapshots IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PAYROLL_OTHER_EVIDENCE_SRE,
        sql: r#"LOCK TABLE finance_accounts,finance_bank_statements,finance_bank_transactions,finance_journals,finance_journal_lines,finance_financial_events,finance_book_postings,money_transaction_snapshots IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PAYROLL_OTHER_SETTINGS_SHARE,
        sql: r#"LOCK TABLE finance_periods,finance_book_rules,finance_book_account_mappings,company_money_settings,company_currency_scales,company_fx_rates IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_INVENTORY_JOURNALS_EFFECTS_SRE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_book_postings,finance_financial_events,money_transaction_snapshots IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMPANY_PACKAGE_GRANTS_SRE,
        sql: r#"LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_RECEIPTS_INVENTORY_SRE,
        sql: r#"LOCK TABLE command_receipts,inventory_counts,inventory_count_lines,inventory_count_lot_lines,inventory_count_decisions,inventory_adjustment_moves IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ASSIGNMENTS_ROWS,
        sql: r#"SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_JOURNALS_BENEFITS_SHARE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_charts,finance_book_postings,finance_book_rules IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_INVOICE_ROWU,
        sql: r#"SELECT id FROM finance_invoices WHERE id=? FOR UPDATE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PARTIES_ROWU,
        sql: r#"SELECT id FROM finance_parties WHERE id=? AND company_id=? FOR UPDATE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_CUSTOMER_RECEIPT_ROWU,
        sql: r#"SELECT p.*,party.name customer_name,party.code customer_code FROM finance_payments p JOIN finance_journals j ON j.id=p.journal_id JOIN finance_parties party ON party.id=p.party_id WHERE p.id=? AND p.company_id=? AND p.kind='receipt' AND p.status='settled' AND j.status='posted' FOR UPDATE OF p"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SALES_INVOICE_PREPARE_ROWS,
        sql: r#"SELECT command_id FROM command_receipts WHERE record_id=? AND operation='finance.sales-invoice.prepare' FOR SHARE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_AI_POLICIES_ROWU,
        sql: r#"SELECT company_id FROM finance_ai_policies WHERE company_id=? FOR UPDATE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ASSETS_ROWU,
        sql: r#"SELECT id FROM finance_assets WHERE id=? AND company_id=? FOR UPDATE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ASSET_DISPOSALS_ROWU,
        sql: r#"SELECT id FROM finance_asset_disposals WHERE id=? FOR UPDATE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_DUE_DRAFTS_ROWU_SKIP,
        sql: r#"SELECT * FROM finance_due_drafts WHERE id=? AND status IN ('scheduled','blocked') AND next_attempt_at<=? FOR UPDATE SKIP LOCKED"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_REPORTING_REVISIONS_ROWU,
        sql: r#"SELECT chart_id FROM finance_reporting_revisions WHERE chart_id=? FOR UPDATE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WITHHOLDING_PACKAGES_ROWU,
        sql: r#"SELECT id FROM finance_withholding_packages WHERE id=? FOR UPDATE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WITHHOLDING_ASSESSMENTS_ROWU,
        sql: r#"SELECT id FROM finance_withholding_assessments WHERE id=? FOR UPDATE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WITHHOLDING_REMITTANCES_ROWU,
        sql: r#"SELECT id FROM finance_withholding_remittances WHERE id=? FOR UPDATE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_CHARTS_THB_ROWS,
        sql: r#"SELECT id FROM finance_charts WHERE id=? AND company_id=? AND base_currency='THB' AND status='active' FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ACCOUNTS_ID_ROWS,
        sql: r#"SELECT id,category,currency,status FROM finance_accounts WHERE id=? AND chart_id=? AND company_id=? FOR SHARE"#,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ACCOUNTS_CODE_ROWS,
        sql: r#"SELECT id,category,currency,status FROM finance_accounts WHERE code=? AND chart_id=? AND company_id=? FOR SHARE"#,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_INVOICES_PAYMENTS_SHARE,
        sql: r#"LOCK TABLE finance_invoices,finance_payments,finance_journals,finance_journal_lines,finance_allocations IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_JOURNALS_CALCULATION_SHARE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_book_postings,finance_book_rules,finance_book_account_mappings,finance_calculation_runs IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_JOURNALS_CHARTS_SHARE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_charts,finance_accounts,finance_book_postings,finance_book_rules,finance_book_account_mappings IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMMAND_RECEIPTS_SHARE,
        sql: r#"LOCK TABLE command_receipts IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_MONEY_SNAPSHOTS_SHARE,
        sql: r#"LOCK TABLE money_transaction_snapshots IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_MONEY_PEOPLE_SHARE,
        sql: r#"LOCK TABLE money_transaction_snapshots,finance_journals,finance_journal_lines,finance_accounts,finance_charts,finance_bank_transactions,finance_bank_statements,finance_expenses,expense_payment_drafts,finance_invoices,finance_payments,finance_allocations,finance_book_postings,finance_book_rules,finance_book_account_mappings IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ACCOUNTS_CATEGORY_ROWS,
        sql: r#"SELECT category FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND currency=? AND status='active' FOR SHARE"#,
        bind_count: 4,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PERIODS_OPEN_ROWS,
        sql: r#"SELECT id FROM finance_periods WHERE company_id=? AND state='open' AND start_date<=? AND end_date>=? FOR SHARE"#,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_BANK_TRANSACTIONS_B_ROWU,
        sql: r#"SELECT t.*,b.bank_account FROM finance_bank_transactions t JOIN finance_bank_statements b ON b.id=t.statement_id
          WHERE t.id=? AND t.company_id=? FOR UPDATE OF t"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PARTIES_ROWS,
        sql: r#"SELECT 1 FROM finance_parties WHERE id=? AND company_id=? AND kind='customer' AND currency='THB' AND status='active' FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_JOURNALS_ROWS,
        sql: r#"SELECT id FROM finance_journals WHERE id=? AND company_id=? AND chart_id=? AND status='posted' AND is_opening=1 AND entry_date=? AND posted_by IS NOT NULL AND NOT iam_same_person(created_by,posted_by,company_id) FOR SHARE"#,
        bind_count: 4,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_INVOICES_ROWS,
        sql: r#"SELECT 1 FROM finance_invoices WHERE id=? AND company_id=? AND journal_id=? AND source_type='opening_import'
      AND status='posted' AND outstanding_minor=? AND total_minor=? AND currency='THB' AND debit_account_id=? AND party_id=? FOR SHARE"#,
        bind_count: 7,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PERIODS_OPEN_DATES_ROWS,
        sql: r#"SELECT id FROM finance_periods WHERE company_id=? AND start_date<=? AND end_date>=? AND state='open' FOR SHARE"#,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_CHARTS_BASE_ROWS,
        sql: r#"SELECT id,base_currency FROM finance_charts WHERE id=? AND company_id=? AND status='active' FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_BANK_TRANSACTIONS_S_ROWU,
        sql: r#"SELECT t.*,s.bank_account FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=? AND t.company_id=? FOR UPDATE OF t"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_JOURNALS_ACCOUNTS_SHARE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_accounts,finance_charts IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS,
        sql: r#"SELECT id FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=?
      AND valid_from<=? AND valid_until>? AND revoked_at IS NULL AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) FOR SHARE"#,
        bind_count: 8,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PAYMENTS_ROWX,
        sql: r#"LOCK TABLE finance_payments IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_CHARTS_ROWX,
        sql: r#"LOCK TABLE finance_charts,finance_accounts IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PERIODS_ROWX,
        sql: r#"LOCK TABLE finance_periods IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMPANY_FX_RATES_ROWX,
        sql: r#"LOCK TABLE company_fx_rates IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PARTIES_CORRECTIONS_SHARE,
        sql: r#"LOCK TABLE finance_parties,finance_charts,finance_billing_corrections IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ACCOUNTS_SRE,
        sql: r#"LOCK TABLE finance_accounts IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_BANK_STATEMENTS_SRE,
        sql: r#"LOCK TABLE finance_bank_statements,finance_bank_transactions,finance_refund_obligations,finance_payments,finance_journals,finance_journal_lines,finance_financial_events,finance_book_postings,money_transaction_snapshots IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_BOOK_RULES_SHARE,
        sql: r#"LOCK TABLE finance_book_rules,finance_book_account_mappings,finance_periods,company_fx_rates,company_money_settings,company_currency_scales IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PARTIES_PAYMENTS_SHARE,
        sql: r#"LOCK TABLE finance_parties,finance_charts,finance_accounts,finance_payments,finance_invoices,finance_journals,finance_journal_lines,finance_financial_events IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_REFUND_OBLIGATIONS_SRE,
        sql: r#"LOCK TABLE finance_refund_obligations,money_transaction_snapshots,command_receipts IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_REFUND_OBLIGATIONS_ROWU,
        sql: r#"SELECT id FROM finance_refund_obligations WHERE id=? AND company_id=? FOR UPDATE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_INVOICES_SALES_SHARE,
        sql: r#"LOCK TABLE finance_invoices,finance_payments,finance_allocations,finance_refund_obligations,finance_refund_instructions,finance_bank_transactions,finance_bank_statements,finance_journals,finance_journal_lines,finance_charts,finance_accounts,finance_book_rules,finance_book_postings,finance_book_account_mappings,money_transaction_snapshots IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_CUSTOMER_RECEIPTS_SHARE,
        sql: r#"LOCK TABLE finance_customer_receipts,finance_periods IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SALES_DEFAULTS_SRE,
        sql: r#"LOCK TABLE finance_sales_defaults IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SALES_DEFAULTS_ROWU,
        sql: r#"SELECT * FROM finance_sales_defaults WHERE id=? AND company_id=? FOR UPDATE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SALES_DEFAULTS_ROWS,
        sql: r#"SELECT * FROM finance_sales_defaults WHERE company_id=? AND currency=? AND status='approved' FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ACTIVE_WORK_CONTEXTS_EXCL,
        sql: r#"LOCK TABLE active_work_contexts IN EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SUPPLIER_BATCHES_SRE,
        sql: r#"LOCK TABLE finance_supplier_batches,finance_supplier_instructions IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMPANY_MONEY_SETTINGS_SHARE,
        sql: r#"LOCK TABLE company_money_settings,company_currency_scales,company_fx_rates,finance_periods IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_INVOICES_SUPPLY_SHARE,
        sql: r#"LOCK TABLE finance_invoices,finance_payments,finance_allocations,finance_payment_reversals,finance_supplier_batches,finance_supplier_instructions,finance_refund_obligations,finance_refund_instructions,finance_bank_transactions,finance_bank_statements,finance_journals,finance_journal_lines,finance_financial_events,finance_charts,finance_accounts,finance_book_rules,finance_book_postings,finance_book_account_mappings,money_transaction_snapshots,command_receipts IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_TAX_IDENTITIES_SRE,
        sql: r#"LOCK TABLE finance_tax_identities IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ASSETS_FINANCE_SHARE,
        sql: r#"LOCK TABLE finance_assets,finance_asset_events,finance_asset_depreciations,finance_asset_disposals,finance_asset_policy_editions,finance_asset_policy_runs IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ASSETS_FINANCE_SRE,
        sql: r#"LOCK TABLE finance_assets,finance_asset_events,finance_asset_depreciations,finance_asset_disposals,finance_asset_policy_editions,finance_asset_policy_runs IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_JOURNALS_MONEY_SHARE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_financial_events,finance_book_postings,money_transaction_snapshots IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_JOURNALS_MONEY_SRE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_financial_events,finance_book_postings,money_transaction_snapshots IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WRITER_CHART_SRE,
        sql: r#"LOCK TABLE finance_charts IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WRITER_CHART_ROWX,
        sql: r#"LOCK TABLE finance_charts IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WRITER_ACCOUNT_SRE,
        sql: r#"LOCK TABLE finance_accounts IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WRITER_ACCOUNT_ROWX,
        sql: r#"LOCK TABLE finance_accounts IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WRITER_PERIOD_SRE,
        sql: r#"LOCK TABLE finance_periods IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WRITER_PERIOD_ROWX,
        sql: r#"LOCK TABLE finance_periods IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WRITER_RATE_SRE,
        sql: r#"LOCK TABLE company_fx_rates IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_WRITER_RATE_ROWX,
        sql: r#"LOCK TABLE company_fx_rates IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SALES_DEFAULTS_ROWX,
        sql: r#"LOCK TABLE finance_sales_defaults IN ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_DOCUMENT_INVOICE_ROWS,
        sql: r#"SELECT id FROM finance_invoices WHERE id=? AND company_id=? FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_DOCUMENT_JOURNAL_ROWS,
        sql: r#"SELECT id FROM finance_journals WHERE id=? AND company_id=? FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_DOCUMENT_PAYMENT_ROWS,
        sql: r#"SELECT id FROM finance_payments WHERE id=? AND company_id=? FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_DOCUMENT_REFUND_ROWS,
        sql: r#"SELECT id FROM finance_refund_obligations WHERE id=? AND company_id=? FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_DOCUMENT_SUPPLIER_BATCH_ROWS,
        sql: r#"SELECT id FROM finance_supplier_batches WHERE id=? AND company_id=? FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PACKAGE_OBLIGATIONS_SHARE,
        sql: r#"LOCK TABLE finance_accounting_profiles,finance_accounts,finance_accrual_schedule_runs,finance_accrual_schedules,finance_acquisitions,finance_ai_policies,finance_ai_proposals,finance_ai_usage,finance_allocations,finance_asset_policy_editions,finance_asset_policy_runs,finance_assets,finance_bank_match_groups,finance_bank_statements,finance_bank_transactions,finance_billing_corrections,finance_book_adjustments,finance_book_rules,finance_budgets,finance_business_billing_runs,finance_business_contracts,finance_calculation_policies,finance_calculation_runs,finance_charts,finance_collection_cases,finance_consolidation_eliminations,finance_consolidation_runs,finance_due_drafts,finance_financial_events,finance_fx_revaluation_runs,finance_group_entities,finance_group_report_editions,finance_instrument_editions,finance_instrument_runs,finance_intercompany_document_pairs,finance_intercompany_transactions,finance_invoices,finance_journal_lines,finance_journals,finance_leases,finance_loans,finance_ownership_interests,finance_payments,finance_periods,finance_plan_editions,finance_recognition_runs,finance_refund_instructions,finance_refund_obligations,finance_revenue_contracts,finance_revenue_obligations,finance_statement_packages,finance_statutory_packages,finance_supplier_batches,finance_supplier_instructions,finance_tax_entries,finance_tax_identities,finance_tax_returns,finance_thai_document_changes,finance_vat_corrections,finance_withholding_assessments,finance_withholding_packages,finance_withholding_remittance_items,finance_withholding_remittances,finance_year_closings IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_BANK_MATCH_GROUPS_ROWU,
        sql: r#"SELECT * FROM finance_bank_match_groups WHERE id=? AND company_id=? FOR UPDATE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_BOOK_RULES_ROWU,
        sql: r#"SELECT * FROM finance_book_rules WHERE id=? AND company_id=? FOR UPDATE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_POS_ACCOUNT_BY_ID_ROWS,
        sql: r#"SELECT id FROM finance_accounts WHERE id=? AND company_id=? AND chart_id=? AND category=? AND status='active' AND (currency IS NULL OR currency=?) FOR SHARE"#,
        bind_count: 5,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_POS_BANK_ACCOUNTS_ROWU,
        sql: r#"SELECT id FROM finance_accounts WHERE company_id=? AND chart_id=? AND category='asset' AND control_kind='bank' AND status='active' AND (currency IS NULL OR currency=?) ORDER BY code,id FOR UPDATE"#,
        bind_count: 3,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ASSETS_ONLY_SHARE,
        sql: r#"LOCK TABLE finance_assets IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SALES_EDITOR_SOURCES_SHARE,
        sql: r#"LOCK TABLE finance_accounts,finance_charts,finance_parties,finance_sales_defaults IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PARTIES_SHARE,
        sql: r#"LOCK TABLE finance_parties IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PARTIES_SRE,
        sql: r#"LOCK TABLE finance_parties IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMMERCE_POSTING_SETUP_SHARE,
        sql: r#"LOCK TABLE finance_charts,finance_accounts,company_money_settings,company_currency_scales IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_ADVISORY_XACT_HASHED,
        sql: r#"SELECT pg_advisory_xact_lock(hashtextextended(?,0))"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PERFORMANCE_COMPENSATION_SHARE,
        sql: r#"LOCK TABLE money_transaction_snapshots,company_fx_rates IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_POSTING_SETUP_READ_SHARE,
        sql: r#"LOCK TABLE finance_charts,finance_accounts,finance_sales_defaults,finance_periods,finance_book_postings,finance_invoices,finance_invoice_line_versions,finance_allocations,finance_payments,finance_payment_reversals,finance_customer_receipts,finance_journals,finance_journal_lines,finance_financial_events,company_money_settings,company_currency_scales,company_fx_rates,money_transaction_snapshots IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_PAYROLL_FINAL_PAY_JOURNALS_SHARE,
        sql: r#"LOCK TABLE finance_journals IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_MARKETING_EXPENSE_JOURNALS_SHARE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_accounts IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_REFUND_INSTRUCTIONS_SHARE,
        sql: r#"SELECT id,obligation_id FROM finance_refund_instructions WHERE company_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb)) ORDER BY id FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_LEGAL_INVOICE_ATTACHMENT_SRE,
        sql: r#"LOCK TABLE finance_invoices,finance_invoice_line_versions,finance_journals,finance_journal_lines,finance_allocations,finance_payments IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_INVENTORY_ATTACHMENT_SRE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_accounts,finance_book_postings,finance_book_rules IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SOURCE_PAYMENT_WRITER_SRE,
        sql: r#"LOCK TABLE finance_payments,finance_payment_reversals,finance_invoices,finance_bank_statements,finance_bank_transactions IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SOURCE_SUPPLIER_CORRECTION_JOURNALS_SRE,
        sql: r#"LOCK TABLE finance_journals,finance_journal_lines,finance_book_postings,finance_financial_events,money_transaction_snapshots,command_receipts IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_SOURCE_SUPPLIER_CORRECTION_CHARTS_SHARE,
        sql: r#"LOCK TABLE finance_charts,finance_accounts,finance_book_rules,finance_book_account_mappings IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: FINANCE_LOCK_COMMERCE_ATTACHMENT_SRE,
        sql: r#"LOCK TABLE finance_parties,finance_invoices,finance_invoice_line_versions,finance_payments,finance_allocations,finance_refund_obligations,finance_refund_instructions IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    READ_LCK_BOOK_PROJECTION_IMMEDIATE,
    READ_LCK_BOOK_PROJECTION_DEFERRED,
    READ_LCK_ALL_CONSTRAINTS_IMMEDIATE,
    NativeLockStatement {
        kind: FINANCE_LOCK_ATTACHMENT_READ_SOURCES_SRE,
        sql: r#"LOCK TABLE finance_billing_corrections,finance_business_billing_runs,finance_plan_editions,finance_book_rules,finance_book_adjustments,finance_bank_match_groups,finance_collection_cases,finance_business_contracts,finance_recognition_runs,finance_instrument_editions,finance_instrument_runs,finance_asset_policy_editions,finance_asset_policy_runs,finance_group_report_editions,finance_ownership_interests,finance_acquisitions,finance_intercompany_document_pairs,finance_journals,finance_bank_statements,finance_bank_transactions,finance_periods,finance_accrual_schedules,finance_assets,finance_leases,finance_loans,finance_revenue_contracts,finance_payments,finance_refund_obligations,finance_supplier_batches,finance_invoices,finance_journal_lines,finance_book_postings,finance_allocations,finance_payment_reversals,finance_supplier_instructions,finance_bank_match_allocations,finance_close_checks,finance_close_reconciliations,finance_accrual_schedule_runs,finance_asset_depreciations,finance_asset_disposals,finance_revenue_obligations,finance_book_account_mappings,finance_group_entities,finance_intercompany_pair_claims,finance_refund_instructions,finance_collection_deliveries IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
];

pub fn lock_statement(kind: &str) -> Option<&'static NativeLockStatement> {
    LOCKS.iter().find(|lock| lock.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_registry_is_closed_and_unique() {
        assert_eq!(LOCKS.len(), 116);
        let mut kinds = std::collections::BTreeSet::new();
        for lock in LOCKS {
            assert!(lock.kind.starts_with("finance_lock_"), "{}", lock.kind);
            assert!(kinds.insert(lock.kind), "duplicate {}", lock.kind);
            assert_eq!(
                lock.sql.matches('?').count(),
                lock.bind_count,
                "{}",
                lock.kind
            );
            assert!(
                lock.sql.contains("FOR ")
                    || lock.sql.starts_with("LOCK TABLE ")
                    || lock.sql.starts_with("SELECT pg_advisory_xact_lock(")
                    || lock.sql.starts_with("SET CONSTRAINTS "),
                "{}",
                lock.kind
            );
            assert!(lock_statement(lock.kind).is_some());
        }
        assert_eq!(lock_statement("finance_lock_missing"), None);
    }
}
