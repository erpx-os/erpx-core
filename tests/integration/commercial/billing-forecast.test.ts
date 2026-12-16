import { expect, it } from "vitest";
import { calculateSeatForecast, nextBillingMonth, parseForecastBaht, parseForecastGb } from "@erpx/billing-ui/lib/billing-forecast";
import type { TargetPrice } from "@erpx/billing-ui/lib/billing-target-pricing";

const price: TargetPrice = {
  id: "holding-usage-2026-12-v3", effectiveMonth: "2026-12",
  baseMonthlySatang: 0, includedOriginalBytes: 2_000_000_000,
  storageSatangPerGbMonth: 500, aiMarkupPercent: 10,
  seatTermsStatus: "defined", includedSeats: 0, seatMonthlySatang: 49_900,
  storageAllowanceMode: "per_paid_seat_time", ratingEnabled: true,
};

it("forecasts a full month from real seat counts without inventing an AI total", () => {
  const result = calculateSeatForecast({ month: "2026-10", price, seats: 282,
    averageOriginalBytes: BigInt(2_636_112), assumedProviderAiCostSatang: null });
  expect(result).toEqual({ seatSatang: 14_071_800, includedOriginalGb: 564,
    storageSatang: 0, subtotalSatang: 14_071_800, aiSatang: null, totalSatang: null });
  const withNoAi = calculateSeatForecast({ month: "2026-10", price, seats: 282,
    averageOriginalBytes: BigInt(2_636_112), assumedProviderAiCostSatang: 0 });
  expect(withNoAi.totalSatang).toBe(14_071_800);
});

it("charges excess storage and assumed Platform-funded AI with exact satang rounding", () => {
  const result = calculateSeatForecast({ month: "2026-10", price, seats: 1,
    averageOriginalBytes: BigInt(2_500_000_000), assumedProviderAiCostSatang: 10_005 });
  expect(result.seatSatang).toBe(49_900);
  expect(result.storageSatang).toBe(250);
  expect(result.aiSatang).toBe(11_006);
  expect(result.totalSatang).toBe(61_156);
  expect(calculateSeatForecast({ month: "2026-10", price, seats: 0,
    averageOriginalBytes: BigInt(1_000_000_000), assumedProviderAiCostSatang: 0 }).storageSatang).toBe(500);
});

it("uses Bangkok next-month boundaries and full-month pricing in short and leap Februaries", () => {
  expect(nextBillingMonth(Date.parse("2026-09-30T16:59:59Z"))).toBe("2026-10");
  expect(nextBillingMonth(Date.parse("2026-09-30T17:00:00Z"))).toBe("2026-11");
  for (const month of ["2027-02", "2028-02"])
    expect(calculateSeatForecast({ month, price, seats: 1,
      averageOriginalBytes: BigInt(2_000_000_000), assumedProviderAiCostSatang: 0 }).totalSatang).toBe(49_900);
});

it("requires explicit, valid scenario inputs", () => {
  expect(parseForecastGb("")).toBeNull();
  expect(parseForecastGb("2.000001")).toBe(BigInt(2_000_001_000));
  expect(parseForecastGb("2.0000001")).toBeNull();
  expect(parseForecastBaht("")).toBeNull();
  expect(parseForecastBaht("0")).toBe(0);
  expect(parseForecastBaht("100.05")).toBe(10_005);
  expect(parseForecastBaht("-1")).toBeNull();
  expect(() => calculateSeatForecast({ month: "2026-10", price, seats: -1,
    averageOriginalBytes: BigInt(0), assumedProviderAiCostSatang: null })).toThrow("INVALID_FORECAST_SEATS");
});
