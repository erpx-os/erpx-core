"use client";
import { useEffect, useRef } from "react";
import { useProductNavigationScope } from "@erpx/platform-workplace/components/product-link-context";
import { holdingHostForSlug, frontSignInReturnPath } from "@erpx/platform-runtime-ui/lib/holding-hosts";

/** SSO starts through a document navigation so a streamed RSC redirect cannot
 * race another start and overwrite the browser-bound transaction cookie. */
export function FrontSignInHandoff({ next }: { next: string }) {
  const started = useRef(false);
  const scope = useProductNavigationScope();
  const returnPath = scope.holdingSlug && (scope.audience === "pos" || scope.audience === "pms")
    ? frontSignInReturnPath(next, scope.audience, holdingHostForSlug(scope.holdingSlug)?.hostname ?? null)
    : next;
  const href = "/login?" + new URLSearchParams({ next: returnPath });
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    window.location.replace(href);
  }, [href]);
  return <main><p>Sign in to continue.</p><a href={href}>Sign in</a></main>;
}
