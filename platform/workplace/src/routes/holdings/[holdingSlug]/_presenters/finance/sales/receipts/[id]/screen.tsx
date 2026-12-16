import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeServiceCustomerReceipt,nativeJournalPageFailure,requireNativeSalesReceipt} from '@erpx/finance-ui/public/server';
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import Link from "@erpx/platform-workplace/components/workspace-link";
import { FeaturePage } from "@erpx/platform-shared-ui/components/features/feature-page";
import { PrintReceipt } from "@erpx/finance-ui/components/sales-controls";
import { Table, TableFrame, InlineNotice } from "@erpx/platform-ui/components/foundation";
import { requireWorkContext, publicScope } from "@erpx/identity-access-server/public/authorization";
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { minorToDecimal } from "@erpx/finance-ui/lib/finance-money";
import styles from "@erpx/finance-ui/components/sales-workspace.module.css";
export const dynamic = "force-dynamic";
export default async function ReceiptPage({params}:{params:Promise<{holdingSlug:string;id:string}>}) {
  const {holdingSlug,id}=await params,actor=await requireWorkContext(holdingSlug),base=workspaceBase(publicScope(actor));
  const readReceipt=async()=>{
    try{
      if(process.env.ERPX_NATIVE_FINANCE_SERVICE_PAYMENT_CONFIG!==undefined){
        const field=await nativeServiceCustomerReceipt(actor,holdingSlug,id);
        if(field)return field.data;
      }
      return await requireNativeSalesReceipt(actor,holdingSlug,id);
    }catch(error){
      const mapped=nativeJournalPageFailure(error);
      return pageError(mapped?new ApiError(mapped.status,mapped.code,mapped.message.replaceAll('Journal','Receipt').replaceAll('journal','receipt')):error,holdingSlug);
    }
  };
  const {snapshot,status,sha256}=await readReceipt();
  return <FeaturePage className="ui-page-content" data-print-document><article className={styles.receipt}><div className={styles.noPrint}><Link href={canonicalUiHref(`${base}/finance/sales?tab=receipts`)}>Back to receipts</Link> · <PrintReceipt /> · <a target="_blank" rel="noreferrer" href={`${base.replace(canonicalUiHref("/holdings/"),"/api/v1/holdings/")}/finance/sales/receipts/${id}/export`}>Open retained issued copy</a></div>
    {status === "cancelled" && <InlineNotice tone="danger">Cancelled — the source customer payment was reversed. This original issued receipt is retained for the audit history.</InlineNotice>}
    <header className={styles.receiptHeader}><div><h2>{snapshot.companyName}</h2><p>Received from<br /><strong>{snapshot.customerName}</strong><br />{snapshot.customerCode}</p></div><div><h1>Receipt</h1><p>{snapshot.documentNumber}<br />{snapshot.date}<br />{status}</p></div></header>
    <TableFrame appearance="standard" label="Receipt allocations"><Table><thead><tr><th>Invoice</th><th>Amount ({snapshot.currency})</th></tr></thead><tbody>{snapshot.allocations.map(row=><tr key={row.invoiceId}><td><Link href={canonicalUiHref(`${base}/finance/invoices/${row.invoiceId}`)}>{row.invoiceNumber}</Link></td><td>{minorToDecimal(Number(row.amountMinor))}</td></tr>)}</tbody></Table></TableFrame>
    <p className={styles.total}>Received <strong>{snapshot.currency} {minorToDecimal(Number(snapshot.amountMinor))}</strong></p><p>Payment reference: {snapshot.bankReference}</p><p>VAT documents are issued separately from this receipt.</p>
    <details className={styles.noPrint}><summary>Accounting & audit details</summary><p><Link href={canonicalUiHref(`${base}/finance/payments/${snapshot.paymentId}`)}>Source payment</Link> · <Link href={canonicalUiHref(`${base}/finance/journals/${snapshot.journalId}`)}>Posted journal</Link></p><p>Issued payment version {snapshot.paymentVersion} · Export SHA256 {sha256}</p></details>
  </article></FeaturePage>;
}
