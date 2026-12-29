import { describe, it, expect } from "vitest";
import { parseBatchText } from "@shared/batchParse";
import type { CapabilityKey } from "@shared/types";

const capabilities = new Proxy({} as Record<CapabilityKey, boolean>, { get: () => true });
const baseOpts = { defaults: { kind: "image" as const, mode: "text" as const, repeat: 1 }, fileExists: () => true, capabilities };

describe("batch parser", () => {
  it("parses CSV rows with validation", () => {
    const csv = 'prompt,kind,mode,reference,repeat\n"Un chat sur un toit",image,text,,2\n"Un chien",video,text,,1\n"",image,text,,1\n';
    const res = parseBatchText(csv, baseOpts, "lot.csv");
    expect(res.rows).toHaveLength(3);
    expect(res.validCount).toBe(2);
    expect(res.errorCount).toBe(1);
    expect(res.totalJobs).toBe(3);
    expect(res.rows[0]!.error).toBeNull();
    expect(res.rows[2]!.error).toBeTruthy();
  });

  it("parses line lists, skipping comments and empty lines", () => {
    const res = parseBatchText("Premier prompt\n# commentaire\n\nDeuxieme prompt", { ...baseOpts, defaults: { kind: "image", mode: "text", repeat: 2 } });
    expect(res.validCount).toBe(2);
    expect(res.totalJobs).toBe(4);
  });

  it("refuses a CSV without a prompt column", () => {
    const res = parseBatchText("texte,kind\nbonjour,image\n", baseOpts, "x.csv");
    expect(res.validCount).toBe(0);
    expect(res.batchError).toBeTruthy();
  });
});
