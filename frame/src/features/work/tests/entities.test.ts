import { describe, expect, it } from "vitest";
import { entityOf } from "../lib/board/entities";

const price = (value: string) =>
  entityOf("place:one", { name: "Café Central" }, [{ label: "", value }]).price;

describe("entityOf", () => {
  it("reads an amount whose currency mark follows it as the price", () => {
    expect(price("29,99 €")).toBe("29,99 €");
    expect(price("5$")).toBe("5$");
    expect(price("129 zł")).toBe("129 zł");
    expect(price("5 USD")).toBe("5 USD");
    expect(price("€5")).toBe("€5");
  });

  it("keeps a figure that names no money among the facts", () => {
    const entity = entityOf("place:one", { name: "Café Central" }, [
      { label: "Wait", value: "25 min" },
    ]);
    expect(entity.price).toBeUndefined();
    expect(entity.facts).toEqual([{ label: "Wait", value: "25 min" }]);
  });
});
