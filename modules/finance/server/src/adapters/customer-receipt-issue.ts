type Row=Record<string,string|number|null>;
import "server-only";
import {nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceReadScalarFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
import { createHash } from "node:crypto";

import { renderCustomerReceipt, type ReceiptSnapshot } from "@erpx/finance-server/domain/sales";

import type { WorkContext } from "@erpx/identity-access-server/public/authorization";

import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

import { financeSalesCompanyName } from "@erpx/organization-server/public/finance-sales-company";
import { customerReceipt } from '@erpx/collaboration-server/public/native/native-customer-receipt';

export async function ensureCustomerReceipt(tx: SqlDatabase, actor: WorkContext, paymentId: string) {
  const existing = await nativeFinanceReadFirst<{ id: string }>('finance_rd_customer_receipt_by_payment_company',[paymentId, actor.companyId],tx); if (existing) return existing;
  const payment = await nativeFinanceLockEffect('finance_lock_customer_receipt_rowu', [paymentId,actor.companyId], tx).first<Row>();
  if (!payment) return null;
  // A second transaction may have issued the receipt while this one waited for the payment lock.
  const afterLock = await nativeFinanceReadFirst<{ id: string }>('finance_rd_customer_receipt_by_payment',[paymentId],tx); if (afterLock) return afterLock;
  const allocations = (await nativeFinanceReadAll<Row>('finance_rd_customer_receipt_allocations',[paymentId,actor.companyId],tx)).results;
  const number = await nativeFinanceReadScalarFirst<string>('finance_rd_sales_document_number_rc',[actor.companyId, payment.payment_date],tx,"number");
  const snapshot: ReceiptSnapshot = { schema: "finance.customer-receipt.v1", documentNumber: number!, companyName: await financeSalesCompanyName(tx, actor.companyId), customerName: String(payment.customer_name), customerCode: String(payment.customer_code), date: String(payment.payment_date), currency: String(payment.currency), amountMinor: String(payment.amount_minor), paymentId, paymentVersion: Number(payment.version), bankReference: String(payment.payment_number), journalId: String(payment.journal_id), allocations: allocations.map(row => ({ invoiceId: String(row.invoice_id), invoiceNumber: String(row.invoice_number), amountMinor: String(row.amount_minor) })) };
  const html = renderCustomerReceipt(snapshot), id = `customer-receipt-${paymentId}`, hash = createHash("sha256").update(html).digest("hex");
  await customerReceipt(tx).issue({ id, companyId: actor.companyId, paymentId, number: number ?? "", paymentDate: String(payment.payment_date), currency: String(payment.currency), amountMinor: String(payment.amount_minor), snapshot: JSON.stringify(snapshot), html, hash, userId: actor.userId, now: Date.now() });
  return { id };
}
