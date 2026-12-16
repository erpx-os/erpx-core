import "server-only";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { Row } from "@erpx/files-server/public/contracts/attachments-finance";
import { nativeFinanceReadFirst } from "./native-finance-read";

/**
 * Owner read facts only. The version guard and version step are owned by the
 * single mounted whole-command binding route; no descriptor is authored here.
 * Each reachable (targetType, purposeKey) pair dispatches to its native kind,
 * which carries the exact retired statement; binds stay [targetId, companyId].
 */
const financeFacts: Record<string, { version: string; kinds: Record<string, string> }> = {
  finance_billing_correction: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_billing_correction' } },
  finance_business_bill: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_business_bill' } },
  finance_plan_edition: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_plan_edition' } },
  finance_book_rule: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_book_rule' } },
  finance_book_adjustment: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_book_adjustment' } },
  finance_bank_match_group: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_bank_match_group' } },
  finance_collection_case: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_collection_case' } },
  finance_business_contract: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_business_contract' } },
  finance_recognition_run: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_recognition_run' } },
  finance_instrument: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_instrument' } },
  finance_instrument_run: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_instrument_run' } },
  finance_asset_policy: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_asset_policy' } },
  finance_asset_policy_run: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_asset_policy_run' } },
  finance_group_report: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_group_report' } },
  finance_ownership_interest: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_ownership_interest' } },
  finance_acquisition: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_acquisition' } },
  finance_intercompany_pair: { version: "version", kinds: { finance_support: 'finance_rd_attachment_fact_finance_intercompany_pair' } },
  finance_journal: { version: "version", kinds: { journal_support: 'finance_rd_attachment_fact_finance_journal' } },
  finance_bank_statement: { version: "version", kinds: { bank_statement: 'finance_rd_attachment_fact_finance_bank_statement' } },
  finance_bank_transaction: { version: "version", kinds: { reconciliation_workpaper: 'finance_rd_attachment_fact_finance_bank_transaction' } },
  finance_period: { version: "close_version", kinds: { close_workpaper: 'finance_rd_attachment_fact_finance_period' } },
  finance_accrual_schedule: { version: "version", kinds: { accrual_support: 'finance_rd_attachment_fact_finance_accrual_schedule' } },
  finance_asset: { version: "version", kinds: { asset_support: 'finance_rd_attachment_fact_finance_asset' } },
  finance_tax_identity: { version: "version", kinds: { signer_signature: 'finance_rd_attachment_fact_finance_tax_identity' } },
  finance_lease: { version: "version", kinds: { lease_support: 'finance_rd_attachment_fact_finance_lease' } },
  finance_loan: { version: "version", kinds: { loan_support: 'finance_rd_attachment_fact_finance_loan' } },
  finance_revenue_contract: { version: "version", kinds: { revenue_support: 'finance_rd_attachment_fact_finance_revenue_contract' } },
  finance_payment: { version: "version", kinds: { payment_proof: 'finance_rd_attachment_fact_finance_payment' } },
  finance_refund_obligation: { version: "version", kinds: { refund_support: 'finance_rd_attachment_fact_finance_refund_obligation', refund_proof: 'finance_rd_attachment_fact_finance_refund_obligation' } },
  finance_supplier_batch: { version: "version", kinds: { payment_batch_support: 'finance_rd_attachment_fact_finance_supplier_batch', payment_proof: 'finance_rd_attachment_fact_finance_supplier_batch' } },
};
export function FinanceAttachmentFinanceFacts(db: SqlDatabase) {
  return {
    readOwner1: (facts: { companyId: string; targetId: string; targetType: string; purposeKey: string }) => {
      const finance = financeFacts[facts.targetType];
      // Preserve the retired adapter's unknown-target failure exactly: reading
      // `version` of the missing record throws TypeError before any plan runs.
      void finance.version;
      const kind = finance.kinds[facts.purposeKey];
      if (!kind) throw new ApiError(500, "FINANCE_ATTACHMENT_FACT_UNREGISTERED", "The Finance attachment fact kind is not registered for this target.");
      return nativeFinanceReadFirst<Row>(kind, [facts.targetId, facts.companyId], db);
    },
  };
}
