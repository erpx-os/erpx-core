import type { TargetPrice } from "@erpx/billing-ui/lib/billing-target-pricing";
export type SeatForecastBaseline = {
  generatedAt: number;
  forecastMonth: string;
  sourceMonth: string;
  model: "seat_what_if";
  price: TargetPrice | null;
  priceEffectiveForMonth: boolean;
  seats: { count: number | null; observedAt: number | null };
  storage: { originalBytes: number | null; observedAt: number | null;
    coverage: "measured" | "partial" | "unavailable" };
};
