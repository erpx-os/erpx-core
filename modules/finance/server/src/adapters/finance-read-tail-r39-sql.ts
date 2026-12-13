/** G4 / retire.finance.read-tail-r39 exact and parameterized SQL families.
 *
 * Each export holds only SQL text shared by adapter sites. Callers keep their
 * own binds, result types and guards; nothing here is cached or executed.
 * Row-lock text, tax assertion guards and r15-r38 helpers are not changed.
 */
export const bankCashLinesSql = (cashSource: string) => `SELECT l.id,l.account_id,l.description,l.debit_minor,l.credit_minor,j.id journal_id,j.journal_number,j.currency,j.entry_date,j.entry_date page_key
    FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id
    JOIN finance_accounts a ON a.id=l.account_id AND a.company_id=j.company_id
    WHERE j.company_id=? AND j.status='posted' AND a.control_kind='bank' AND j.is_opening=0
    AND (?='' OR j.chart_id=?) AND ${cashSource}`;
