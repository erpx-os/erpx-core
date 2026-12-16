const customerPortalInvitableOrderStates = ["confirmed", "converted", "partially_fulfilled", "fulfilled"] as const;
export function isCustomerPortalInvitableOrderState(state: string): boolean {
  return (customerPortalInvitableOrderStates as readonly string[]).includes(state);
}
