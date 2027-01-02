import "server-only";

import { nativeCommerceOwnerWrite, NativeCommerceOwnerWriteError } from "@erpx/commerce-server/adapters/native-owner-write";
async function nativeBillingTest(kind: Parameters<typeof nativeCommerceOwnerWrite>[0], values: readonly unknown[], recordId: string, key: string, companyId: string): Promise<{ results: Record<string, unknown>[] }> {
  try { await nativeCommerceOwnerWrite(kind, values, recordId, 'system', key, companyId); }
  catch (error) { if (error instanceof NativeCommerceOwnerWriteError) throw new Error(error.code + ': ' + error.message); throw error; }
  return { results: [] };
}
import { registeredDatabases, type RegistryEnv } from "@erpx/platform-runtime-ui/lib/holding-registry";
import { isTransactionalSqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { StripeObject } from "@erpx/billing-server/public/billing-stripe";
import { createBillingTestFinanceApplication, type BillingTestFinanceUnit } from "@erpx/commerce-server/application/billing-test-finance";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { returnCompletionValues } from "@erpx/commerce-server/public/commerce-return-accounting";
import { attachmentsV2Readable } from "@erpx/files-server/public/attachments/feature";
import type { LocalInvoice, Account } from "@erpx/commerce-server/application/billing-test-finance";
import { COMMERCE_LOCK_BILLING_TEST_FINANCE_UPDATE, nativeCommerceLock } from "./native-commerce-lock";
import { nativeCommerceReadFirst } from "./native-commerce-read";
function unit(db: SqlDatabase): BillingTestFinanceUnit<SqlStatement> {
    return {
        readBillingTestFinanceDocuments1: (facts: {
            stripe_id: string;
        }) => nativeCommerceLock(COMMERCE_LOCK_BILLING_TEST_FINANCE_UPDATE,db,[facts.stripe_id]).first<{
            source_billing_invoice_id: string;
            customer_holding_id: string;
            total_satang: number;
        }>(),
        writeBillingTestFinanceDocuments1: (facts: {
            stripe_id: string;
            id: string;
            holding_id: string;
            TEST_COMPANY: "erpx_billing_sandbox";
            total_satang: number;
            status: string;
            now: number;
            now2: number;
        }) => nativeBillingTest('billing-test.document', [facts.stripe_id, facts.id, facts.holding_id, facts.TEST_COMPANY, facts.total_satang, facts.status, facts.now, facts.now2], facts.stripe_id, `billing-test:document:${facts.stripe_id}`, facts.TEST_COMPANY),
        writeBillingTestFinanceDocuments2: (facts: {
            status: string;
            now: number;
            stripe_id: string;
        }) => nativeBillingTest('billing-test.document-status', [facts.status, facts.now, facts.stripe_id], facts.stripe_id, `billing-test:document-status:${facts.stripe_id}:${facts.status}:${facts.now}`, "erpx_billing_sandbox"),
        readBillingTestFinanceEntries1: (facts: {
            key: string;
        }) => nativeCommerceReadFirst<{
            entry_kind: string;
            amount_satang: number;
        }>('commerce_rd_billing_test_entry',[facts.key],db),
        writeBillingTestFinanceEntries1: (facts: {
            key: string;
            stripe_id: string;
            kind: "void" | "issued" | "receipt" | "credit" | "credit_reversal";
            amount: number;
            now: number;
            now2: number;
        }) => nativeBillingTest('billing-test.entry', [facts.key, facts.stripe_id, facts.kind, facts.amount, facts.now, facts.now2], facts.key, `billing-test:entry:${facts.key}`, facts.stripe_id),
        writeBillingTestFinanceLines1: (facts: {
            key: string;
            fact1: 0;
            debit: Account;
            amount: number;
            key2: string;
            fact5: 1;
            credit: Account;
            amount2: number;
        }) => nativeBillingTest('billing-test.line', [facts.key, facts.fact1, facts.debit, facts.amount, facts.key2, facts.fact5, facts.credit, facts.amount2], facts.key, `billing-test:line:${facts.key}`, facts.key),
        readBillingTestFinanceEntries2: (facts: {
            issuedKey: string;
        }) => nativeCommerceReadFirst<Record<string,unknown>>('commerce_rd_billing_test_source_key',[facts.issuedKey],db),
        readBillingTestFinanceEntries3: (facts: {
            fact0: string;
        }) => nativeCommerceReadFirst<Record<string,unknown>>('commerce_rd_billing_test_source_key',[facts.fact0],db),
        readBillingTestFinanceEntries4: (facts: {
            fact0: string;
        }) => nativeCommerceReadFirst<Record<string,unknown>>('commerce_rd_billing_test_source_key',[facts.fact0],db),
        readBillingTestFinanceEntries5: (facts: {
            stripe_id: string;
        }) => nativeCommerceReadFirst<{
            issued: number;
            received: number;
            reversed: number;
            credited: number;
        }>('commerce_rd_billing_test_totals',[facts.stripe_id],db),
        readBillingTestFinanceLines1: (facts: {
            stripe_id: string;
        }) => nativeCommerceReadFirst<{
            balance: number;
        }>('commerce_rd_billing_test_balance',[facts.stripe_id],db), transaction: work => {
            if (!isTransactionalSqlDatabase(db))
                throw new Error("TEST_FINANCE_TRANSACTION_REQUIRED");
            return db.transaction(tx => work(unit(tx)));
        }
    };
}
const application = createBillingTestFinanceApplication<SqlStatement, RegistryEnv>({ clock: { now: () => Date.now() }, require: requirePermission, error: (status, code, message) => new ApiError(status, code, message), hash: sha256, forActor: async (actor) => unit((await holdingResources(actor.holdingId)).write), forContext: async (env) => unit(registeredDatabases(env, "h003").write), attachmentReadable: attachmentsV2Readable, returnCompletionValues });
export function syncBillingTestFinance(env: RegistryEnv, local: LocalInvoice, stripeInvoice: StripeObject, creditNotes: StripeObject[], now = Date.now()) { return application.syncBillingTestFinance(env, local, stripeInvoice, creditNotes, now); }
