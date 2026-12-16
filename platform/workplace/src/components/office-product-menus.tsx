import "server-only";
import { holdingRoutingEnabled } from "@erpx/platform-contracts/holding-hosts";
import { productAccessLabel } from "@erpx/work-projection-ui/lib/product-access-label";
import { buildAppsCompanies } from "@erpx/work-projection-ui/lib/apps-launcher";
import { adminLaunchChoices } from "@erpx/work-projection-server/public/admin-launcher";
import { productLaunchChoices } from "@erpx/work-projection-server/public/product-launcher";
import { product, type ProductId } from "@erpx/commercial-server/public/product-registry";
import { providerEntryOverview } from "@erpx/identity-access-server/public/provider-entry";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { configuredProductHandoff } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { AppsLauncher } from "@erpx/platform-workplace/components/apps-launcher";
import Link from "@erpx/platform-workplace/components/workspace-link";
import styles from "@erpx/platform-workplace/components/shell.module.css";

export async function OfficeProductMenus({ productId, accountId, companyId, scopeBase, workspaceLabel, language, productLabel }: {
  productId: ProductId | "admin"; accountId: string; companyId: string; scopeBase: string; workspaceLabel: string; language: "en" | "th"; productLabel?: string;
}) {
  const routed = holdingRoutingEnabled(process.env);
  const holdingSlug = scopeBase.split("/")[2];
  const activeHolding = routed ? holdingSlug : undefined;
  const discovery = await Promise.all([
    productLaunchChoices(undefined, activeHolding), adminLaunchChoices(activeHolding), providerEntryOverview(),
  ]).catch((error: unknown) => {
    if (!(error instanceof ApiError) || error.status !== 503) throw error;
    console.warn("office_product_menus_unavailable", { code: error.code });
    return null;
  });
  const th = language === "th";
  if (!discovery) {
    const href = configuredProductHandoff("apps", "/?launcher=open");
    const label = th ? "เปิดแอปและพื้นที่ทำงาน" : "Open apps and workspaces";
    return href ? <Link className={styles.sourceWorkspace} href={href} aria-label={label}>{workspaceLabel} · Apps</Link>
      : <span className={styles.workspaceMenuFallback}>{workspaceLabel}</span>;
  }
  const [choices, adminChoices, provider] = discovery;
  const companies = buildAppsCompanies(choices.map(choice => ({
    ...choice, label: choice.productId === "apps" ? th ? "ฟีด" : "Feed" : product(choice.productId)!.label[language],
    accessLabel: productAccessLabel(choice, language),
  })), adminChoices);
  return <AppsLauncher key={accountId} accountId={accountId} language={language}
    currentCompanyId={JSON.stringify([holdingSlug, companyId])} currentWorkspaceId={scopeBase} currentProductId={productId}
    productLabel={productLabel ?? (productId === "apps" ? th ? "แอป" : "Apps" : productId === "admin" ? th ? "ดูแลบริษัท" : "Administration" : product(productId)!.label[language])}
    workspaceLabel={workspaceLabel}
    companies={routed ? companies.filter(company => company.holdingSlug === holdingSlug) : companies}
    provider={provider ? { href: configuredProductHandoff("admin", "/provider")!, role: provider.role } : null} />;
}
