import { accountSelfLoginHref, type EntryPageSearchParams } from '@erpx/identity-access-server/public/rules/page-entry-return';

import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";
import { TimeText } from "@erpx/people-payroll-ui/components/time/time-preference-context";
import { FeaturePage, FeatureTabs,FeatureWidget,WidgetGrid } from "@erpx/platform-shared-ui/components/features/feature-page";
import { permissionDefinition } from "@erpx/identity-access-ui/lib/permissions";
import { currentSession } from "@erpx/identity-access-server/public/authorization";
import {currentAccountSelfAccess} from '@erpx/identity-access-server/public/account-self-access';
import {AccountShell} from '@erpx/identity-access-ui/components/account-shell';
import {configuredProductHandoff,productHostForHost} from '@erpx/platform-runtime-ui/lib/product-hosts';
import {workspaceChoices} from '@erpx/organization-server/public/workspace-choices';
import { accountQuickAccessItems } from "@erpx/identity-access-server/public/account-quick-access";
import { readNativeQuickAccessPreferenceForRequest } from "@erpx/identity-access-server/public/native-quick-access";
import { QuickAccessShelf } from "@erpx/work-projection-ui/components/quick-access/shelf";
import rail from "@erpx/work-projection-ui/components/quick-access/area-rail.module.css";
import { redirect } from "next/navigation";
import { Card } from "@erpx/platform-ui/components/foundation";
import {cookies,headers} from 'next/headers';
import {preferredAccountLanguage} from '@erpx/identity-access-server/public/account-preference-snapshot';
export const dynamic='force-dynamic';
export default async function MyAccessPage({ searchParams }: { searchParams?: Promise<EntryPageSearchParams> }) {
  await currentSession().catch(async () =>
    redirect(accountSelfLoginHref("/my-access", await searchParams ?? {})),
  );
  const accountHost=productHostForHost((await headers()).get('host'))==='account';
  const [access, choices] = await Promise.all([
    currentAccountSelfAccess(),
    accountHost?Promise.resolve([]):workspaceChoices(),
  ]);
  const items = accountQuickAccessItems("my-access", { hasWorkspace: choices.length>0 });
  const preferences=await readNativeQuickAccessPreferenceForRequest("account-my-access", "account", items.map(item=>item.id));
  const language=await preferredAccountLanguage((await cookies()).get('erpx_language')?.value==='th'?'th':'en');
  const content=(
    <>
    <a href="#my-access-content" className="skip-link">Skip to account access</a>
    <main>
    <FeaturePage
      className="ui-page-content"
      style={{ maxWidth: 1360, margin: "40px auto", padding: 24 }}
    >
      <h1>My access</h1>
      <div className={rail.layout}>
      <aside className={rail.rail} aria-label="Quick access">
        <QuickAccessShelf appearance="standard" items={items} initialPreferences={preferences} defaultIds={items.map(item => item.id)} endpoint="/api/v1/account/quick-access/my-access" requestMode="plain" embedded placement="rail" />
      </aside>
      <div id="my-access-content" tabIndex={-1} className={rail.content}>
      <FeatureTabs/><WidgetGrid pageKey="account-my-access">
      <p>
        Each role is evaluated separately. Select a work role in your workspace
        to use its permissions.
      </p>
      <div className="button-row">
        <UiActionLink appearance="standard" variant="secondary" href={accountHost?configuredProductHandoff('apps')??'/':'/'} data-product-switch={accountHost||undefined}>
          {accountHost?'Open Apps':'Open workspace'}
        </UiActionLink>
        <UiActionLink appearance="standard" variant="secondary" href="/security">
          Authenticator & sessions
        </UiActionLink>
      </div>
      {!access.length && (
        <FeatureWidget appearance="standard" id="account-my-access-no-assignments-yet" title="No assignments yet"><Card as="section" appearance="standard" className="ui-panel">
          
          <p>
            Your account is signed in. Ask your company administrator to arrange
            reviewed access.
          </p>
        </Card></FeatureWidget>
      )}
      <FeatureWidget appearance="standard" id="account-roles" title="Roles & permissions">{access.map((a) => (
        <Card as="section" appearance="standard" className="ui-panel" key={a.id}>
          <h2>{a.role}</h2>
          <p>
            {a.company} · {a.scope}
          </p>
          <p>
            {a.active ? "Active" : "Unavailable"} · {a.identity} · expires{" "}
            <TimeText appearance="standard" value={a.expiresAt} />
          </p>
          <details>
            <summary>Permissions and explanations</summary>
            <ul>
              {a.decisions
                .filter((d) => d.result !== "unavailable")
                .map((d) => (
                  <li key={d.permission}>
                    <strong>{permissionDefinition(d.permission)?.label}</strong>
                    : {d.result}. {d.reasons.join(" ")}{" "}
                    {d.conditions.join("; ")}
                  </li>
                ))}
            </ul>
          </details>
        </Card>
      ))}</FeatureWidget>
    </WidgetGrid>
      </div>
      </div></FeaturePage>
    </main>
    </>
  );
  return accountHost?<AccountShell current="access" language={language}>{content}</AccountShell>:content;
}
