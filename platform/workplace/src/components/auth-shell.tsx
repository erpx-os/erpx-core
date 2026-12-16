import type { ReactNode } from "react";
import { ArrowUpRight } from "lucide-react";
import { cookies } from "next/headers";
import { AppearanceSwitcher } from "@erpx/brand-ui/components/appearance-switcher";
import { marketingOrigin } from "@erpx/platform-runtime-ui/lib/erpx-hosts";
import { preferredAccountAppearance } from "@erpx/identity-access-server/public/account-preference-snapshot";
import { ProductBrand } from "@erpx/brand-ui/components/product-brand";
import styles from "@erpx/platform-workplace/components/login.module.css";

export async function AuthShell({ eyebrow, title, description, children }: { eyebrow: string; title: string; description: string; children: ReactNode }) {
  const site = marketingOrigin()?.toString();
  const theme = await preferredAccountAppearance((await cookies()).get("erpx_appearance")?.value);
  return <main className={styles.page}>
    <section className={styles.panel} aria-labelledby="auth-title">
      <div className={styles.formPanel}>
        <div className={styles.panelTop}>
          <div className={styles.mobileBrand}><ProductBrand appearance="standard" className={styles.brand}/></div>
          <AppearanceSwitcher appearance="standard" initialTheme={theme}/>
        </div>
        <span className={styles.eyebrow}>{eyebrow}</span>
        <h1 id="auth-title">{title}</h1>
        <p className={styles.lead}>{description}</p>
        {children}
        {site && <a className={styles.siteLink} href={site}>Explore ERPX <ArrowUpRight size={15} aria-hidden="true" /></a>}
      </div>
    </section>
    <section className={styles.story} aria-label="ERPX introduction">
      <ProductBrand appearance="standard" inverse className={styles.brand} />
      <div className={styles.storyMiddle}>
        <h2>Your day,<br/><em>more connected.</em></h2>
        <p>Bring work, people, operations, and finance into focus in one shared place.</p>
      </div>
    </section>
  </main>;
}
