import { NextResponse, type NextRequest } from "next/server";
import { appDefinition } from "@erpx/platform-contracts/apps";
import { holdingAwareProxy } from "@erpx/platform-workplace/proxy";
import {holdingRoutingEnabled,holdingHostForHost,accountDevelopmentOrigin} from '@erpx/platform-runtime-ui/lib/holding-hosts';

/** Routing ownership cannot grant authentication or broaden an owner API. */
export function appProxy(id: string, registeredAppsPages: readonly string[] = []) {
  const host = new URL(id === "account" && holdingRoutingEnabled(process.env) ? accountDevelopmentOrigin() : appDefinition(id).origin).host;
  return async function ownedAppProxy(request: NextRequest) {
    const health = ["/api/health", "/api/ready"].includes(request.nextUrl.pathname);
    const actual = request.headers.get("host");
    if (host && actual !== host && !(holdingRoutingEnabled(process.env)&&id!=='account'&&holdingHostForHost(actual)) && !(health && /^(?:127\.0\.0\.1|localhost|\[::1\])(?::\d+)?$/.test(actual ?? "")))
      return new NextResponse("Invalid application host", { status: 421 });
    const response = await holdingAwareProxy(request, id === "apps" ? registeredAppsPages : []);
    response.headers.set("X-ERPX-App", id);
    return response;
  };
}
