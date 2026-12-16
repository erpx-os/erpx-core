import { FrontSignInHandoff } from "@erpx/platform-front/components/front-sign-in-handoff";
import { productHostForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { posMovementSaleForPresentation } from "@erpx/pos-server/public/movement-presentation-query";
import { cookies, headers } from "next/headers";
import { notFound, redirect } from "next/navigation";
import { StandardFrontAppShell as FrontAppShell, StandardFrontLocationPicker as FrontLocationPicker } from "@erpx/platform-front/components/standard-front-app-shell";
import { StandardFrontPosConsole } from "@erpx/pos-ui/components/standard-pos-front-console";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { WorkContextBoundary } from "@erpx/platform-workplace/components/work-context-boundary";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { publicScope, requireWorkContext, currentSession } from "@erpx/identity-access-server/public/authorization";
import { frontCompanyApp, frontCompanyBrand, frontCookieName, frontRouteForLocation, frontScopeFromLocation, ensureFrontRoleSnapshot, type FrontAppKind } from "@erpx/work-projection-server/public/front-app";
import { nativePosFrontWorkspace } from "@erpx/pos-ui/public/native-pos-workspace";
import type { Metadata } from "next";
import { frontAppForHost, frontVisibleLocation, frontVisiblePath } from "@erpx/platform-shared-ui/lib/front-host";
import { frontActionItems } from "@erpx/work-projection-server/public/front-quick-access";
import { readNativeQuickAccessPreferenceForRequest } from "@erpx/identity-access-server/public/native-quick-access";
import {moneyContext} from '@erpx/finance-server/public/company-money';
import { appsEntryUrl, applicationOrigin } from "@erpx/platform-runtime-ui/lib/application-origins";
import { preferredAccountAppearance, preferredAccountLanguage } from "@erpx/identity-access-server/public/account-preference-snapshot";
export const dynamic = "force-dynamic";
export async function generateMetadata({ params, }: {
    params: Promise<{
        holdingSlug: string;
        companySlug: string;
        app: string;
    }>;
}): Promise<Metadata> {
    const { holdingSlug, companySlug, app: rawApp } = await params;
    if (rawApp !== "pos" && rawApp !== "pms")
        return {};
    const app = rawApp as FrontAppKind;
    const standalone = frontAppForHost((await headers()).get("host")) === app;
    const appBase = "/front/" + encodeURIComponent(holdingSlug) + "/" + encodeURIComponent(companySlug) + "/" + app + "/";
    try {
        const entry = await frontCompanyBrand(holdingSlug, companySlug);
        if (!entry)
            return {};
        const title = entry.shortName + (" POS");
        return {
            title,
            applicationName: title,
            description: entry.companyName + (" point of sale"),
            manifest: standalone ? "/manifest.webmanifest" : appBase + "manifest.webmanifest",
            icons: {
                icon: [
                    { url: standalone ? "/icon/192" : appBase + "icon/192", sizes: "192x192", type: "image/png" },
                    { url: standalone ? "/icon/512" : appBase + "icon/512", sizes: "512x512", type: "image/png" },
                ],
                apple: standalone ? "/icon/192" : appBase + "apple-icon.png",
            },
        };
    }
    catch (error) {
        throw error;
    }
}
function locationSegmentCount(parts: string[]) {
    if (parts[0] === "holding")
        return 1;
    if (parts[0] === "branches" && parts[1] && parts[2] === "departments" && parts[3])
        return 4;
    if ((parts[0] === "branches" || parts[0] === "departments") && parts[1])
        return 2;
    return 0;
}
function queryString(values: Record<string, string | string[] | undefined>) {
    const query = new URLSearchParams();
    for (const [key, value] of Object.entries(values)) {
        if (typeof value === "string")
            query.set(key, value);
        else if (Array.isArray(value))
            for (const item of value)
                query.append(key, item);
    }
    const text = query.toString();
    return text ? "?" + text : "";
}
export default async function StandardPosEntry({ params, searchParams, }: {
    params: Promise<{
        holdingSlug: string;
        companySlug: string;
        app: string;
        path?: string[];
    }>;
    searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
    const { holdingSlug, companySlug, app: rawApp, path = [] } = await params;
    if (rawApp !== "pos")
        notFound();
    const app = rawApp as FrontAppKind;
    const standalone = frontAppForHost((await headers()).get("host")) === app;
    const query = await searchParams;
    let session;
    try {
        session = (await currentSession()).session;
    }
    catch (error) {
        if (error instanceof Error && error.message === "UNAUTHENTICATED") {
            const next = (standalone ? frontVisiblePath(holdingSlug, companySlug, path) : "/front/" + encodeURIComponent(holdingSlug) + "/" + encodeURIComponent(companySlug) + "/" + app + "/" + path.map((segment) => encodeURIComponent(segment)).join("/")) + queryString(query);
            if (productHostForHost((await headers()).get("host")) === app) return <FrontSignInHandoff next={next} />;
            redirect("/login?next=" + encodeURIComponent(next));
        }
        throw error;
    }
    const entry = await frontCompanyApp(holdingSlug, companySlug, app);
    if (!entry)
        notFound();
    const erpPickerHref = entry.locations.length ? appsEntryUrl() : undefined;
    const cookieStore = await cookies();
    const language = await preferredAccountLanguage(cookieStore.get("erpx_front_language_" + session.user.id)?.value === "en" ? "en" : "th");
    const cookieName = frontCookieName(app, entry);
    let remembered = cookieStore.get(cookieName)?.value ?? "";
    try {
        remembered = decodeURIComponent(remembered);
    }
    catch {
        remembered = "";
    }
    const locationCount = locationSegmentCount(path);
    const explicitLocation = locationCount ? path.slice(0, locationCount).join("/") : null;
    let modulePath = locationCount ? path.slice(locationCount) : [...path];
    if (modulePath.length === 1 && modulePath[0] === "pos")
        modulePath = [];
    if (modulePath.length === 4 && modulePath[1] === 'receipts' && modulePath[3] === 'overview') {
        query.sale = modulePath[2];
        query.detailKind = 'pos_sale';
        query.detailId = modulePath[2];
        modulePath = [modulePath[0]];
    }
    ;
    const notificationSettings = modulePath.length === 1 && modulePath[0] === "notifications";
    ;
    if (modulePath.length && !notificationSettings && (modulePath.length !== 1 || !["sale", "kitchen", "shifts", "history"].includes(modulePath[0])))
        notFound();
    query.tab = modulePath[0];
    let selectedLocation = explicitLocation;
    const forceLocationPicker = query.locations === "1";
    if (!selectedLocation && !forceLocationPicker && remembered && entry.locations.some((item) => item.path === remembered))
        selectedLocation = remembered;
    const base = "/front/" + encodeURIComponent(holdingSlug) + "/" + encodeURIComponent(companySlug);
    const frontBase = standalone ? frontVisiblePath(holdingSlug, companySlug) : base;
    if (!selectedLocation || !entry.locations.some((item) => item.path === selectedLocation)) {
        const notice = remembered && !entry.locations.some((item) => item.path === remembered)
            ? (language === "th" ? "สถานที่ล่าสุดไม่มีสิทธิ์ใช้งานแล้ว กรุณาเลือกสาขาใหม่" : "Your last location is no longer available. Choose another location.")
            : undefined;
        return <FrontAppShell holdingSlug={holdingSlug} companySlug={companySlug} companyId={entry.companyId} companyName={entry.companyName} shortName={entry.shortName} accentColor={entry.accentColor} logoAttachmentId={entry.logoPublicationId ?? entry.logoAttachmentId} app={app} standalone={standalone} erpHref={erpPickerHref} userId={entry.userId} initialLanguage={language} initialTheme={await preferredAccountAppearance(cookieStore.get("erpx_appearance")?.value)}>
      <FrontLocationPicker base={frontBase} app={app} standalone={standalone} companyId={entry.companyId} userId={entry.userId} locations={entry.locations} notice={notice}/>
    </FrontAppShell>;
    }
    let scope;
    try {
        scope = await frontScopeFromLocation(holdingSlug, entry.companyId, selectedLocation);
    }
    catch {
        notFound();
    }
    const frontRoles = await ensureFrontRoleSnapshot(holdingSlug, entry.companyId, app, selectedLocation);
    let actor;
    try {
        actor = await requireWorkContext(scope);
    }
    catch {
        const notice = language === "th" ? "สิทธิ์ของคุณเปลี่ยนไปแล้ว กรุณาเลือกสถานที่ที่เปิดใช้งานได้" : "Your access changed. Choose a location that is still available.";
        return <FrontAppShell holdingSlug={holdingSlug} companySlug={companySlug} companyId={entry.companyId} companyName={entry.companyName} shortName={entry.shortName} accentColor={entry.accentColor} logoAttachmentId={entry.logoPublicationId ?? entry.logoAttachmentId} app={app} standalone={standalone} erpHref={erpPickerHref} userId={entry.userId} initialLanguage={language} initialTheme={await preferredAccountAppearance(cookieStore.get("erpx_appearance")?.value)}>
      <FrontLocationPicker base={frontBase} app={app} standalone={standalone} companyId={entry.companyId} userId={entry.userId} locations={entry.locations} notice={notice}/>
    </FrontAppShell>;
    }
    if (!locationCount && path.length === 0 && !forceLocationPicker) {
        const destination = (standalone ? frontVisibleLocation(holdingSlug, companySlug, selectedLocation) : frontRouteForLocation(base, app, selectedLocation)) + ("sale") + queryString(query);
        redirect(destination);
    }
    const localPath = selectedLocation;
    const frontHref = standalone ? frontVisibleLocation(holdingSlug, companySlug, selectedLocation) : frontRouteForLocation(base, app, selectedLocation);
    const workspace = new URL(workspaceBase(publicScope(actor)), applicationOrigin(app) ?? "http://localhost:3100").toString();
    let content;
    {
        const movement = typeof query.movement === "string"
            ? await posMovementSaleForPresentation(actor, query.movement)
            : null;
        const dailyTabs = [["sale", "pos.sell"], ["kitchen", "pos.kitchen"], ["shifts", "pos.sell"], ["history", "pos.read"]].filter(([tab, permission]) => hasPermission(actor, permission) || (tab === "kitchen" && hasPermission(actor, "pos.sell")) || (tab === "shifts" && hasPermission(actor, "pos.approve"))).map(([tab]) => tab);
        if (modulePath.length && !dailyTabs.includes(String(query.tab)))
            notFound();
        const posTab = typeof query.tab === "string" && dailyTabs.includes(query.tab) ? query.tab : dailyTabs[0] ?? "history";
        const readQuery = new URLSearchParams({tab:posTab,q:typeof query.q === "string" ? query.q : ""});
        const selectedSale=typeof query.sale === "string" ? query.sale : movement ? String(movement.sale_id) : undefined;
        if(selectedSale)readQuery.set("sale",selectedSale);
        if(typeof query.cursor === "string" && query.cursor)readQuery.set("cursor",query.cursor);
        const data = await nativePosFrontWorkspace(actor,await headers(),readQuery);
        content = <StandardFrontPosConsole key={`${actor.companyId}:${actor.branchId}:${actor.assignmentId}`} initial={data} base={base} erpBase={workspace} initialTab={posTab} initialRead={{ sale: typeof query.sale === "string" ? query.sale : movement ? String(movement.sale_id) : undefined, q: typeof query.q === "string" ? query.q : "", tab: posTab, cursor: typeof query.cursor === "string" ? query.cursor : undefined }} frontMode frontHref={frontHref} commandScopeKey={localPath}/>;
    }
    const quickAccessItems = frontActionItems(app, actor, frontHref);
    const quickAccessPreference = await readNativeQuickAccessPreferenceForRequest("front-" + app, entry.companyId, quickAccessItems.map(item => item.id));
    const money = { ...await moneyContext(actor), canConfirmRate: false };
    return <FrontAppShell holdingSlug={holdingSlug} companySlug={companySlug} companyId={entry.companyId} companyName={entry.companyName} shortName={entry.shortName} accentColor={entry.accentColor} logoAttachmentId={entry.logoPublicationId ?? entry.logoAttachmentId} app={app} standalone={standalone} erpHref={workspace} frontLocation={localPath} locationName={actor.scope.kind === "branch" ? actor.scope.branchName : actor.scope.kind === "department" ? actor.scope.departmentName : entry.companyName} userId={entry.userId} initialLanguage={language} initialTheme={await preferredAccountAppearance(cookieStore.get("erpx_appearance")?.value)} money={money} moneyApiBase={`/api/v1/front/${encodeURIComponent(holdingSlug)}/${encodeURIComponent(companySlug)}/${app}`} quickAccess={{
            items: quickAccessItems,
            preference: quickAccessPreference,
            defaultIds: quickAccessItems.slice(0, 6).map((item) => item.id),
            endpoint: "/api/v1/front/" + encodeURIComponent(holdingSlug) + "/" + encodeURIComponent(companySlug) + "/" + app + "/quick-access",
        }} workRole={{
            endpoint: "/api/v1/front/" + encodeURIComponent(holdingSlug) + "/" + encodeURIComponent(companySlug) + "/" + app + "/roles",
            assignmentId: actor.assignmentId,
            revision: actor.authority!.revision,
            options: frontRoles.options.map(option => ({ id: option.id, label: option.label ?? option.role.replaceAll("_", " ") })),
        }}>
    <WorkContextBoundary base={workspace} userId={actor.userId} companyId={actor.companyId} assignmentId={actor.assignmentId} revision={actor.authority!.revision} assignmentVersion={actor.authority!.assignmentVersion} frontApp={app} frontLocation={selectedLocation} frontRoleEndpoint={"/api/v1/front/" + encodeURIComponent(holdingSlug) + "/" + encodeURIComponent(companySlug) + "/" + app} initialCurrent={{version:2,base:workspace,userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId,revision:actor.authority!.revision,assignmentVersion:actor.authority!.assignmentVersion,checkedAt:frontRoles.checkedAt,frontApp:app,frontLocation:selectedLocation,frontRoleEndpoint:"/api/v1/front/" + encodeURIComponent(holdingSlug) + "/" + encodeURIComponent(companySlug) + "/" + app}}>
      {content}
    </WorkContextBoundary>
  </FrontAppShell>;
}
