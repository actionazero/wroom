import { test, expect } from "@playwright/test";
import { installMock } from "./helpers";

// Visual regression baselines: deterministic mock data, animations disabled and local bundled fonts.
// Update baselines intentionally with: npx playwright test e2e/visual.spec.ts --update-snapshots
test.describe("Régression visuelle", () => {
  test("Paramètres — thème clair", async ({ page }) => {
    await page.emulateMedia({ colorScheme: "light", reducedMotion: "reduce" });
    await installMock(page, { route: "/settings/general" });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Paramètres" })).toBeVisible();
    await expect(page.getByRole("radiogroup", { name: "Thème de l'interface" })).toBeVisible();
    await page.addStyleTag({ content: "*{caret-color:transparent!important} html{scrollbar-width:none!important}" });
    await page.waitForTimeout(200);
    await expect(page).toHaveScreenshot("settings-light.png", { animations: "disabled", maxDiffPixelRatio: 0.015 });
  });

  test("Paramètres — thème sombre", async ({ page }) => {
    await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" });
    await installMock(page, { route: "/settings/general" });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Paramètres" })).toBeVisible();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await page.addStyleTag({ content: "*{caret-color:transparent!important} html{scrollbar-width:none!important}" });
    await page.waitForTimeout(200);
    await expect(page).toHaveScreenshot("settings-dark.png", { animations: "disabled", maxDiffPixelRatio: 0.015 });
  });
});
