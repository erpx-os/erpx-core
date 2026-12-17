export type Scope =
  | { kind: "holding" }
  | { kind: "branch"; branchName: string }
  | { kind: "department"; branchName?: string; departmentName: string };

export function contextLine(holdingName: string, scope: Scope, role: string): string {
  const parts = [holdingName.trim()];
  if (scope.kind === "branch") parts.push(scope.branchName.trim());
  if (scope.kind === "department") {
    if (scope.branchName) parts.push(scope.branchName.trim());
    parts.push(scope.departmentName.trim());
  }
  parts.push(role.trim());
  return parts.filter(Boolean).join(" · ");
}

export function modeLine(profile: string): string | null {
  if (profile === "loopback" || profile === "contributor") return "Local";
  if (profile === "public" || profile === "oasis-demo-staging") return "Server";
  return null;
}

export function firstParam(value: string | string[] | undefined): string | undefined {
  const raw = Array.isArray(value) ? value[0] : value;
  const trimmed = raw?.trim();
  return trimmed ? trimmed : undefined;
}

export function inboxHref(origin: string | null | undefined, task: string | undefined, tiles: boolean): string {
  const base = `${origin ?? ""}/`;
  const parts: string[] = [];
  if (task) parts.push(`task=${encodeURIComponent(task)}`);
  if (tiles) parts.push("tiles=1");
  return parts.length ? `${base}?${parts.join("&")}` : base;
}
