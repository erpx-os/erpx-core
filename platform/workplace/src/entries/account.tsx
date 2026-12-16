import { headers } from "next/headers";
import { notFound, redirect } from "next/navigation";
import { productHostForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { currentSession } from "@erpx/identity-access-server/public/authorization";
import { AccountHome } from "@erpx/identity-access-ui/components/account-home";

export default async function AccountEntry() {
  const requestHeaders = await headers();
  if (productHostForHost(requestHeaders.get("host")) !== "account") notFound();
  const session = await currentSession().then(value => value.session).catch(error => {
    if (error instanceof Error && error.message === "UNAUTHENTICATED") return null;
    throw error;
  });
  if (!session) redirect("/login");
  return <AccountHome />;
}
