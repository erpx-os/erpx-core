"use client";
import { PosPackageNotice } from "@erpx/pos-ui/components/pos-package-notice";
import {posReceiptHref} from "@erpx/pos-ui/lib/receipt-route";
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import dynamic from "next/dynamic";
import { PosRecordDetail } from "@erpx/records-ui/components/pos-record-detail";
import { RecordDrawer } from "@erpx/records-ui/components/record-drawer";
import { Badge, Button as UiButton, Card, Field, TextInput } from "@erpx/platform-ui/components/foundation";
import { PageHeader } from "@erpx/platform-ui/components/primitives";
import { FormDisclosure } from "@erpx/platform-ui/components/form-disclosure";
import { useProductNavigationScope, useProductPathname } from "@erpx/platform-workplace/components/product-link-context";
import { WidgetGrid } from "@erpx/platform-shared-ui/components/features/feature-page";
import { usePosController } from "@erpx/pos-ui/components/pos-controller";
import type { PosInitialRead } from "@erpx/pos-ui/lib/pos-read-identity";
import type { PosWorkspace } from "@erpx/pos-server/public/pos";
import type {PosRow} from '@erpx/pos-server/public/pos-core';
import { type FormEvent, type ReactNode } from "react";
import styles from "@erpx/pos-ui/components/standard-pos-backoffice-console.module.css";
import { FrontLocalizedTree, useFrontLanguage } from "@erpx/platform-front/components/front-language";
import { frontText } from "@erpx/platform-shared-ui/lib/front-language";
import { StandardPosBackofficeNavigation } from "@erpx/pos-ui/components/standard-pos-backoffice-navigation";
import { posMenu } from "@erpx/platform-shared-ui/components/hospitality/module-menu";


const PosReceipt = dynamic(() => import("@erpx/pos-ui/components/pos-receipt").then(module => module.PosReceipt));


type Row = PosRow;


const s = (r: Row, k: string) => String(r[k] ?? "");


const n = (r: Row, k: string) => Number(r[k] ?? 0);


const fields = (e: FormEvent<HTMLFormElement>) => {
  e.preventDefault();
  return new FormData(e.currentTarget);
};


const text = (f: FormData, k: string) => String(f.get(k) ?? "");


const labels: Record<string, string> = {
  open: "Open",
  held: "Held",
  payment_pending: "Payment pending",
  completed: "Succeeded",
  cancelled: "Cancelled",
  merged: "Merged",
  draft: "Not sent",
  queued: "Kitchen pending",
  preparing: "In progress",
  ready: "Ready",
  delivered: "Delivered",
  requested: "Pending",
  pending: "Awaiting result",
  succeeded: "Succeeded",
  failed: "Failed",
  exception: "Needs review",
  closed: "Cash session closed",
  reviewed: "Reviewed",
  approved: "Approved",
  rejected: "Rejected",
  processing: "Refunding",
  onboarding: "Onboarding",
  unconfigured: "Not configured",
  active: "Active",
  inactive: "Inactive",
  cash: "Cash",
  transfer: "Bank transfer",
  edc: "External EDC",
  stripe_card: "Stripe card",
  stripe_promptpay: "PromptPay / Stripe",
};


/** Stable widget page identity; never derive it from a client-only tab transition. */
export function posWidgetPageKey(tab:string, queue:string|null):string {
  return tab === "settings" ? "pos-settings" : tab === "reports" ? "pos-reports" : tab === "history" && queue === "approval" ? "pos-approvals" : "pos-front";
}


const kitchenLabels: Record<string, [string, string]> = {
  draft: ["ยังไม่ส่งครัว", "Not sent"],
  queued: ["รอครัวรับงาน", "Kitchen pending"],
  preparing: ["กำลังทำ", "In progress"],
  ready: ["พร้อมเสิร์ฟ", "Ready to serve"],
  delivered: ["ส่งมอบแล้ว", "Delivered"],
  cancelled: ["ยกเลิกแล้ว", "Cancelled"],
};


function Tag({ value, kitchen = false }: { value: string; kitchen?: boolean }) {
  const language = useFrontLanguage();
  return (
    <Badge>
      {kitchen && kitchenLabels[value]
        ? kitchenLabels[value][language === "th" ? 0 : 1]
        : frontText(labels[value] ?? value, language)}
    </Badge>
  );
}


function Button({
  children,
  onClick,
  disabled,
  secondary = false,
  type = "button",
}: {
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  secondary?: boolean;
  type?: "button" | "submit";
}) {
  const language = useFrontLanguage();
  return (
    <UiButton
      appearance="standard"
      variant={secondary ? "secondary" : "primary"}
      type={type}
      clientManaged={type === "submit"}
      onClick={onClick}
      disabled={disabled}
      className={`${styles.button} ${secondary ? styles.secondary : ""}`}
    >
      {typeof children === "string" ? frontText(children, language) : children}
    </UiButton>
  );
}
const BackofficePosConsoleHistoryReversalsScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-history-reversals-screen").then(module => module.BackofficePosConsoleHistoryReversalsScreen));
const BackofficePosConsoleReadinessScreen = dynamic(() => import("@erpx/pos-ui/components/standard-pos-backoffice-readiness").then(module => module.StandardPosBackofficeReadinessScreen));
const BackofficePosConsoleSaleEmptyScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-sale-empty-screen").then(module => module.BackofficePosConsoleSaleEmptyScreen));
const BackofficePosConsoleSaleScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-sale-screen").then(module => module.BackofficePosConsoleSaleScreen));
const BackofficePosConsoleKitchenScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-kitchen-screen").then(module => module.BackofficePosConsoleKitchenScreen));
const BackofficePosConsoleHistoryScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-history-screen").then(module => module.BackofficePosConsoleHistoryScreen));
const BackofficePosConsoleShiftsScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-shifts-screen").then(module => module.BackofficePosConsoleShiftsScreen));
const BackofficePosConsoleReportsScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-reports-screen").then(module => module.BackofficePosConsoleReportsScreen));
const BackofficePosConsoleSettingsScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-settings-screen").then(module => module.BackofficePosConsoleSettingsScreen));
const BackofficePosConsoleSaleVoidScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-sale-void-screen").then(module => module.BackofficePosConsoleSaleVoidScreen));
const BackofficePosConsoleShiftReviewScreen = dynamic(() => import("@erpx/pos-ui/components/pos-backoffice-shift-review-screen").then(module => module.BackofficePosConsoleShiftReviewScreen));
function useBackofficePosConsoleState({
  initial,
  base,
  erpBase = base,
  initialTab,
  frontMode = false,
  commandScopeKey = base,
  frontHref,
  recordOnly = false,
  financeMode = false,
  initialRead,
}: {
  initial: PosWorkspace;
  base: string;
  erpBase?: string;
  initialTab?: string;
  frontMode?: boolean;
  commandScopeKey?: string;
  frontHref?: string;
  recordOnly?: boolean;
  financeMode?: boolean;
  initialRead?: PosInitialRead;
}) {
  const pathname = useProductPathname(), holdingSlug = useProductNavigationScope().holdingSlug;
  const {online, language, tr, searchParams, tab, setTab, data, loadedTab, registerId, setRegisterId, error, setError, notice, busy, search, setSearch, category, setCategory, product, setProduct, printing, setPrinting, kitchenStation, setKitchenStation, paymentMethod, setPaymentMethod, setSelected, pendingCommand, cursor, historyQuery, api, currency, money, saleMoney, refresh, send} = usePosController({initial, base, initialTab, frontMode, commandScopeKey, financeMode, initialRead, recordOnly});
  const widgetPageKey = posWidgetPageKey(tab, searchParams.get("queue"));
  const currentTabLoaded = loadedTab === tab;
  const can = (p: string) => Boolean(data.permissions[p]),
    sale = data.sale,
    register = data.registers.find((r) => r.id === registerId),
    shift = data.shifts.find((sh) => sh.register_id === registerId && sh.state === "open");
  // Settings/report reads deliberately omit operational shift rows. Only an
  // actual state for this selected register can establish readiness.
  const shiftReadinessKnown = currentTabLoaded && (data.shifts ?? []).some(
    row => row.register_id === registerId && ["open", "closed", "reviewed"].includes(s(row, "state")),
  );
  const dailyPosRoot = frontHref ?? canonicalUiHref(`${base}/pos`);
  const due = sale
    ? Math.max(
        0,
        n(sale, "total_minor") -
          data.payments
            .filter((p) => s(p, "state") === "succeeded")
            .reduce((a, p) => a + n(p, "amount_minor") - n(p, "refunded_minor"), 0),
      )
    : 0;
  const saleCommand = (op: string, extra: Record<string, unknown> = {}) =>
    sale ? send(op, { id: sale.id, expectedVersion: sale.version, ...extra }) : undefined;
  const pickSale = (row: Row) => {
    setSelected(s(row, "id"));
    setRegisterId(s(row, "register_id"));
    window.history.pushState(null,"",posReceiptHref(window.location.href,s(row,"id")));
    setPrinting(false);
  };
  const filtered = data.products.filter(
    (p) =>
      (!category || p.category === category) &&
      `${p.name} ${p.sku} ${p.barcode ?? ""}`.toLowerCase().includes(search.toLowerCase()),
  );
  const recovery = pendingCommand && (
    <div className={styles.alert} role="status">
      <p>{tr("คำสั่งเดิมยังไม่ทราบผล ตรวจด้วยหมายเลขเดิมก่อนทำรายการต่อ")}</p>
      <Button
        disabled={busy}
        onClick={() => void send(pendingCommand.op, pendingCommand.input, pendingCommand.select)}
      >
        ตรวจผลคำสั่งเดิม / Retry safely
      </Button>
    </div>
  );
  const receiptDrawer = searchParams.get("detailKind") === "pos_sale" && searchParams.get("detailId") ? <RecordDrawer title={data.sale ? s(data.sale,"number") : "Receipt"} fullHref={posReceiptHref(pathname+(searchParams.size?"?"+searchParams:""),searchParams.get("detailId")!,holdingSlug)}>
    {recovery}
    {error && <p role="alert">{error}<Button onClick={()=>void refresh().catch(()=>{})}>Retry</Button></p>}
    {data.sale && s(data.sale,"id") === searchParams.get("detailId") ? <PosRecordDetail key={s(data.sale,"id")} canEdit={can("pos.sell")} canVerifyTransfer={!frontMode && can("finance.approve")} online={online} data={data} api={api} erpBase={erpBase} busy={busy} send={send} registerId={registerId} setRegisterId={setRegisterId} pickSale={pickSale} openShifts={()=>setTab("shifts")}/> : <p role="status">Loading receipt…</p>}
  </RecordDrawer> : null;
  return {initial, base, erpBase, initialTab, frontMode, commandScopeKey, frontHref, recordOnly, financeMode, initialRead, online, language, tr, searchParams, tab, setTab, widgetPageKey, data, loadedTab, registerId, setRegisterId, error, setError, notice, busy, search, setSearch, category, setCategory, product, setProduct, printing, setPrinting, kitchenStation, setKitchenStation, paymentMethod, setPaymentMethod, setSelected, pendingCommand, cursor, historyQuery, api, currency, money, saleMoney, refresh, send, currentTabLoaded, can, sale, register, shift, shiftReadinessKnown, dailyPosRoot, due, saleCommand, pickSale, filtered, recovery, receiptDrawer};
}
export type BackofficePosConsoleContext = ReturnType<typeof useBackofficePosConsoleState>;
export function StandardBackofficePosConsole(props: {
  initial: PosWorkspace;
  base: string;
  erpBase?: string;
  initialTab?: string;
  frontMode?: boolean;
  commandScopeKey?: string;
  frontHref?: string;
  recordOnly?: boolean;
  financeMode?: boolean;
  initialRead?: PosInitialRead;
}) {
  const context = useBackofficePosConsoleState(props);
  const {erpBase, frontMode, recordOnly, financeMode, online, language, tr, tab, setTab, widgetPageKey, data, registerId, setRegisterId, error, setError, notice, busy, printing, api, refresh, send, currentTabLoaded, can, sale, pickSale, recovery, receiptDrawer} = context;

  if (recordOnly) return <div className="ui-stack">{recovery}{error && <p role="alert">{error}<Button onClick={()=>void refresh().catch(()=>{})}>Retry</Button></p>}{data.sale ? <PosRecordDetail key={s(data.sale,"id")} canEdit={can("pos.sell")} canVerifyTransfer={!frontMode && can("finance.approve")} online={online} data={data} api={api} erpBase={erpBase} busy={busy} send={send} registerId={registerId} setRegisterId={setRegisterId} pickSale={pickSale} openShifts={()=>setTab("shifts")}/> : <p role="alert">Receipt unavailable in this work scope.</p>}</div>;
  return (
    <FrontLocalizedTree>
      {receiptDrawer}
      <div className={styles.workspace} data-source="live">
        {receiptDrawer ? null : recovery}
        {financeMode ? <header className={styles.header}>
          <div><h2>Restaurant accounting</h2><p className={styles.muted}>Review posting accounts, bank evidence and daily accounting</p></div>
          <div className={styles.actions}><Tag value={data.settings?.enabled ? "ready" : "unconfigured"} /><Button secondary onClick={() => void refresh().catch((e) => setError(e.message))}>Refresh</Button></div>
        </header> : <PageHeader appearance="standard" eyebrow="ERPX" title={tr("Point of sale")} description={tr("Products, accounting and payments connected in one place")} action={<div className={styles.actions}>
          <Tag value={data.settings?.enabled ? "ready" : "unconfigured"} /><Button secondary onClick={() => void refresh().catch((e) => setError(e.message))}>Refresh</Button>
        </div>}/> }
        <StandardPosBackofficeNavigation
          label={tr("Point of sale")}
          current={tab}
          items={posMenu(language).filter(item => !financeMode || ["reports","settings"].includes(item.id)).filter(
            (item) =>
              (
                ({
                  sale: can("pos.sell"),
                  kitchen: (can("pos.kitchen") || can("pos.sell")) && (data.purchases?.["pos.kitchen"].history ?? true),
                  shifts: can("pos.sell") || can("pos.approve"),
                  history: can("pos.read"),
                  reports: can("pos.reports"),
                  settings: can("pos.configure") || can("pos.payments.configure") || can("pos.accounting.prepare") || can("pos.accounting.approve"),
                }) as Record<string, boolean>
              )[item.id],
          )}
          onSelect={setTab}
        />
        {!financeMode && can("pos.approve") && tab === "history" && <BackofficePosConsoleHistoryReversalsScreen context={context}/>}
        <WidgetGrid pageKey={widgetPageKey}>
          <PosPackageNotice data={data} />
          {error && (
            <div className={`${styles.alert} ${styles.error}`} role="alert">
              {tr(error)}
            </div>
          )}
          {notice && (
            <div
              className={`${styles.alert} ${styles.success} ${styles.successNotice}`}
              role="status"
              aria-live="polite"
            >
              {tr(notice)}
            </div>
          )}
          {!currentTabLoaded ? (
            <Card appearance="standard" className={styles.panel} role={error ? "alert" : "status"} aria-busy={!error}>
              <p className={styles.empty}>
                {error ? (language === "th" ? "โหลดข้อมูลไม่สำเร็จ กรุณากดรีเฟรชเพื่อลองใหม่" : "Could not load POS. Choose Refresh to try again.") : (language === "th" ? "กำลังโหลดข้อมูลจุดขาย…" : "Loading the point of sale…")}
              </p>
            </Card>
          ) : (
            <>
              {!data.settings && (
                <div className={styles.alert}>
                  {tr("Configure the account and register before opening a cash session")}{" "}
                  {can("pos.configure") && (
                    <Button secondary onClick={() => setTab("settings")}>
                      POS settings
                    </Button>
                  )}
                </div>
              )}
              {(tab === "settings" || tab === "sale") && <BackofficePosConsoleReadinessScreen context={context}/>}
              {tab === "sale" &&
                currentTabLoaded &&
                data.settings?.enabled &&
                !data.products.length && <BackofficePosConsoleSaleEmptyScreen context={context}/>}
              {tab === "sale" && <BackofficePosConsoleSaleScreen context={context}/>}
              {tab === "kitchen" && <BackofficePosConsoleKitchenScreen context={context}/>}
              {tab === "history" && <BackofficePosConsoleHistoryScreen context={context}/>}
              {tab === "shifts" && <BackofficePosConsoleShiftsScreen context={context}/>}
              {tab === "reports" && <BackofficePosConsoleReportsScreen context={context}/>}
              {tab === "settings" && <BackofficePosConsoleSettingsScreen context={context}/>}
              {data.jobs.some((j) => j.state === "exception") && (
                <Card appearance="standard" role="alert" className={styles.panel}>
                  <h2>Items requiring review</h2>
                  {data.jobs
                    .filter((j) => j.state === "exception")
                    .map((j) => (
                      <div className={styles.row} key={s(j, "id")}>
                        <div>
                          <strong>{s(j, "kind")}</strong>
                          <span>{s(j, "last_error")}</span>
                          {j.last_error === "POS_PROVIDER_REFUND_EMAIL_RESTRICTED" && (
                            <p>
                              Stripe cannot send PromptPay refund instructions. Verify the merchant
                              email or complete the account application in Stripe, then retry the
                              original refund.
                            </p>
                          )}
                        </div>
                        {(s(j,"kind")==="refund" ? can("pos.approve") || can("finance.approve") : can("finance.approve")) && (
                          <StandardPosExceptionEditor busy={busy} pending={!!context.pendingCommand} recovery={recovery} error={error} language={language}>
                          <form
                            className={styles.form}
                            onSubmit={(e) => {
                              const f = fields(e),
                                provider = text(f, "provider"),
                                email = text(f, "instructionsEmail");
                              if (provider && email) {
                                setError(
                                  "Attach the existing Stripe refund or correct its instruction email separately.",
                                );
                                return;
                              }
                              void send(
                                provider ? "exception.attach_provider" : "exception.retry",
                                {
                                  id: j.id,
                                  accountingDate: text(f, "date"),
                                  reason: text(f, "reason"),
                                  ...(provider ? { providerId: provider } : {}),
                                  ...(email
                                    ? {
                                        refundInstructionsEmail: email,
                                        expectedRefundVersion: n(j, "refund_version"),
                                      }
                                    : {}),
                                },
                              );
                            }}
                          >
                            <Field appearance="standard">
                              Accounting date
                              <TextInput appearance="standard" name="date" type="date" required />
                            </Field>
                            {["refund", "checkout"].includes(s(j, "kind")) && (
                              <Field appearance="standard">
                                Detected Stripe ID (if any)
                                <TextInput appearance="standard" name="provider" placeholder="re_… / pyr_… / cs_…" />
                              </Field>
                            )}
                            {j.kind === "refund" &&
                              j.last_error === "POS_PROVIDER_REFUND_EMAIL_RESTRICTED" &&
                              can("finance.approve") && (
                                <Field appearance="standard">
                                  Refund instructions email (optional)
                                  <TextInput appearance="standard"
                                    name="instructionsEmail"
                                    type="email"
                                    maxLength={254}
                                    autoComplete="off"
                                  />
                                  <small>
                                    Use an email supplied by the customer and permitted by Stripe.
                                    Leave blank to retry the original recipient. CRM and receipt
                                    details stay unchanged.
                                  </small>
                                </Field>
                              )}
                            <Field appearance="standard">
                              Correction reason
                              <TextInput appearance="standard" name="reason" minLength={3} required />
                            </Field>
                            <Button type="submit" disabled={busy || !online}>
                              Retry with the same item
                            </Button>
                          </form>
                          </StandardPosExceptionEditor>
                        )}
                      </div>
                    ))}
                </Card>
              )}
              {printing && <PosReceipt receipt={data.receipt} />}
              {tab === "sale" &&
                sale &&
                ["open", "held"].includes(s(sale, "state")) &&
                can("pos.sell") && <BackofficePosConsoleSaleVoidScreen context={{...context, sale}}/>}
              {tab === "shifts" &&
                can("pos.approve") &&
                <BackofficePosConsoleShiftReviewScreen context={context}/>}
            </>
          )}
        </WidgetGrid>
      </div>
    </FrontLocalizedTree>
  );
}


/** The original exception fields and submit callback stay mounted while their
 * exact native result is unresolved. Closing an idle editor submits nothing. */
export function StandardPosExceptionEditor({busy,pending,recovery,error,language,children}:{busy:boolean;pending:boolean;recovery:ReactNode;error:string;language:"th"|"en";children:ReactNode}) {
  const th=language==="th";
  return <FormDisclosure appearance="standard" drawerTitle={th?"ตรวจรายการที่ต้องแก้ไข":"Review the existing item"} dismissDisabled={busy||pending} retainFormContents={busy||pending} error={error} confirmationTitle={th?"ยังไม่ได้ส่งการแก้ไข":"Unsaved changes"} confirmationDescription={th?"การปิดหน้าต่างไม่ส่งคำสั่งและไม่ล้างข้อมูลที่กรอก":"Closing this editor does not submit or clear its fields."} discardLabel={th?"ปิดโดยไม่ส่ง":"Close without submitting"} keepEditingLabel={th?"แก้ไขต่อ":"Keep editing"}>
    <summary aria-disabled={busy||pending} onClick={event=>{if(busy||pending)event.preventDefault();}}>{th?"ตรวจรายการเดิม":"Review the existing item"}</summary>
    {recovery}{children}
  </FormDisclosure>;
}
