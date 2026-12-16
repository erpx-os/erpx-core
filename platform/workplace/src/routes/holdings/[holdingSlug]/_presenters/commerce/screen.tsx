import { commercePurchaseControls } from "@erpx/commerce-server/public/purchase-controls";
import { CommerceEnvironment } from "@erpx/commerce-ui/components/purchase-context";
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import catalogStyles from "@erpx/platform-workplace/routes/holdings/[holdingSlug]/_presenters/commerce/catalog.module.css";
import {SectionWorkspace} from "@erpx/platform-workplace/components/section-workspace";
import {sectionWorkspaceTopics,workspaceTopicLinks} from "@erpx/work-projection-ui/lib/section-workspaces";
import type {RouteSearch} from "@erpx/platform-shared-ui/lib/route-context";
import { commercePresentationQueries } from "@erpx/commerce-server/public/presentation-queries";

import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";
import { Button, Field, Table, TableFrame, TextInput } from "@erpx/platform-ui/components/foundation";
import {
  FeaturePage,
  FeatureTabs,
  FeatureWidget,
  WidgetGrid,
} from "@erpx/platform-shared-ui/components/features/feature-page";
import { MoneyAmount } from "@erpx/finance-ui/components/money/currency-provider";
import { ListPagination } from "@erpx/platform-ui/components/list-pagination";
import { StatusBadge } from "@erpx/platform-ui/components/primitives";
import { MasterEditor } from "@erpx/commerce-ui/components/lazy-master-editor";
import { OrderEditor } from "@erpx/commerce-ui/components/lazy-order-editor";
import { minorToDecimal } from "@erpx/finance-ui/lib/finance-money";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { commerceNavigationViews } from "@erpx/work-projection-ui/lib/workplace-navigation";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { publicScope, requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import {commercePage,commercePermissions} from '@erpx/commerce-server/public/commerce';
import { nativeInventoryStockRegisterFromHeaders, selectNativeStockRegisterView } from "@erpx/inventory-ui/lib/native-availability";

import { canApproveCounts, canPrepareCounts, canReadCounts } from "@erpx/inventory-server/public/inventory-counts";
import { listInventoryReorderPolicies } from "@erpx/inventory-server/public/inventory-reorder-policies";
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { ApiError } from "@erpx/platform-runtime-server/public/http";

import { RecordLink as Link } from "@erpx/records-ui/components/record-link";
import { redirect } from "next/navigation";
import { salesCustomerLegacyDestination } from "@erpx/sales-server/public/rules/navigation";
import { SalesPricingConsole } from "@erpx/sales-ui/components/sales-pricing-console";
import { pricingWorkspace } from "@erpx/sales-server/public/sales-pricing";
import { CustomerNotificationSettingsForm } from "@erpx/commerce-ui/components/commerce-controls";
import { InventoryReorderConsole } from "@erpx/inventory-ui/components/inventory-reorder-console";
import { customerNotificationSettings } from "@erpx/sales-server/public/sales-customer-notifications";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { frontWorkspaceHref } from "@erpx/work-projection-server/public/front-app";
import { RecordDocumentPanel } from "@erpx/files-ui/components/record-document-panel";
import { MediaPublicationPanel } from "@erpx/files-ui/components/media-publication-panel";
import { AttachmentFeatureSurface } from "@erpx/files-ui/components/attachment-feature-context";
import { Card, FilterBar } from "@erpx/platform-ui/components/foundation";
import { headers } from "next/headers";
export const dynamic = "force-dynamic";
export default async function CommercePage({
  params,
  searchParams,
}: {
  params: Promise<{ holdingSlug: string }>;
  searchParams: Promise<{
    view?: string;
    kind?: string;
    q?: string;
    request?: string;
    cursor?: string;
    movementCursor?: string;
    new?: string;
    edit?: string;
    files?: string;
    lotFiles?: string;
  }>;
}) {
  const cookie = (await headers()).get("cookie");
  const { holdingSlug } = await params;
  const actor = await requireWorkContext(holdingSlug);
  const base = workspaceBase(publicScope(actor));
  const frontPosHref = await frontWorkspaceHref(actor, "pos");
  const permissions = commercePermissions(actor);
  const search = await searchParams;
  const view = [
    "sales",
    "quote",
    "pricing",
    "purchase",
    "stock",
    "products",
    "parties",
    "warehouses",
  ].includes(search.view ?? "")
    ? search.view!
    : "sales";
  let partyKind: "customer" | "supplier" = search.kind === "supplier" ? "supplier" : "customer";
  if (view === "parties") {
    if (search.edit) {
      const presentation = await commercePresentationQueries(actor.holdingId);
      const edited = await presentation.commerceEntrypointFinanceFacts().editedPartyKind(search.edit,actor.companyId);
      if (edited?.kind === "customer" || edited?.kind === "supplier") partyKind = edited.kind;
    }
    if (search.kind !== partyKind) {
      const target = new URLSearchParams();
      for (const [key, value] of Object.entries(search)) if (value) target.set(key, value);
      target.delete("cursor");
      target.set("view", "parties");
      target.set("kind", partyKind);
      redirect(canonicalUiHref(`${base}/commerce?${target}`));
    }
  }
  const destination = salesCustomerLegacyDestination(base, "commerce", { ...search, view, kind: partyKind });
  if (destination) redirect(destination);
  if (view === "pricing") return <PriceListPage actor={actor} base={base} query={search} />;
  const nativeActor =
    actor.authority && actor.iam
      ? {
          userId: actor.userId,
          holdingId: actor.holdingId,
          holdingSlug,
          companyId: actor.companyId,
          branchId: actor.branchId,
          departmentId: actor.departmentId,
          assignmentId: actor.assignmentId,
          revision: actor.authority.revision,
          assignmentVersion: actor.authority.assignmentVersion,
          branchSlug: actor.scope.kind === "holding" ? undefined : actor.scope.branchSlug ?? undefined,
          departmentSlug: actor.scope.kind === "department" ? actor.scope.departmentSlug ?? undefined : undefined,
        }
      : undefined;
  const nativeRegister =
    view === "stock"
      ? await nativeInventoryStockRegisterFromHeaders(nativeActor, holdingSlug).catch((error) =>
          pageError(error, holdingSlug),
        )
      : undefined;
  let data: Awaited<ReturnType<typeof commercePage>>;
  try {
    data = await commercePage(actor, { ...search, view, kind: partyKind });
  } catch (error) {
    // The stock view is an Inventory register read. When the native register is
    // configured, Commerce posting setup is not a prerequisite for that view.
    if (view !== "stock" || !nativeRegister || !(error instanceof ApiError && error.code === "COMMERCE_SETUP_REQUIRED")) {
      return pageError(error, holdingSlug);
    }
    data = {
      orders: [],
      products: [],
      parties: [],
      warehouses: [],
      stock: [],
      moves: [],
      nodes: [],
      currency: nativeRegister.currency,
      page: undefined,
      movementPage: null,
      options: null,
      inTransit: [],
    } as unknown as typeof data;
  }
  const requestData = search.request
    ? await (await commercePresentationQueries(actor.holdingId)).employeeRequestDetail(actor, search.request, cookie).catch((error) => pageError(error, holdingSlug))
    : null;
  const notificationSettings =
    view === "parties" && partyKind === "customer"
      ? await customerNotificationSettings(actor)
      : null;
  const reorderPolicies =
    view === "stock" && canReadCounts(actor) ? await listInventoryReorderPolicies(actor) : [];
  const sourceRequest =
    requestData?.request.kind === "purchase" &&
    requestData.actions.includes("link-order") &&
    !requestData.request.purchase_order_id
      ? {
          id: requestData.request.id,
          version: requestData.request.version,
          neededDate: requestData.request.needed_date,
          note: `${requestData.request.title} · ${requestData.request.description}`.slice(0, 2000),
        }
      : undefined;
  const orderOptions = data.options
    ? requestData
      ? {
          ...data.options,
          warehouses: data.options.warehouses.filter(
            (w) => w.branch_id === requestData.request.branch_id,
          ),
        }
      : data.options
    : null;
  const tabs = commerceNavigationViews;
  const orders = data.orders.filter(
    (o) =>
      o.kind === view &&
      (!search.q ||
        `${o.number} ${o.party_name} ${o.state}`.toLowerCase().includes(search.q.toLowerCase())),
  );
  const canCreateMaster =
    view === "parties"
      ? partyKind === "customer"
        ? permissions.sales
        : permissions.purchase
      : permissions.stock;
  const area =
    view === "parties"
      ? partyKind === "customer"
        ? "CRM"
        : "Procurement"
      : view === "purchase"
        ? "Procurement"
        : ["stock", "products", "warehouses"].includes(view)
          ? "Inventory"
          : "Sales";
  const pageTitle =
    view === "parties"
      ? partyKind === "customer"
        ? "Customer directory"
        : "Suppliers"
      : (tabs.find(([id]) => id === view)?.[1] ?? "Records");
  const selectedProduct =
    view === "products" && search.files
      ? data.products.find((row) => String(row.id) === search.files)
      : null;
  const lotRecords =
    view === "stock" && hasPermission(actor, "inventory.read")
      ? nativeRegister
        ? nativeRegister.lots.map((lot) => ({
            id: lot.id,
            version: lot.version,
            lot_code: lot.lot_code,
            serial_number: lot.serial_number,
            status: lot.status,
            sku: lot.sku,
            name: lot.sku,
          }))
        : (await (await commercePresentationQueries(actor.holdingId)).commerceEntrypointInventoryFacts().lotRecords(actor.companyId,actor.branchId??null)).results
      : [];
  const selectedLot = search.lotFiles
    ? lotRecords.find((row) => String(row.id) === search.lotFiles)
    : null;
  const purchase = view === "quote" || view === "sales" || view === "purchase" ? await commercePurchaseControls(actor,{type:"kind",kind:view}) : undefined;
  const stockView = selectNativeStockRegisterView(nativeRegister, undefined);
  const stockRows = stockView?.rows ?? data.stock;
  const stockCurrency = stockView?.currency ?? data.currency;
  return (
    <CommerceEnvironment purchase={purchase}><FeaturePage className="ui-page-content" data-source="live">
      <header className="ui-section-header">
        <div>
          <p className="eyebrow">{area}</p>
          <h1>{pageTitle}</h1>
          <p className="muted">Company records and next actions · {stockCurrency}</p>
        </div>
        {permissions.finance && (
          <UiActionLink appearance="standard" variant="secondary" href={canonicalUiHref(`${base}/finance`)}>
            Finance
          </UiActionLink>
        )}
      </header>
      {!["products","warehouses"].includes(view)&&<FeatureTabs appearance="standard" />}
      {["sales", "quote"].includes(view) && (
        <div className="ui-form-actions">
          <UiActionLink appearance="standard" variant="secondary" href={canonicalUiHref(`${base}/crm`)}>
            Leads &amp; opportunities
          </UiActionLink>
          <UiActionLink appearance="standard" variant="secondary" href={canonicalUiHref(`${base}/commerce?view=pricing`)}>
            Price lists &amp; discount controls
          </UiActionLink>
        </div>
      )}
      {view === "purchase" && (
        <UiActionLink appearance="standard" variant="secondary" className="self-start" href={canonicalUiHref(`${base}/procurement-rfqs`)}>
          Supplier quotations &amp; award reviews
        </UiActionLink>
      )}
      <SectionWorkspace nested showHeading={false} embedded={!["products","warehouses"].includes(view)} title="Products, warehouses & pricing" selected={view} items={workspaceTopicLinks(base,search,sectionWorkspaceTopics.catalog.filter(topic=>topic.id!=='pricing'||permissions.sales&&!actor.branchId&&!actor.departmentId))} context={pageTitle}>
      <WidgetGrid>
        {requestData && (
          <FeatureWidget appearance="standard" id="operations-sales-approved-request" title="Approved request">
            <Card as="section" appearance="standard" className="ui-panel">
              <Link href={canonicalUiHref(`${base}/requests/${requestData.request.id}`)}>
                {requestData.request.title}
              </Link>
              {requestData.items.map((item, i) => (
                <p key={i}>
                  {item.description} · {item.quantity} {item.unit ?? "each"}
                  {item.estimatedCost
                    ? ` · Estimate ${requestData.request.currency} ${item.estimatedCost}`
                    : ""}
                </p>
              ))}
              <p className="muted">
                {sourceRequest
                  ? "Match the requested items to products and review supplier prices. Saving creates the linked purchase order."
                  : "Return to the request to see its current handoff and next action."}
              </p>
            </Card>
          </FeatureWidget>
        )}

        {["sales", "quote", "purchase"].includes(view) && (
          <>
            <FeatureWidget className={view==='parties'?undefined:catalogStyles.embedded} appearance="standard" id="commerce-records" title={["sales", "quote", "purchase"].includes(view) ? "Document register" : pageTitle}>
              <FilterBar className="ui-filter-bar">
                <TextInput appearance="standard" type="hidden" name="view" value={view} />
                <Field appearance="standard">
                  Search orders
                  <TextInput appearance="standard"
                    name="q"
                    defaultValue={search.q}
                    placeholder="Order, customer or status"
                  />
                </Field>
                <Button appearance="standard" type="submit" variant="secondary">
                  Search
                </Button>
              </FilterBar>
              <TableFrame appearance="standard" label="Records" className="business-table-wrap">
                <Table className="business-table">
                  <thead>
                    <tr>
                      <th>Document</th>
                      <th>Customer / supplier</th>
                      <th>Required date</th>
                      <th data-align="right">Total</th>
                      <th>Status</th>
                    </tr>
                  </thead>
                  <tbody>
                    {orders.map((o) => (
                      <tr key={String(o.id)}>
                        <td>
                          <Link href={canonicalUiHref(`${base}/commerce/orders/${o.id}?view=${view}`)}>
                            {String(o.number)}
                          </Link>
                        </td>
                        <td>{String(o.party_name)}</td>
                        <td>{String(o.due_date)}</td>
                        <td data-align="right" className="whitespace-nowrap">
                          <MoneyAmount
                            units={(
                              BigInt(String(o.subtotal_minor)) + BigInt(String(o.tax_minor))
                            ).toString()}
                            currency={String(o.currency)}
                            date={String(o.order_date)}
                            legacyScale={2}
                          />
                        </td>
                        <td>
                          <StatusBadge appearance="standard" status={String(o.state)} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </Table>
              </TableFrame>
              {!orders.length && <p className="muted">No orders match this view.</p>}
              <ListPagination {...data.page} query={search} count={data.page.items.length} />
            </FeatureWidget>
            {(view === "purchase" ? permissions.purchase : permissions.sales) &&
              (!requestData || !!sourceRequest) &&
              (orderOptions ? (
                <FeatureWidget appearance="standard" id="operations-sales-order-details" title="Order details">
                  <OrderEditor drawer
                    base={base}
                    options={orderOptions}
                    kind={view}
                    sourceRequest={sourceRequest}
                  />
                </FeatureWidget>
              ) : (
                <UiActionLink appearance="standard" variant="primary" href={`?view=${view}&new=1`}>
                  New document
                </UiActionLink>
              ))}
          </>
        )}
        {view === "stock" && (
          <>
            {data.inTransit.length > 0 && (
              <Card as="section" appearance="standard" className="ui-panel">
                <h2>Stock travelling between warehouses</h2>
                {data.inTransit.map((t) => (
                  <p key={String(t.currency)}>
                    {String(t.line_count)} product lines · {String(t.currency)}{" "}
                    {minorToDecimal(Number(t.value_minor))} remain in company inventory, excluded
                    from available warehouse stock.
                  </p>
                ))}
                <Link href={canonicalUiHref(`${base}/stock-transit`)}>
                  Review dispatch, receiving and discrepancies
                </Link>
              </Card>
            )}
            {canReadCounts(actor) && (
              <div className="ui-form-actions">
                <UiActionLink appearance="standard" variant="primary" href={canonicalUiHref(`${base}/stock-counts`)}>
                  Stock counts & adjustments
                </UiActionLink>
                <UiActionLink appearance="standard" variant="secondary" href={canonicalUiHref(`${base}/stock-transfers`)}>
                  Warehouse transfers
                </UiActionLink>
              </div>
            )}
            {canReadCounts(actor) && (canPrepareCounts(actor) || canApproveCounts(actor)) && (
              <InventoryReorderConsole
                base={base}
                readerId={actor.userId}
                canPrepare={canPrepareCounts(actor)}
                canApprove={canApproveCounts(actor)}
                policies={reorderPolicies}
                warehouses={data.warehouses.map((w) => ({
                  id: String(w.id),
                  name: String(w.name),
                  status: String(w.status),
                }))}
                products={data.products.map((p) => ({
                  id: String(p.id),
                  name: String(p.name),
                  sku: String(p.sku),
                  unit: String(p.unit),
                  status: String(p.status),
                }))}
              />
            )}
            <FeatureWidget appearance="standard" id="operations-sales-stock-on-hand" title="Stock position">
              <Card as="section" appearance="standard" className="ui-panel">
                <p className="muted">
                  Available stock excludes the larger of reservations or quarantine because an
                  existing reservation can be quarantined. In-transit stock is shown separately
                  until receipt.
                </p>
                <TableFrame appearance="standard" label="Records" className="business-table-wrap">
                  <Table className="business-table">
                    <thead>
                      <tr>
                        <th>SKU / product</th>
                        <th>Warehouse</th>
                        <th>Traceability</th>
                        <th>On hand</th>
                        <th>Reserved</th>
                        <th>Quarantined</th>
                        <th>In transit</th>
                        <th>Available</th>
                        <th>Inventory value ({stockCurrency})</th>
                      </tr>
                    </thead>
                    <tbody>
                      {stockRows.map((s) => {
                        const available = Math.max(
                          0,
                          Number(s.quantity_milli) -
                            Math.max(
                              Number(s.reserved_milli ?? 0),
                              Number(s.quarantined_milli ?? 0),
                            ),
                        );
                        return (
                          <tr key={`${s.warehouse_id}-${s.product_id}`}>
                            <td>
                              <Link href={canonicalUiHref(`${base}/record-details/stock_position/${encodeURIComponent(String(s.product_id))}`)} record={{kind:"stock_position",id:String(s.product_id),args:{warehouseId:String(s.warehouse_id)}}}>{String(s.sku)} · {String(s.name)}</Link>
                            </td>
                            <td>{String(s.warehouse_name)}</td>
                            <td>{s.tracking_mode === "none" ? "None" : String(s.tracking_mode)}</td>
                            <td>
                              {Number(s.quantity_milli) / 1000} {String(s.unit)}
                            </td>
                            <td>{Number(s.reserved_milli ?? 0) / 1000}</td>
                            <td>{Number(s.quarantined_milli ?? 0) / 1000}</td>
                            <td>{Number(s.in_transit_milli ?? 0) / 1000}</td>
                            <td>{available / 1000}</td>
                            <td>{minorToDecimal(Number(s.value_minor))}</td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </Table>
                </TableFrame>
                {!stockRows.length && (
                  <p className="muted">
                    Receive a purchase order or record and approve a physical count to establish
                    stock.
                  </p>
                )}
              </Card>
            </FeatureWidget>
            {nativeRegister && (
              <FeatureWidget appearance="standard" id="operations-inventory-stock-register" title="Physical count register and lot reconciliation">
                <Card as="section" appearance="standard" className="ui-panel">
                  <p className="muted">
                    Tracked aggregate stock must equal the per-lot balances. Counts retain their
                    current lifecycle version; an initial physical source is marked explicitly.
                  </p>
                  <dl>
                    <dt>Tracked stock</dt>
                    <dd>
                      {nativeRegister.totals.tracked_quantity_milli / 1000} ·{" "}
                      {minorToDecimal(nativeRegister.totals.tracked_value_minor)}{" "}
                      {nativeRegister.currency}
                    </dd>
                    <dt>Lot balances</dt>
                    <dd>
                      {nativeRegister.totals.lot_quantity_milli / 1000} ·{" "}
                      {minorToDecimal(nativeRegister.totals.lot_value_minor)}{" "}
                      {nativeRegister.currency}
                    </dd>
                    <dt>Reconciliation</dt>
                    <dd>
                      <StatusBadge
                        appearance="standard"
                        status={nativeRegister.totals.consistent ? "matched" : "mismatch"}
                      />
                    </dd>
                  </dl>
                  {nativeRegister.counts.length > 0 && (
                    <TableFrame appearance="standard" label="Count register" className="business-table-wrap">
                      <Table className="business-table">
                        <thead>
                          <tr>
                            <th>Count</th>
                            <th>Warehouse</th>
                            <th>Date</th>
                            <th>Version</th>
                            <th>Value</th>
                            <th>Status</th>
                          </tr>
                        </thead>
                        <tbody>
                          {nativeRegister.counts.map((count) => (
                            <tr key={count.id}>
                              <td>
                                <Link href={canonicalUiHref(`${base}/stock-counts/${count.id}`)}>
                                  {count.number}
                                </Link>
                                {count.initial_physical_source ? " · initial" : ""}
                              </td>
                              <td>{count.warehouse_name}</td>
                              <td>{count.count_date}</td>
                              <td>{count.version}</td>
                              <td>
                                {minorToDecimal(count.net_value_minor)} {nativeRegister.currency}
                              </td>
                              <td>
                                <StatusBadge appearance="standard" status={count.status} />
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </Table>
                    </TableFrame>
                  )}
                </Card>
              </FeatureWidget>
            )}
            <AttachmentFeatureSurface>
              {!!lotRecords.length && (
                <FeatureWidget appearance="standard" id="operations-sales-lot-documents" title="Lot and serial documents">
                  <Card as="section" appearance="standard" className="ui-panel">
                    <p className="muted">
                      Certificates, labels, and COA files belong to the canonical lot or serial
                      record, not to the stock-balance projection.
                    </p>
                    <div className="ui-form-actions">
                      {lotRecords.map((lot) => (
                        <UiActionLink appearance="standard"
                          variant="secondary"
                          key={String(lot.id)}
                          href={canonicalUiHref(`${base}/record-details/inventory_lot/${encodeURIComponent(String(lot.id))}`)}
                        >
                          {String(lot.sku)} ·{" "}
                          {lot.serial_number
                            ? `Serial ${String(lot.serial_number)}`
                            : `Lot ${String(lot.lot_code)}`}
                        </UiActionLink>
                      ))}
                    </div>
                    {selectedLot && (
                      <RecordDocumentPanel appearance="standard"
                        base={base}
                        targetType="inventory_lot"
                        targetId={String(selectedLot.id)}
                        expectedTargetVersion={Number(selectedLot.version)}
                        editable={permissions.stock}
                        title={`${String(selectedLot.sku)} · ${selectedLot.serial_number ? `Serial ${String(selectedLot.serial_number)}` : `Lot ${String(selectedLot.lot_code)}`}`}
                        purposes={[
                          {
                            key: "coa",
                            label: "Certificate of analysis",
                            description: "Attach the COA issued for this exact lot or serial.",
                          },
                          {
                            key: "certificate",
                            label: "Certificate",
                            description:
                              "Attach the applicable conformity, origin, calibration, or other controlled certificate.",
                          },
                          {
                            key: "label_photo",
                            label: "Label photo",
                            description:
                              "Attach a clear label or packaging photo for traceability.",
                          },
                        ]}
                      />
                    )}
                  </Card>
                </FeatureWidget>
              )}
            </AttachmentFeatureSurface>
            <FeatureWidget appearance="standard" id="operations-sales-movement-history" title="Movement history">
              <Card as="section" appearance="standard" className="ui-panel">
                {data.moves.map((m) => (
                  <Link
                    className="ui-record-item"
                    key={String(m.id)}
                    href={
                      String(m.source_type).startsWith("pos_")
                        ? `${frontPosHref ?? canonicalUiHref(`${base}/pos`)}?movement=${m.id}`
                        : m.source_type === "pms"
                          ? canonicalUiHref(`${base}/pms/inventory?property=${m.source_id}`)
                          : m.source_type === "transit"
                            ? canonicalUiHref(`${base}/stock-transit/${m.source_id}`)
                            : m.source_type === "transfer"
                              ? canonicalUiHref(`${base}/stock-transfers/${m.source_id}`)
                              : m.source_type === "stock_count"
                                ? canonicalUiHref(`${base}/stock-counts/${m.source_id}`)
                                : canonicalUiHref(`${base}/commerce/orders/${m.order_id}`)
                    }
                  >
                    <strong>{String(m.sku)}</strong>
                    <span>
                      {Number(m.quantity_milli) / 1000} units · {String(m.warehouse_name)}
                    </span>
                    <span>
                      {String(m.order_number)} · {String(m.fulfillment_date)}
                    </span>
                  </Link>
                ))}
                {data.movementPage && (
                  <ListPagination
                    {...data.movementPage}
                    cursorName="movementCursor"
                    query={search}
                    count={data.movementPage.items.length}
                  />
                )}
              </Card>
            </FeatureWidget>
          </>
        )}
        {["products", "parties", "warehouses"].includes(view) && (
          <FeatureWidget className={view==='parties'?undefined:catalogStyles.embedded} appearance="standard" id="commerce-records" title={["sales", "quote", "purchase"].includes(view) ? "Document register" : pageTitle}>
            {view === "parties" && permissions.approve && notificationSettings && (
              <CustomerNotificationSettingsForm base={base} settings={notificationSettings} />
            )}
            {canCreateMaster &&
              (data.options && search.new === "1" ? (
                <FeatureWidget appearance="standard" id="operations-sales-new-entry" title="New entry">
                  <MasterEditor
                    base={base}
                    kind={view as "products" | "parties" | "warehouses"}
                    partyKind={view === "parties" ? partyKind : undefined}
                    options={data.options}
                    initialOpen
                  />
                </FeatureWidget>
              ) : (
                <UiActionLink appearance="standard"
                  variant="primary"
                  href={`?view=${view}${view === "parties" ? `&kind=${partyKind}` : ""}&new=1`}
                >
                  New entry
                </UiActionLink>
              ))}
            <TableFrame appearance="standard" label="Records" className={view==='parties'?"business-table-wrap":`business-table-wrap ${catalogStyles.register}`}>
              <Table className="business-table">
                <thead>
                  <tr>
                    <th>Code</th>
                    <th>Name</th>
                    <th>Details</th>
                    <th>Status</th>
                    <th>Action</th>
                  </tr>
                </thead>
                <tbody>
                  {data[view as "products" | "parties" | "warehouses"].map((row) => (
                    <tr key={String(row.id)}>
                      <td><Link href={canonicalUiHref(`${base}/record-details/${view === "products" ? "product" : view === "parties" ? "party" : "warehouse"}/${encodeURIComponent(String(row.id))}`)} record={{kind:view === "products" ? "product" : view === "parties" ? "party" : "warehouse",id:String(row.id)}}>{String(row.sku ?? row.code)}</Link></td>
                      <td>{String(row.name)}</td>
                      <td>
                        {view === "products"
                          ? `${data.currency} ${minorToDecimal(Number(row.price_minor))} / ${row.unit} · ${row.tracking_mode === "none" ? "untracked" : `${row.tracking_mode} tracked`}`
                          : view === "parties"
                            ? `${row.kind} · ${row.payment_terms_days} days${row.kind === "customer" ? ` · ${row.notification_consent}${row.notification_email ? ` · ${row.notification_email}` : ""}` : ""}`
                            : String(row.branch_id)}
                      </td>
                      <td>
                        <StatusBadge appearance="standard" status={String(row.status)} />
                      </td>
                      <td>
                        <div className="ui-form-actions">
                          {(view === "parties"
                            ? row.kind === "supplier"
                              ? permissions.purchase
                              : permissions.sales
                            : permissions.stock) &&
                            (data.options && search.edit === row.id ? (
                              <MasterEditor
                                base={base}
                                kind={view as "products" | "parties" | "warehouses"}
                                partyKind={view === "parties" ? partyKind : undefined}
                                options={data.options}
                                row={row}
                                initialOpen
                              />
                            ) : (
                              <Link
                                href={`?view=${view}${view === "parties" ? `&kind=${partyKind}` : ""}&edit=${row.id}${search.cursor ? `&cursor=${encodeURIComponent(search.cursor)}` : ""}`}
                              >
                                Edit
                              </Link>
                            ))}
                          {view === "products" && (
                            <AttachmentFeatureSurface>
                              <Link
                                href={`?view=products&files=${encodeURIComponent(String(row.id))}${search.cursor ? `&cursor=${encodeURIComponent(search.cursor)}` : ""}`}
                              >
                                Files
                              </Link>
                            </AttachmentFeatureSurface>
                          )}
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </Table>
            </TableFrame>
            {selectedProduct && (
              <>
                <RecordDocumentPanel appearance="standard"
                  base={base}
                  targetType="product"
                  targetId={String(selectedProduct.id)}
                  expectedTargetVersion={Number(selectedProduct.version)}
                  editable={permissions.stock}
                  title={`${String(selectedProduct.sku)} · product media and documents`}
                  purposes={[
                    {
                      key: "product_image",
                      label: "Product images",
                      description:
                        "Attach private product, label, packaging, or catalog-source images. Public use requires a separately approved sanitized publication.",
                    },
                    {
                      key: "specification",
                      label: "Product specification",
                      description:
                        "Attach the controlled product specification, data sheet, or approved instructions.",
                    },
                  ]}
                />
                <MediaPublicationPanel appearance="standard"
                  base={base}
                  targetType="product"
                  targetId={String(selectedProduct.id)}
                  purposeKey="product_image"
                  title={`${String(selectedProduct.sku)} · approved storefront media`}
                  canCreate={permissions.stock}
                  canReview={permissions.approve}
                />
              </>
            )}
            <ListPagination {...data.page} query={search} count={data.page.items.length} />
          </FeatureWidget>
        )}
      </WidgetGrid></SectionWorkspace>
    </FeaturePage></CommerceEnvironment>
  );
}

async function PriceListPage({ actor, base, query }: { actor: WorkContext; base: string; query:RouteSearch }) {
  const data = await pricingWorkspace(actor);
  return (
    <FeaturePage className="ui-page-content" data-source="live">
      <header className="ui-section-header">
        <div>
          <p className="eyebrow">Sales pricing control</p>
          <h1>Price lists and discounts</h1>
          <p className="muted">
            Approved prices, effective dates, customer scope, and independent discount authority
          </p>
        </div>
        <UiActionLink appearance="standard" variant="secondary" href={canonicalUiHref(`${base}/commerce?view=sales`)}>
          Sales orders
        </UiActionLink>
      </header>
      <SectionWorkspace nested showHeading={false} title="Products, warehouses & pricing" selected="pricing" items={workspaceTopicLinks(base,query,sectionWorkspaceTopics.catalog)} context="Approved price lists and discounts"><SalesPricingConsole base={base} data={data} /></SectionWorkspace>
    </FeaturePage>
  );
}
