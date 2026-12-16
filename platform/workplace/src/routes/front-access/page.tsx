import { cookies, headers } from "next/headers";
import { redirect } from "next/navigation";
import { frontAppForHost, frontVisiblePath } from "@erpx/platform-shared-ui/lib/front-host";
import { currentSession } from "@erpx/identity-access-server/public/authorization";
import { frontCompanyApp } from "@erpx/work-projection-server/public/front-app";
import { frontCompanyChoices, frontCompanyItems } from "@erpx/work-projection-server/public/front-quick-access";
import { readNativeQuickAccessPreferenceForRequest } from "@erpx/identity-access-server/public/native-quick-access";
import { StandardFrontCompanyPicker } from "@erpx/platform-front/components/standard-front-access";
import { appsEntryUrl } from "@erpx/platform-runtime-ui/lib/application-origins";
import { workspaceChoices } from "@erpx/organization-server/public/workspace-choices";

export const dynamic = "force-dynamic";

export default async function FrontStart({ searchParams }: { searchParams: Promise<{ choose?: string }> }) {
  const app = frontAppForHost((await headers()).get("host"));
  if (!app) redirect("/login");
  try { await currentSession(); } catch (error) {
    if (error instanceof Error && error.message === "UNAUTHENTICATED") redirect("/login");
    throw error;
  }
  const chooseCompany = (await searchParams).choose === "1";
  const remembered = (await cookies()).get("erpx_front_device_target")?.value;
  if (remembered && !chooseCompany) {
    const parts = remembered.split("/").filter(Boolean);
    if (parts.length >= 3) {
      const entry = await frontCompanyApp(parts[0], parts[1], app).catch(() => null);
      if (entry && entry.locations.some((location) => remembered.includes("/" + location.path + "/"))) redirect(remembered);
    }
  }
  const companies = await frontCompanyChoices(app);
  if (companies.length === 1) redirect(frontVisiblePath(companies[0].holding, companies[0].slug));
  const items = frontCompanyItems(companies);
  const preference = await readNativeQuickAccessPreferenceForRequest("front-picker", app, items.map((item) => item.id));
  const erpHref = (await workspaceChoices()).length ? appsEntryUrl() : null;
  return <StandardFrontCompanyPicker app={app} companies={companies} items={items} preference={preference} erpHref={erpHref} />;
}
