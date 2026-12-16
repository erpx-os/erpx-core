import { FrontSignInHandoff } from "@erpx/platform-front/components/front-sign-in-handoff";
import { productHostForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { cookies, headers } from "next/headers";
import { notFound, redirect } from "next/navigation";
import { StandardFrontAppShell as FrontAppShell, StandardFrontLocationPicker as FrontLocationPicker } from "@erpx/platform-front/components/standard-front-app-shell";
import { PmsVisualPrototype } from "@erpx/pms-ui/components/visual-prototype";
import { StandardPmsFrontWorkspace } from "@erpx/pms-ui/components/standard-pms-front-workspace";
import { StandardPmsNavigation } from "@erpx/pms-ui/components/standard-pms-navigation";
import { StandardPmsToday } from "@erpx/pms-ui/components/standard-pms-today";
import { pmsHome } from "@erpx/pms-server/public/pms/home";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { WorkContextBoundary } from "@erpx/platform-workplace/components/work-context-boundary";
import { workspaceBase } from "@erpx/work-projection-ui/lib/workspace";
import { publicScope, requireWorkContext, currentSession } from "@erpx/identity-access-server/public/authorization";
import { frontCompanyApp, frontCompanyBrand, frontCookieName, frontRouteForLocation, frontScopeFromLocation, ensureFrontRoleSnapshot, frontPmsSections, type FrontAppKind } from "@erpx/work-projection-server/public/front-app";
import { pmsListSelection } from "@erpx/pms-server/public/rules/pms-read-selection";
import { pmsWorkspace } from "../../../../../../../../../modules/pms/server/src/public/pms";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { pageError } from "@erpx/work-projection-server/public/page-error";
import { nativePmsAvailable, nativePmsFailure, nativePmsFrontDeskFromSearch, nativePmsRoomBoardFromSearch } from "../../../../../../lib/native-pms";
import { pmsCrossLinks } from "@erpx/pms-server/public/rules/pms-cross-links";
import { companyFeatureCatalogue } from "@erpx/pms-server/public/hospitality-rollout";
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
        const title = entry.shortName + (" PMS");
        return {
            title,
            applicationName: title,
            description: entry.companyName + (" property management"),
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
export default async function StandardPmsDailyEntry({ params, searchParams, }: {
    params: Promise<{
        holdingSlug: string;
        companySlug: string;
        app: string;
        path?: string[];
    }>;
    searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
    const { holdingSlug, companySlug, app: rawApp, path = [] } = await params;
    if (rawApp !== "pms")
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
    const language = await preferredAccountLanguage(cookieStore.get("erpx_front_language_" + session.user.id)?.value === "en" ? "en" : cookieStore.get("erpx_front_language_" + session.user.id)?.value === "th" ? "th" : "en");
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
    ;
    ;
    if (modulePath.length === 5 && modulePath[1] === 'records' && ['pms_record', 'pms_entry', 'pms_hotel_sources', 'pms_hotel_record'].includes(modulePath[2]) && modulePath[4] === 'overview') {
        query.detailKind = modulePath[2];
        query.detailId = modulePath[3];
        if (modulePath[2] === 'pms_record')
            query.record = modulePath[3];
        modulePath = [modulePath[0]];
    }
    const explicitSection = modulePath[0] === "today" ? "dashboard" : modulePath[0] ?? "dashboard";
    if ((modulePath.length > 1 || !frontPmsSections.has(explicitSection)))
        notFound();
    ;
    ;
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
        const destination = (standalone ? frontVisibleLocation(holdingSlug, companySlug, selectedLocation) : frontRouteForLocation(base, app, selectedLocation)) + ("today") + queryString(query);
        redirect(destination);
    }
    const localPath = selectedLocation;
    const frontHref = standalone ? frontVisibleLocation(holdingSlug, companySlug, selectedLocation) : frontRouteForLocation(base, app, selectedLocation);
    const workspace = new URL(workspaceBase(publicScope(actor)), applicationOrigin(app) ?? "http://localhost:3100").toString();
    let content;
    if (process.env.NODE_ENV !== "production" && (query.prototype === "1" || query.variant === "A" || query.variant === "B" || query.variant === "C")) {
        if (!hasPermission(actor, "pms.read"))
            notFound();
        const prototypePermissions = ["pms.read", "pms.frontdesk", "pms.reservations", "pms.cashier", "pms.reports"].filter(permission => hasPermission(actor, permission));
        content = <PmsVisualPrototype initialSection={explicitSection} permissions={prototypePermissions} language={language}/>;
    }
    else if (explicitSection === "dashboard" && !query.property) {
        const data = await pmsHome(actor);
        content = <>
      <StandardPmsNavigation href={frontHref} section="dashboard" permissions={["pms.read", "pms.reservations", "pms.frontdesk", "pms.housekeeping", "pms.inspect", "pms.maintenance", "pms.cashier", "pms.audit"].filter(permission => hasPermission(actor, permission))}/>
      <StandardPmsToday initial={data} api={`/api/v1/front/${encodeURIComponent(holdingSlug)}/${encodeURIComponent(companySlug)}/pms/home`} frontHref={frontHref} erpBase={workspace.replace(/\/$/, "")} branchId={actor.branchId}/>
    </>;
    }
    else {
        const section = explicitSection;
        let data;
        try {
            if (section === "rooms" || section === "housekeeping") {
                if (!nativePmsAvailable())
                    throw new ApiError(503, "NATIVE_PMS_UNAVAILABLE", "The native Hotel board is unavailable.");
                data = await nativePmsRoomBoardFromSearch(actor, holdingSlug, section, query);
                if (!data)
                    throw new ApiError(503, "NATIVE_PMS_UNAVAILABLE", "The native Hotel board is unavailable.");
            }
            else if (section === "front-desk") {
                if (!nativePmsAvailable())
                    throw new ApiError(503, "NATIVE_PMS_UNAVAILABLE", "The native Hotel front desk is unavailable.");
                data = await nativePmsFrontDeskFromSearch(actor, holdingSlug, query);
                if (!data)
                    throw new ApiError(503, "NATIVE_PMS_UNAVAILABLE", "The native Hotel front desk is unavailable.");
            }
            else {
                data = await pmsWorkspace(actor, typeof query.property === "string" ? query.property : undefined, section === "night-audit", true, section === "dashboard" ? { view: "dashboard" } : pmsListSelection(section, Object.fromEntries(Object.entries(query).filter((item): item is [
                    string,
                    string
                ] => typeof item[1] === 'string'))));
            }
        }
        catch (error) {
            const failure = nativePmsFailure(error);
            return pageError(failure ? new ApiError(failure.status, failure.code, failure.message) : error, holdingSlug);
        }
        const sectionPermissions: Record<string, Array<(typeof data.permissions)[number]>> = {
            dashboard: ["pms.read"],
            reservations: ["pms.reservations"],
            "front-desk": ["pms.frontdesk"],
            rooms: ["pms.housekeeping", "pms.maintenance"],
            housekeeping: ["pms.housekeeping", "pms.inspect"],
            "guest-accounts": ["pms.cashier"],
            cashier: ["pms.cashier"],
            "night-audit": ["pms.audit"],
        };
        if (!sectionPermissions[section]?.some((permission) => data.permissions.includes(permission)))
            notFound();
        const enabled = process.env.NODE_ENV === "production"
            ? new Set((await companyFeatureCatalogue(actor)).filter((item) => ["Available", "Pilot", "Setup required"].includes(item.state)).map((item) => item.id))
            : null;
        content = <>
      <StandardPmsNavigation href={frontHref} section={section} permissions={data.permissions} propertyId={data.snapshot?.property.id}/>
      <StandardPmsFrontWorkspace key={`${actor.companyId}:${actor.branchId}:${actor.assignmentId}`} initial={data} base={base} erpBase={workspace} section={section} frontHref={frontHref} selectedRecord={query.detailKind === "pms_record" && typeof query.detailId === "string" ? query.detailId : typeof query.record === "string" ? query.record : undefined} initialQueue={query.queue === "arrivals" || query.queue === "departures" ? query.queue : undefined} selectedGuestAccount={typeof query.guestAccount === "string" ? query.guestAccount : undefined} crossLinks={pmsCrossLinks(actor, enabled ?? undefined)} frontMode/>
    </>;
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
