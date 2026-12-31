import { test, expect } from "@playwright/test";
import { installMock, lastCall } from "./helpers";

const asset = {
  id: "ast_pub45",
  jobId: "job_e2e_1",
  batchId: null,
  kind: "image",
  prompt: "Paysage publication",
  site: "muse",
  path: "/tmp/ast_pub45.png",
  sha256: "sha-pub45",
  mime: "image/png",
  width: 1024,
  height: 1024,
  durationMs: null,
  bytes: 2048,
  favorite: false,
  trashedAt: null,
  missing: false,
  accountAlias: null,
  parentAssetId: null,
  chainId: null,
  stepIndex: null,
  sourceStatus: null,
  sourceOwnerId: null,
  sourceVia: null,
  tags: [],
  collectionId: null,
  createdAt: Date.now(),
  rev: 1,
};

const connectors = [
  { id: "con_ig", kind: "instagram", label: "IG @wroomia", config: { igUserId: "1784" }, enabled: true, secretsSet: ["token"] },
  { id: "con_fb", kind: "facebook", label: "Page Wroom Studio", config: { pageId: "1576" }, enabled: true, secretsSet: ["token"] },
];

test.describe("Publication Instagram / Facebook depuis la Bibliothèque 0.45", () => {
  test("publie une image sur Instagram avec une légende modifiée", async ({ page }) => {
    await installMock(page, { route: "/library", assets: [asset], connectors });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    await page.getByRole("button", { name: /Paysage publication/ }).click();
    await page.getByRole("button", { name: "Publier (Instagram / Facebook)" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Publier le média")).toBeVisible();
    await expect(dlg.getByText("Compte : IG @wroomia")).toBeVisible();
    await expect(dlg.getByLabel("Légende")).toHaveValue("Paysage publication");
    await dlg.getByLabel("Légende").fill("Légende E2E Instagram");
    await dlg.getByRole("button", { name: "Publier", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "library.publish"))?.input).toMatchObject({
      assetId: "ast_pub45",
      target: "instagram",
      connectorId: "con_ig",
      caption: "Légende E2E Instagram",
    });
    await expect(dlg.getByText("Publié sur Instagram")).toBeVisible();
    await expect(dlg.getByText("Identifiant du média : ig_mock_1")).toBeVisible();
  });

  test("bascule sur la Page Facebook et affiche le lien de la publication", async ({ page }) => {
    await installMock(page, { route: "/library", assets: [asset], connectors });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    await page.getByRole("button", { name: /Paysage publication/ }).click();
    await page.getByRole("button", { name: "Publier (Instagram / Facebook)" }).click();
    const dlg = page.getByRole("dialog");
    await dlg.getByRole("radio", { name: "Page Facebook" }).click();
    await expect(dlg.getByText("Compte : Page Wroom Studio")).toBeVisible();
    await dlg.getByLabel("Légende").fill("Légende E2E Facebook");
    await dlg.getByRole("button", { name: "Publier", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "library.publish"))?.input).toMatchObject({
      assetId: "ast_pub45",
      target: "facebook",
      connectorId: "con_fb",
      caption: "Légende E2E Facebook",
    });
    await expect(dlg.getByText("Publié sur Facebook")).toBeVisible();
    await expect(dlg.getByRole("button", { name: "Ouvrir la publication" })).toBeVisible();
  });

  test("propose d'activer l'API locale si elle est désactivée pour Instagram", async ({ page }) => {
    await installMock(page, { route: "/library", assets: [asset], connectors });
    await page.goto("/");
    await page.evaluate(() => {
      const w = window as unknown as { __WROOM_E2E__?: { state: { snapshot: { api: { enabled: boolean; listening: boolean } } } } };
      if (w.__WROOM_E2E__) {
        w.__WROOM_E2E__.state.snapshot.api.enabled = false;
        w.__WROOM_E2E__.state.snapshot.api.listening = false;
      }
    });
    await page.getByRole("button", { name: /Paysage publication/ }).click();
    await page.getByRole("button", { name: "Publier (Instagram / Facebook)" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Activer l'API locale")).toBeVisible();
    await expect(dlg.getByRole("button", { name: "Publier", exact: true })).toBeDisabled();
    await dlg.getByRole("button", { name: "Activer l'API locale" }).click();
    await expect(dlg.getByText("API locale active (port 47821).")).toBeVisible();
    await expect(dlg.getByRole("button", { name: "Publier", exact: true })).toBeEnabled();
  });
});
