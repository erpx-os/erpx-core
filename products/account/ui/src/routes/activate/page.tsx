import { PageContent } from "@erpx/platform-ui/components/patterns";
import { nativeInspectAccountInvitation } from "@erpx/identity-access-server/public/native-account-http";
import { ActivationForm } from "@erpx/platform-workplace/routes/activate/activation-form";
import { headers } from "next/headers";

export const dynamic = "force-dynamic";

export default async function ActivatePage({ searchParams }: { searchParams: Promise<{ token?: string }> }) {
  const { token } = await searchParams;
  try {
    if (typeof token === "string" && token) {
      const invite = await nativeInspectAccountInvitation(token, (await headers()).get("host"));
      return (
        <PageContent as="main">
          <h1>Activate your ERPX account</h1>
          <p>{invite.name} · {invite.email}</p>
          <ActivationForm token={token} existingAccount={invite.existingAccount} />
        </PageContent>
      );
    }
  } catch {
    // Keep invitation and upstream error details out of the public response.
  }
  return (
    <PageContent as="main">
      <h1>Invitation unavailable</h1>
      <p>The link has expired or was already used. Ask your administrator for a new invitation.</p>
    </PageContent>
  );
}
