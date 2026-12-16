type CustomerTimelineItem = { id: string; source_id: string; source_type: string; title: string; status: string; version: number; at: number; href: string };
export type CustomerActivityItem = CustomerTimelineItem & { customer_id: string; customer_name: string };
