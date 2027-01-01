import { test, expect } from "@playwright/test";
import { installMock, calls, clearCalls, lastCall } from "./helpers";

const img = (id: string, prompt: string, sha: string, extra: Record<string, unknown> = {}) => ({
  id, jobId: "job_e2e_1", batchId: null, kind: "image", prompt, site: "muse",
  path: `/tmp/${id}.png`, sha256: sha, mime: "image/png", width: 1024, height: 768, durationMs: null,
  bytes: 1234, favorite: false, trashedAt: null, missing: false, accountAlias: null,
  parentAssetId: null, chainId: null, stepIndex: null, sourceStatus: null, sourceOwnerId: null, sourceVia: null,
  tags: [], collectionId: null, createdAt: Date.now(), rev: 1, ...extra,
});

test.describe("Média pro 0.48", () => {
  test("retouche, upscale et formats sociaux depuis la Bibliothèque", async ({ page }) => {
    await installMock(page, { route: "/library", assets: [img("ast_m1", "Portrait studio", "sha-m1")] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    await page.getByRole("button", { name: /Portrait studio/ }).click();
    await page.getByRole("button", { name: "Modifier l'image (recadrer, redimensionner, convertir)" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Éditer l'image")).toBeVisible();

    // Retouche : auto-niveaux, luminosité et conversion JPEG.
    await dlg.getByRole("button", { name: "Retouche", exact: true }).click();
    await dlg.getByLabel("Retouche automatique (auto-niveaux)").check();
    await dlg.locator("#retouch-brightness").focus();
    for (let i = 0; i < 6; i++) await dlg.locator("#retouch-brightness").press("ArrowRight");
    await dlg.getByLabel("Format", { exact: true }).selectOption("jpeg");
    await clearCalls(page);
    await dlg.getByRole("button", { name: "Appliquer" }).click();
    await expect.poll(async () => (await lastCall(page, "image.retouch"))?.input).toMatchObject({ assetId: "ast_m1", auto: true, brightness: 30, format: "jpeg" });
    await expect(page.getByRole("button", { name: "Appliquer" })).toHaveCount(0);
    await expect(page.getByText(/Retouche —/).first()).toBeVisible();

    // Upscale ×3 depuis l'image retouchée.
    await page.getByRole("button", { name: "Modifier l'image (recadrer, redimensionner, convertir)" }).click();
    const dlg2 = page.getByRole("dialog");
    await dlg2.getByRole("button", { name: "Upscale", exact: true }).click();
    await dlg2.getByLabel("Facteur d'agrandissement").selectOption("3");
    await clearCalls(page);
    await dlg2.getByRole("button", { name: "Appliquer" }).click();
    await expect.poll(async () => (await lastCall(page, "image.upscale"))?.input).toMatchObject({ factor: 3, sharpen: true });
    await expect(page.getByRole("button", { name: "Appliquer" })).toHaveCount(0);
    await expect(page.getByText(/Upscale —/).first()).toBeVisible();

    // Format réseau social Instagram Reels.
    await page.getByRole("button", { name: "Modifier l'image (recadrer, redimensionner, convertir)" }).click();
    const dlg3 = page.getByRole("dialog");
    await dlg3.getByRole("button", { name: "Réseaux sociaux", exact: true }).click();
    await dlg3.getByRole("button", { name: /Instagram Reels/ }).click();
    await clearCalls(page);
    await dlg3.getByRole("button", { name: "Appliquer" }).click();
    await expect.poll(async () => (await lastCall(page, "image.socialPreset"))?.input).toMatchObject({ preset: "instagram_reel", format: "jpeg" });
  });

  test("traitement par lot avec un format réseau social", async ({ page }) => {
    await installMock(page, { route: "/library", assets: [img("ast_b1", "Image un", "sha-b1"), img("ast_b2", "Image deux", "sha-b2")] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    const checks = page.locator('input[type="checkbox"][aria-label]');
    await checks.nth(0).check();
    await checks.nth(1).check();
    await page.getByRole("button", { name: "Traiter par lot (2)" }).click();
    const batch = page.getByRole("dialog");
    await batch.getByRole("button", { name: "Aucun format" }).click();
    await page.getByRole("menuitemradio", { name: /Instagram Post · 1080×1080/ }).click();
    await clearCalls(page);
    await batch.getByRole("button", { name: "Traiter 2 image(s)" }).click();
    await expect.poll(async () => (await lastCall(page, "image.batchEdit"))?.input).toMatchObject({ preset: "instagram_post" });
  });

  test("animer une image en vidéo avec mouvement, personnage et preset social", async ({ page }) => {
    await installMock(page, { route: "/library", assets: [img("ast_anim", "Héroïne au crépuscule", "sha-anim", { width: 800, height: 600 })] });
    await page.goto("/");
    await page.evaluate(() => {
      const w = window as unknown as { __WROOM_E2E__?: { state: { characters: unknown[] } } };
      if (w.__WROOM_E2E__) {
        w.__WROOM_E2E__.state.characters = [
          { id: "chr_lea", name: "Léa", description: "Détective rousse", style: "noir cinéma", negative: "lunettes", referenceAssetId: null, createdAt: 1, updatedAt: 1 },
        ];
      }
    });
    await expect(page.getByRole("button", { name: /Héroïne au crépuscule/ })).toBeVisible();
    await page.getByRole("button", { name: /Héroïne au crépuscule/ }).click();
    await page.getByRole("button", { name: "Animer en vidéo" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Animation image → vidéo")).toBeVisible();
    await dlg.getByRole("button", { name: "Vent léger" }).click();
    await dlg.getByLabel("Format réseau social vidéo").selectOption("tiktok");
    await expect(dlg.getByLabel("Durée", { exact: true })).toHaveValue("6");
    await expect(dlg.getByLabel("Résolution", { exact: true })).toHaveValue("1080p");
    await expect(dlg.getByLabel("Format vidéo")).toHaveValue("9:16");
    await dlg.getByLabel("Personnage cohérent").selectOption("chr_lea");
    await clearCalls(page);
    await dlg.getByRole("button", { name: "Lancer l'animation" }).click();
    await expect.poll(async () => (await lastCall(page, "job.create"))?.input).toMatchObject({
      kind: "video",
      mode: "reference",
      durationS: 6,
      resolution: "1080p",
      aspectRatio: "9:16",
    });
    const created = await lastCall(page, "job.create");
    expect((created?.input.referenceIds as string[] | undefined)?.length).toBe(1);
    const prompt = String(created?.input.prompt ?? "");
    expect(prompt).toContain("vent léger");
    expect(prompt).toContain("Personnage cohérent : Détective rousse");
    expect(prompt).toContain("À éviter : lunettes");
    expect(prompt).toContain("Format TikTok");
  });

  test("profil personnage et preset réseau social dans le composeur", async ({ page }) => {
    await installMock(page, { route: "/studio" });
    await page.goto("/");
    await expect(page.locator("#composer-input")).toBeVisible();
    await page.getByRole("button", { name: "Personnage & style" }).click();
    await page.getByRole("button", { name: "Profils personnages" }).click();
    const dlg = page.getByRole("dialog");
    await dlg.getByLabel("Nom du personnage").fill("Léa");
    await dlg.getByLabel("Description cohérente").fill("Détective rousse");
    await dlg.getByLabel("Style cohérent").fill("noir cinéma");
    await dlg.getByLabel("À éviter", { exact: true }).fill("lunettes");
    await clearCalls(page);
    await dlg.getByRole("button", { name: "Enregistrer le profil" }).click();
    await expect.poll(async () => (await lastCall(page, "character.save"))?.input).toMatchObject({
      name: "Léa",
      description: "Détective rousse",
      style: "noir cinéma",
      negative: "lunettes",
    });
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.locator("#composer-character")).toHaveValue("Détective rousse");
    await expect(page.locator("#composer-style")).toHaveValue("noir cinéma");
    await expect(page.locator("#composer-negative")).toHaveValue("lunettes");

    await page.getByRole("radio", { name: "Video" }).click();
    await page.getByRole("button", { name: "Réseaux sociaux" }).click();
    await page.getByRole("menuitemradio", { name: /YouTube Vidéo/ }).click();
    await expect(page.getByRole("button", { name: "YouTube Vidéo 16:9" })).toBeVisible();
    await expect(page.getByTitle("Durée de la vidéo")).toContainText("8 s");
    await expect(page.getByTitle("Résolution de la vidéo")).toContainText("1080p");
    await page.locator("#composer-input").fill("Léa marche dans une rue mouillée");
    await clearCalls(page);
    await page.getByRole("button", { name: "Envoyer (Entrer)" }).click();
    await expect.poll(async () => (await lastCall(page, "job.create"))?.input).toMatchObject({
      kind: "video",
      durationS: 8,
      resolution: "1080p",
      aspectRatio: "16:9",
    });
    const prompt = String((await lastCall(page, "job.create"))?.input.prompt ?? "");
    expect(prompt).toContain("Personnage cohérent : Détective rousse");
    expect(prompt).toContain("Style cohérent : noir cinéma");
    expect(prompt).toContain("À éviter : lunettes");
    expect(prompt).toContain("Format YouTube Vidéo (1920×1080, 16:9)");
  });
});
