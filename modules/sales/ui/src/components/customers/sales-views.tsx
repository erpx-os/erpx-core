import { commercePurchaseControls } from "@erpx/commerce-server/public/purchase-controls";
import { CommerceEnvironment,CommercePurchaseProvider } from "@erpx/commerce-ui/components/purchase-context";
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import { RecordLink as Link } from "@erpx/records-ui/components/record-link";
import { MoneyAmount } from "@erpx/finance-ui/components/money/currency-provider";
import { TimeText } from "@erpx/people-payroll-ui/components/time/time-preference-context";
import { Button, Field, InlineNotice, Select } from "@erpx/platform-ui/components/foundation";
import { StatusBadge } from "@erpx/platform-ui/components/primitives";
import { CRMConsole } from "@erpx/crm-ui/components/crm-console";
import { CustomerFollowupForm } from "@erpx/customer-360-ui/components/customer-followups";
import { SalesPricingConsole } from "@erpx/sales-ui/components/sales-pricing-console";
import { AnalyticsReport } from "@erpx/platform-runtime-ui/components/executive/analytics-report";
import { OrderEditor } from "@erpx/commerce-ui/components/lazy-order-editor";
import { queryValue, type HubQuery } from "@erpx/sales-server/public/rules/navigation";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { currentSession, type WorkContext } from "@erpx/identity-access-server/public/authorization";
import {commerceSalesDocuments} from '@erpx/commerce-server/public/commerce-pages';
import {workOrderRows} from '@erpx/commerce-server/public/commerce';
import {getOrder} from '@erpx/commerce-server/public/commerce-order-read';
import {salesEditorOptions,type SalesEditorOptions} from "@erpx/commerce-server/public/sales-editor";
import {salesPostingDocumentReadiness} from "@erpx/finance-server/public/sales-posting-setup";
import { crmWorkspace } from "@erpx/crm-server/public/crm";
import { crmIdentities } from "@erpx/crm-server/public/crm-identities";
import { analyticsOptions, crmAnalytics } from "@erpx/crm-server/public/crm-marketing-report";
import { legacyCrmReportFilters, nativeCrmReport } from "../../public/native-crm-report";
import { oasisDemoStagingEnabled } from "@erpx/platform-contracts/holding-hosts";
import { nativeCustomerFollowupWorkspaceRead } from "../../public/native-sales-followups";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { pricingWorkspace } from "@erpx/sales-server/public/sales-pricing";
import { salesToday } from "@erpx/sales-server/public/sales-customers";
import { nativeSalesDocuments } from "@erpx/sales-ui/public/native-sales-documents-page";
import { nativeCommerceOrderPage, nativeSalesEditorOptions } from "@erpx/sales-ui/public/native-commerce-orders-page";
import { nativeCrmPipeline } from "@erpx/sales-ui/public/native-crm-pipeline-page";
import { HubEmpty, HubPagination, HubSegments } from "@erpx/sales-ui/components/customers/hub-shell";
import { HubCreate, HubCursor, HubFilters, HubTable, hubPage } from "@erpx/sales-ui/components/customers/hub-list";
import styles from "@erpx/sales-ui/components/customers/hub.module.css";

export async function SalesTodayView({ actor, base, query }: { actor: WorkContext; base: string; query: HubQuery }) {
  const { requestHeaders: incoming } = await currentSession(), cookie = incoming.get("cookie");
  // An order-linked CTA bypasses the CRM pipeline hub gate: the follow-up
  // owner port has already scoped this actual quotation or Sales order.
  const orderId = queryValue(query, "orderId");
  const linkedSource = query.new === "1" && !!orderId;
  const data = await salesToday(actor, linkedSource ? { ...query, kind: "all" } : query), rows = hubPage(data.items, query);
  const newForm = query.new === "1" && (data.canCreateFollowup || linkedSource);
  // A linked source that the owner workspace cannot read (out of scope or
  // package history denied) fails closed with a notice below, never the
  // order picker and never a whole-page error.
  const source = newForm && orderId ? await nativeCustomerFollowupWorkspaceRead(actor, orderId, incoming).catch(() => null) : null;
  const sourceUnavailable = newForm && !!orderId && !source;
  const orders = newForm && !source && !sourceUnavailable ? (await workOrderRows(actor, undefined, cookie)).filter(row => ["quote", "sales"].includes(String(row.kind))) : [];
  const showCreate = data.canCreateFollowup || (linkedSource && (!!source || sourceUnavailable));
  return <>
    <div className={styles.filterRow}>
      <HubSegments base={base} hub="sales" query={query} name="owner" selected={queryValue(query, "owner", "mine")} label="Work ownership" values={[["mine", "My work"], ["team", "Team"]]} />
      {showCreate && <HubCreate base={base} hub="sales" query={query} label="New follow-up">
        {newForm && (sourceUnavailable ? (
          <InlineNotice tone="warning">A follow-up cannot be assigned from this quotation or order.</InlineNotice>
        ) : source ? (
          source.canCreate && source.order
            ? <CustomerFollowupForm base={base} order={source.order} recipients={source.recipients} purchase={source.purchase} inlineCreate />
            : <InlineNotice tone="warning">A follow-up cannot be assigned from this quotation or order.</InlineNotice>
        ) : <form className={styles.section} data-work-dirty="false">
          <input type="hidden" name="view" value="today" />
          <input type="hidden" name="new" value="1" />
          <Field appearance="standard">Customer quotation or order
            <Select appearance="standard" name="orderId" required defaultValue="">
              <option value="">Choose source</option>
              {orders.map(order => <option key={String(order.id)} value={String(order.id)}>{String(order.number)} · {String(order.party_name)}</option>)}
            </Select>
          </Field>
          <Button appearance="standard" variant="primary" type="submit">Continue</Button>
        </form>)}
      </HubCreate>}
    </div>
    <HubFilters query={query} placeholder="Search tasks and customers" filters={[{ name: "kind", label: "Task type", values: [["all", "All tasks"], ...(data.canReadCrm ? [["crm", "CRM & activities"], ["followups", "Follow-ups"]] as const : []), ...(data.canReadDocuments ? [["documents", "Sales documents"]] as const : [])] }, { name: "status", label: "Task status", values: [["", "Open tasks"], ["all", "All statuses"]] }]} />
    {data.unavailable.length > 0 && <InlineNotice tone="warning" role="status">Unable to load {data.unavailable.join(", ")}. Refresh to retry; the available tasks remain below.</InlineNotice>}
    {rows.length ? <HubTable label="Sales work" columns={["Next action", "Status", "Responsible", "Due"]}>{rows.map(row => <tr key={`${row.type}-${row.id}`}><td><Link className={styles.recordName} href={`${base}${row.href}`}>{row.title}</Link><span className={styles.meta}>{row.nextAction}{row.blocker ? ` · ${row.blocker}` : ""}</span></td><td data-label="Status"><StatusBadge appearance="standard" status={row.status} /></td><td data-label="Responsible">{row.responsibleQueue || "Unassigned"}</td><td data-label="Due" className={row.dueAt && row.dueAt < data.observedAt ? styles.overdue : undefined}>{row.dueAt ? <TimeText appearance="standard" value={row.dueAt} options={{ year: "numeric", month: "short", day: "numeric" }} /> : "No date"}</td></tr>)}</HubTable> : <HubEmpty title={data.unavailable.length ? "Some tasks are unavailable" : "No tasks in this view"}>Try Team or adjust the filters.</HubEmpty>}
    <HubPagination base={base} hub="sales" query={query} count={rows.length} total={data.items.length} />
  </>;
}
export async function SalesPipelineView({ actor, base, query }: { actor: WorkContext; base: string; query: HubQuery }) {
  const native = await nativeCrmPipeline(actor, { q: queryValue(query, "q"), stage: queryValue(query, "stage"), cursor: queryValue(query, "cursor") || undefined });
  if (!native && oasisDemoStagingEnabled(process.env))
    throw new ApiError(503, "NATIVE_CRM_PIPELINE_UNAVAILABLE", "The native CRM pipeline is unavailable.");
  const data = native ? undefined : await crmWorkspace(actor), search = queryValue(query, "q").trim().toLowerCase(), stage = queryValue(query, "stage");
  const items = native ? native.items : data!.items.filter(row => (!stage || String(row.stage ?? row.status) === stage) && (!search || `${row.title} ${row.customer_name} ${row.owner_name}`.toLowerCase().includes(search))), rows = native ? items : hubPage(items, query);
  const canCreate = native ? native.canCreate : data!.canCreate, purchase = native ? native.purchase : data!.purchase;
  const showCreate = canCreate && (purchase?.newWork !== false || query.new === "1");
  const identities = showCreate && query.new === "1" ? await crmIdentities(actor) : undefined;
  // Commands still use the retained owner read for their option lists; the native
  // list itself never falls back once configured.
  const formData = showCreate && query.new === "1" ? (native ? await crmWorkspace(actor) : data) : undefined;
  return <>
    <div className={styles.filterRow}><HubFilters query={query} placeholder="Search opportunities" filters={[{ name: "stage", label: "Pipeline stage", values: [["", "All stages"], ["open", "Lead"], ["discovery", "Discovery"], ["proposal", "Proposal"], ["negotiation", "Negotiation"], ["won", "Won"], ["lost", "Lost"], ["disqualified", "Disqualified"]] }]} />{showCreate && <HubCreate base={base} hub="sales" query={query} label="New lead">{identities && formData && <CRMConsole base={base} data={formData} identityData={identities} inlineCapture />}</HubCreate>}</div>
    {rows.length ? <HubTable label="Sales pipeline" columns={["Opportunity / customer", "Stage", "Owner", "Next date", "Value"]}>{rows.map(row => <tr key={String(row.id)}><td><Link className={styles.recordName} href={canonicalUiHref(`${base}/crm/${row.id}`)}>{String(row.title)}</Link><span className={styles.meta}>{String(row.customer_name ?? "Prospect")}</span></td><td data-label="Stage"><StatusBadge appearance="standard" status={String(row.stage ?? row.status)} /></td><td data-label="Owner">{String(row.owner_name ?? "Owner unavailable")}</td><td data-label="Next date">{String(row.close_date ?? row.due_date ?? "No date")}</td><td data-label="Value">{row.expected_minor !== null && row.expected_minor !== undefined ? <MoneyAmount units={String(row.expected_minor)} legacyScale={2} currency={String(row.currency)} /> : "—"}</td></tr>)}</HubTable> : <HubEmpty title="No opportunities match">Adjust your search or stage.</HubEmpty>}
    {native ? <HubCursor base={base} hub="sales" query={query} page={native} /> : <HubPagination base={base} hub="sales" query={query} count={rows.length} total={items.length} />}
  </>;
}
export async function SalesDocumentsView({ actor, base, query }: { actor: WorkContext; base: string; query: HubQuery }) {
  const kind = queryValue(query, "type", "quote") === "sales" ? "sales" : "quote", status = queryValue(query, "status");
  const purchase = await commercePurchaseControls(actor, {type:"kind",kind});
  const demo = oasisDemoStagingEnabled(process.env);
  const nativePage = await nativeSalesDocuments(actor, kind, {
    q: queryValue(query, "q"), cursor: queryValue(query, "cursor") || undefined, status,
  }, purchase?.history);
  if (!nativePage && demo)
    throw new ApiError(503, "NATIVE_SALES_DOCUMENTS_UNAVAILABLE", "The native Sales documents are unavailable.");
  const page = nativePage ?? await commerceSalesDocuments(actor, {
    view: kind, q: queryValue(query, "q"), cursor: queryValue(query, "cursor") || undefined, status,
  });
  const editing = queryValue(query, "edit");
  // The existing native Commerce public order port owns the selected document
  // facts and lines. `undefined` means its selector is unset, so only then is
  // the retained owner read used; a configured failure is never replaced.
  const nativeDetail = editing ? await nativeCommerceOrderPage(actor, editing) : undefined;
  if (editing && !nativeDetail && demo)
    throw new ApiError(503, "NATIVE_COMMERCE_ORDER_UNAVAILABLE", "The native Sales document is unavailable.");
  const detail = editing && !nativeDetail ? await getOrder(actor, editing) : null;
  const documentOrder = nativeDetail?.order ?? detail?.order ?? null,
    documentLines = nativeDetail?.lines ?? detail?.lines;
  if (documentOrder && documentOrder.kind !== kind) throw new ApiError(404, "ORDER_NOT_FOUND", "Sales document is not available in this view.");
  const readiness=await salesPostingDocumentReadiness(actor,kind),selected=query.new==="1"||!!editing;
  const options:SalesEditorOptions=selected&&readiness.ready&&hasPermission(actor,"commerce.sales")&&purchase?.newWork!==false
    ? await (demo ? nativeSalesEditorOptions(actor) : salesEditorOptions(actor,kind))
    : {products:[],parties:[],warehouses:[],nodes:[],priceLists:[],priceListItems:[],currency:""};
  const editorPurchase=readiness.ready?purchase:purchase?{...purchase,newWork:false}:{newWork:false,settleExisting:false,history:true,revision:"sales-posting-required",convertNewWork:false,stockNewWork:false,stockSettleExisting:false,financeSettleExisting:false,receivingSettleExisting:false};
  const editorOrder=documentOrder?Object.fromEntries(["id","version","party_id","price_list_id","warehouse_id","discount_reason","order_date","due_date","note"].map(field=>[field,(documentOrder as Record<string,string|number|null>)[field]??null])) as Record<string,string|number|null>:undefined,editorLines=documentLines?.map(line=>Object.fromEntries(["product_id","quantity_milli","price_minor","tax_bps"].map(field=>[field,(line as Record<string,string|number|null>)[field]??null])) as Record<string,string|number|null>);
  return <CommerceEnvironment purchase={purchase}>
    {!readiness.ready&&<InlineNotice role="status">Prepare and independently approve service Sales posting defaults before preparing a quotation or order. <Link href={canonicalUiHref(`${base}/customers-sales/sales/settings/posting`)}>Prepare service Sales posting</Link>. Goods with stock and cost posting require separate goods setup.</InlineNotice>}
    <div className={styles.filterRow}><HubSegments base={base} hub="sales" query={query} name="type" selected={kind} label="Sales document type" values={[["quote", "Quotations"], ["sales", "Sales orders"]]} />{hasPermission(actor, "commerce.sales") && (selected||purchase?.newWork !== false&&readiness.ready) && <HubCreate base={base} hub="sales" query={query} label={editing ? "Edit draft" : kind === "quote" ? "New quotation" : "New sales order"}>{selected&&<CommercePurchaseProvider purchase={editorPurchase}><OrderEditor base={base} options={options} kind={kind} order={editorOrder} lines={editorLines} initialOpen initialPartyId={queryValue(query, "customerId")} /></CommercePurchaseProvider>}</HubCreate>}</div>
    {hasPermission(actor,"commerce.sales")&&<p><Link href={canonicalUiHref(`${base}/customers-sales/sales/settings/services`)}>Service catalogue</Link></p>}
    <HubFilters query={query} placeholder="Search number or customer" filters={[{ name: "status", label: "Document status", values: [["", "All statuses"], ["draft", "Draft"], ["submitted", "Submitted"], ["confirmed", "Confirmed"], ["partially_fulfilled", "Partially fulfilled"], ["fulfilled", "Fulfilled"], ["converted", "Converted"], ["cancelled", "Cancelled"]] }]} />
    {page.items.length ? <HubTable label={kind === "quote" ? "Quotations" : "Sales orders"} columns={["Document / customer", "Status", "Date", "Value"]}>{page.items.map(row => <tr key={String(row.id)}><td><Link className={styles.recordName} href={canonicalUiHref(`${base}/commerce/orders/${row.id}?view=${kind}`)}>{String(row.number)}</Link><span className={styles.meta}>{String(row.party_name)}</span></td><td data-label="Status"><StatusBadge appearance="standard" status={String(row.state)} /></td><td data-label="Date">{String(row.order_date)}</td><td data-label="Value"><MoneyAmount units={(BigInt(String(row.subtotal_minor)) + BigInt(String(row.tax_minor))).toString()} legacyScale={2} currency={String(row.currency)} /></td></tr>)}</HubTable> : <HubEmpty title="No sales documents match">Adjust your search or create a document.</HubEmpty>}
    <HubCursor base={base} hub="sales" query={query} page={page} />
  </CommerceEnvironment>;
}
export async function SalesPricingView({ actor, base }: { actor: WorkContext; base: string }) {
  return <section className={styles.section}><SalesPricingConsole base={base} data={await pricingWorkspace(actor)} /></section>;
}
export async function SalesReportsView({ actor, base, query }: { actor: WorkContext; base: string; query: HubQuery }) {
  const filters = {
    from: query.from === undefined ? undefined : queryValue(query, "from"),
    to: query.to === undefined ? undefined : queryValue(query, "to"),
    branchId: queryValue(query, "branchId") || undefined,
    propertyId: queryValue(query, "propertyId") || undefined,
    campaignId: queryValue(query, "campaignId") || undefined,
    ownerId: queryValue(query, "ownerId") || undefined,
  };
  const [report, options] = oasisDemoStagingEnabled(process.env)
    ? await nativeCrmReport(actor, filters, (await currentSession()).requestHeaders).then(result => [result.data, result.options] as const)
    : await Promise.all([crmAnalytics(actor, legacyCrmReportFilters(filters)), analyticsOptions(actor)]);
  return <section className={styles.section}><AnalyticsReport kind="crm" base={base} report={report} options={options} workspaceHref={canonicalUiHref(`${base}/sales?view=reports`)} /></section>;
}
