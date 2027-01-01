import { test, expect } from "@playwright/test";
import { installMock, calls, clearCalls, lastCall } from "./helpers";

test.describe("Santé & performance (0.47)", () => {
  test("affiche le score, les contrôles, les métriques et exécute l'entretien", async ({ page }) => {
    await installMock(page, { route: "/diagnostics", audit: [{ id: 1, ts: Date.now(), kind: "tool", tool: "web_fetch", status: "ok", result: "ok" }] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Diagnostics" })).toBeVisible();
    await expect(page.getByText("Santé & entretien")).toBeVisible();
    await expect(page.getByText("Performances et stockage")).toBeVisible();
    await expect(page.getByTestId("health-score")).toHaveText("92");
    await expect(page.getByTestId("health-check-database")).toContainText("Base chiffrée");
    await expect(page.getByTestId("health-check-maintenance")).toContainText("Jamais optimisée");
    await expect(page.getByText("Démarrage backend")).toBeVisible();
    await expect(page.getByText("job.query")).toBeVisible();
    await expect(page.getByText("Bases chiffrées")).toBeVisible();

    await clearCalls(page);
    await page.getByRole("button", { name: "Optimiser la base" }).click();
    await expect.poll(async () => (await lastCall(page, "diagnostics.optimize"))?.input.vacuum).toBe(false);
    await expect(page.getByTestId("optimize-result")).toContainText("fragments 12 % → 1 %");

    await clearCalls(page);
    await page.getByRole("button", { name: "Compacter la base (VACUUM)" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByText("Compacter la base maintenant ?")).toBeVisible();
    await dialog.getByRole("button", { name: "Compacter", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "diagnostics.optimize"))?.input.vacuum).toBe(true);

    await clearCalls(page);
    await page.getByRole("button", { name: "Analyser les caches" }).click();
    await expect.poll(async () => (await lastCall(page, "diagnostics.cleanup"))?.input.dryRun).toBe(true);
    await page.getByRole("button", { name: "Nettoyer 2 fichier(s)" }).click();
    await expect.poll(async () => (await lastCall(page, "diagnostics.cleanup"))?.input.dryRun).toBe(false);
    await expect(page.getByTestId("cleanup-result")).toContainText("Caches nettoyés");

    await clearCalls(page);
    await page.getByRole("button", { name: "Lancer un benchmark" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "diagnostics.benchmark")).toBe(true);
    await expect(page.getByTestId("benchmark-result")).toContainText("Lecture base");
    await expect(page.getByTestId("benchmark-result")).toContainText("1.2 ms");
  });
});
