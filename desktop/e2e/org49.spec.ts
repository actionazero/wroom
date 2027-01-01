import { test, expect } from "@playwright/test";
import { installMock, calls, clearCalls, lastCall } from "./helpers";

const img = (id: string, prompt: string, sha: string, extra: Record<string, unknown> = {}) => ({
  id, jobId: "job_e2e_1", batchId: null, kind: "image", prompt, site: "muse",
  path: `/tmp/${id}.png`, sha256: sha, mime: "image/png", width: 1024, height: 768, durationMs: null,
  bytes: 1234, favorite: false, trashedAt: null, missing: false, accountAlias: null,
  parentAssetId: null, chainId: null, stepIndex: null, sourceStatus: null, sourceOwnerId: null, sourceVia: null,
  tags: [], collectionId: null, createdAt: Date.now(), rev: 1, ...extra,
});

test.describe("Organisation & création 0.49", () => {
  test("promptothèque : enregistrer, favori, utiliser et supprimer un prompt", async ({ page }) => {
    await installMock(page, { route: "/studio" });
    await page.goto("/");
    await expect(page.locator("#composer-input")).toBeVisible();
    await page.locator("#composer-input").fill("Un renard roux dans la neige");
    await page.getByRole("button", { name: "Promptothèque" }).click();
    const dlg = page.getByRole("dialog");
    await dlg.getByLabel("Titre du prompt").fill("Renard hiver");
    await dlg.getByLabel("Tags du prompt").fill("animal, hiver");
    await clearCalls(page);
    await dlg.getByRole("button", { name: "Enregistrer", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "promptPreset.save"))?.input).toMatchObject({
      title: "Renard hiver",
      prompt: "Un renard roux dans la neige",
      kind: "image",
      tags: "animal, hiver",
    });
    await expect(dlg.getByTestId("prompt-preset-prs_e2e_1")).toContainText("Renard hiver");

    await dlg.getByRole("button", { name: "Ajouter aux favoris" }).click();
    await expect.poll(async () => (await lastCall(page, "promptPreset.favorite"))?.input).toMatchObject({ value: true });
    await expect(dlg.getByRole("button", { name: "Retirer des favoris" })).toBeVisible();
    await dlg.getByRole("button", { name: "Utiliser" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.locator("#composer-input")).toHaveValue("Un renard roux dans la neige");

    await page.locator("#composer-input").fill("");
    await page.getByRole("button", { name: "Promptothèque" }).click();
    const dlg2 = page.getByRole("dialog");
    await dlg2.getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "promptPreset.delete")).toBe(true);
    await expect(dlg2.getByText("Aucun prompt enregistré pour l'instant.")).toBeVisible();
  });

  test("bibliothèque : tri, vue enregistrée et réutilisation du prompt", async ({ page }) => {
    await installMock(page, {
      route: "/library",
      assets: [
        img("ast_l1", "Paysage léger", "sha-l1", { bytes: 1000, createdAt: 1000 }),
        img("ast_l2", "Paysage lourd", "sha-l2", { bytes: 900000, createdAt: 3000 }),
        img("ast_l3", "Paysage moyen", "sha-l3", { bytes: 50000, createdAt: 2000 }),
      ],
    });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    await clearCalls(page);
    await page.getByRole("button", { name: "Plus récents" }).click();
    await page.getByRole("menuitemradio", { name: "Plus volumineux" }).click();
    await expect.poll(async () => (await lastCall(page, "library.query"))?.input.sort).toBe("largest");
    await expect(page.getByRole("button", { name: "Plus volumineux" })).toBeVisible();

    await page.getByRole("button", { name: "Vues" }).click();
    const views = page.getByRole("dialog");
    await views.getByLabel("Nom de la vue").fill("Grandes images");
    await clearCalls(page);
    await views.getByRole("button", { name: "Enregistrer la vue actuelle" }).click();
    await expect.poll(async () => (await lastCall(page, "library.viewSave"))?.input).toMatchObject({
      name: "Grandes images",
      filter: expect.objectContaining({ sort: "largest" }),
    });
    await expect(views.getByText("Grandes images")).toBeVisible();
    await views.getByRole("button", { name: "Fermer" }).last().click();

    await page.getByRole("button", { name: "Plus volumineux" }).click();
    await page.getByRole("menuitemradio", { name: "Plus anciens" }).click();
    await expect.poll(async () => (await lastCall(page, "library.query"))?.input.sort).toBe("oldest");
    await page.getByRole("button", { name: "Vues" }).click();
    const views2 = page.getByRole("dialog");
    await clearCalls(page);
    await views2.getByRole("button", { name: "Appliquer" }).click();
    await expect.poll(async () => (await lastCall(page, "library.query"))?.input.sort).toBe("largest");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Plus volumineux" })).toBeVisible();

    await page.getByRole("button", { name: "Vues" }).click();
    const views3 = page.getByRole("dialog");
    await clearCalls(page);
    await views3.getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "library.viewDelete")).toBe(true);
    await expect(views3.getByText("Aucune vue enregistrée pour l'instant.")).toBeVisible();
    await views3.getByRole("button", { name: "Fermer" }).last().click();

    await page.getByRole("button", { name: /Paysage lourd/ }).click();
    await page.getByRole("button", { name: "Réutiliser le prompt" }).click();
    await expect(page.locator("#composer-input")).toHaveValue("Paysage lourd");
    await expect(page.getByRole("radio", { name: "Images" })).toHaveAttribute("aria-checked", "true");
  });
});
