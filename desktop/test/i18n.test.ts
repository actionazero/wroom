import { describe, it, expect } from "vitest";
import { DEFAULT_LOCALE, LOCALES, setLocale, tl, t } from "@shared/i18n";
import { CATALOG, CATALOG_FR } from "../src/shared/i18n/catalog";
import { formatDate, formatNumber } from "@shared/format";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

describe("i18n", () => {
  it("defaults to French and only offers FR/EN", () => {
    expect(DEFAULT_LOCALE).toBe("fr");
    expect(LOCALES.map((l) => l.id)).toEqual(["fr", "en"]);
  });

  it("translates the Wroom screens in both languages", () => {
    expect(tl("fr", "Fournisseurs")).toBe("Fournisseurs");
    expect(tl("en", "Fournisseurs")).toBe("Providers");
    expect(tl("fr", "Tâches simultanées")).toBe("Tâches simultanées");
    expect(tl("en", "Tâches simultanées")).toBe("Concurrent jobs");
    expect(tl("fr", "Télécharger un modèle")).toBe("Télécharger un modèle");
    expect(tl("en", "Télécharger un modèle")).toBe("Download a model");
    expect(tl("fr", "Aucun fournisseur prêt — configurez Ollama ou une clé API")).toContain("fournisseur");
    expect(tl("en", "Aucun fournisseur prêt — configurez Ollama ou une clé API")).toBe("No provider ready — configure Ollama or an API key");
  });

  it("has a non-empty French value for every English catalog key", () => {
    for (const key of Object.keys(CATALOG)) {
      expect(CATALOG_FR[key], key).toBeDefined();
    }
  });

  it("translates every static UI string used in renderer screens and components", () => {
    const root = join(process.cwd(), "src/renderer");
    const files: string[] = [];
    const walk = (dir: string) => {
      for (const name of readdirSync(dir)) {
        const full = join(dir, name);
        if (statSync(full).isDirectory()) walk(full);
        else if (full.endsWith(".tsx") || full.endsWith(".ts")) files.push(full);
      }
    };
    walk(root);
    const missing = new Set<string>();
    for (const file of files) {
      const src = readFileSync(file, "utf8");
      for (const m of src.matchAll(/(?<![A-Za-z0-9_])t\("((?:[^"\\]|\\.)*)"/g)) {
        try {
          const key = JSON.parse(`"${m[1]}"`);
          if (!(key in CATALOG)) missing.add(key);
        } catch {
          /* not a plain string literal */
        }
      }
    }
    expect([...missing]).toEqual([]);
  });

  it("shows no Muse/Vibes mention in French UI strings", () => {
    const offenders = Object.entries(CATALOG_FR).filter(([, v]) => typeof v === "string" && /\bMuse\b|\bVibes\b/.test(v));
    expect(offenders).toEqual([]);
  });

  it("interpolates parameters", () => {
    setLocale("fr");
    expect(t("Téléchargement… {percent} %", { percent: 42 })).toBe("Téléchargement… 42 %");
    setLocale("en");
    expect(t("Téléchargement… {percent} %", { percent: 42 })).toBe("Downloading… 42%");
    setLocale("fr");
  });

  it("formats numbers and dates per locale", () => {
    setLocale("fr");
    expect(formatNumber(1234567)).toBe("1\u202f234\u202f567");
    expect(formatDate(new Date(2026, 10, 2).getTime())).toBe("2 nov. 2026");
    setLocale("en");
    expect(formatNumber(1234567)).toBe("1,234,567");
    expect(formatDate(new Date(2026, 10, 2).getTime())).toBe("Nov 2, 2026");
    setLocale("fr");
  });
});
