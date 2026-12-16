/**
 * TEST ORACLE — lane 308 retired the finance `inventory-executive-owner-projections`
 * barrel (Rust successors in the finance read heads). W587 made the dedupe
 * builders async native-planned functions; the frozen byte copies below are
 * the retired literals at bc3e0a99e4, byte-verified against the Rust registry
 * kinds by W587. The runtime executive suite still asserts the closed
 * projection column lists against these bytes.
 */
const FINANCE_ACCOUNTS_PROJECTION_SQL = "SELECT \"id\",\"chart_id\",\"company_id\",\"code\",\"name\",\"category\",\"parent_id\",\"currency\",\"is_control\",\"status\",\"version\",\"created_at\",\"updated_at\",\"control_kind\" FROM finance_accounts";;
const FINANCE_JOURNALS_PROJECTION_SQL = "SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals";;
const FINANCE_CHARTS_PROJECTION_SQL = "SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts";;
const FINANCE_JOURNAL_LINES_PROJECTION_SQL = "SELECT \"id\",\"journal_id\",\"account_id\",\"description\",\"debit_minor\",\"credit_minor\",\"base_debit_minor\",\"base_credit_minor\",\"dimension_json\",\"ordinal\" FROM finance_journal_lines";;

export const inventoryExecutiveOwnerProjections = Object.freeze({
  finance_accounts: FINANCE_ACCOUNTS_PROJECTION_SQL,
  finance_charts: FINANCE_CHARTS_PROJECTION_SQL,
  finance_journal_lines: FINANCE_JOURNAL_LINES_PROJECTION_SQL,
  finance_journals: FINANCE_JOURNALS_PROJECTION_SQL,
} as const);
