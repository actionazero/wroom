import { test, expect } from "@playwright/test";
import { installMock, calls, clearCalls, lastCall } from "./helpers";

const media = (id: string, prompt: string, kind: "image" | "video", extra: Record<string, unknown> = {}) => ({
  id, jobId: "job_e2e_1", batchId: null, kind, prompt, site: "muse",
  path: `/tmp/${id}.${kind === "video" ? "mp4" : "png"}`, sha256: `sha-${id}`, mime: kind === "video" ? "video/mp4" : "image/png",
  width: 1280, height: 720, durationMs: kind === "video" ? 8000 : null,
  bytes: 1234, favorite: false, trashedAt: null, missing: false, accountAlias: null,
  parentAssetId: null, chainId: null, stepIndex: null, sourceStatus: null, sourceOwnerId: null, sourceVia: null,
  tags: [], collectionId: null, createdAt: Date.now(), rev: 1, ...extra,
});

test.describe("Studio de montage 0.35", () => {
  test("projet de timeline, effets, texte, voix off et preset d'export", async ({ page }) => {
    await installMock(page, { route: "/library", assets: [media("ast_v1", "Vidéo montage", "video")] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    await page.getByRole("button", { name: /Vidéo: Vidéo montage/ }).click();
    await page.getByRole("button", { name: "Timeline multi-scènes" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Studio de montage (timeline, effets, audio, export)")).toBeVisible();
    const nameInput = dlg.getByPlaceholder("Montage sans titre");
    await nameInput.fill("Montage promo");
    await dlg.getByRole("button", { name: "Enregistrer le projet" }).click();
    await expect.poll(async () => (await lastCall(page, "timeline.save"))?.input.name).toBe("Montage promo");
    await dlg.getByRole("button", { name: "Dupliquer" }).click();
    await expect.poll(async () => (await lastCall(page, "timeline.duplicate"))?.input.id).toBeTruthy();

    const speed = dlg.locator('label:has-text("Vitesse") input[type="number"]').first();
    await speed.fill("2");
    const zoomFin = dlg.locator('label:has-text("Zoom fin") input[type="number"]').first();
    await zoomFin.fill("1.5");
    const panX = dlg.locator('label:has-text("Pan X") input[type="number"]').first();
    await panX.fill("0.25");
    await dlg.getByRole("button", { name: "Ajouter un texte" }).click();
    await dlg.getByPlaceholder("Titre, légende, URL…").fill("Promo été");
    await dlg.getByLabel("Preset d'export").selectOption("reels-9x16");
    await dlg.getByPlaceholder("Texte à lire pour la voix off…").fill("Bonjour depuis Wroom");
    await dlg.getByRole("button", { name: "Générer la voix off" }).click();
    await expect.poll(async () => (await lastCall(page, "media.voiceover"))?.input.text).toBe("Bonjour depuis Wroom");
    await expect(dlg.getByText("Mixage visuel des pistes")).toBeVisible();
    await dlg.getByRole("button", { name: "Créer le montage" }).click();
    await expect.poll(async () => (await lastCall(page, "video.timeline"))?.input).toMatchObject({
      exportPreset: "reels-9x16",
      transition: "fade",
      textOverlays: [{ text: "Promo été", position: "bottom", fontSize: 42 }],
    });
    const tlInput = (await lastCall(page, "video.timeline"))?.input as { segments?: { speed?: number; zoomTo?: number; panX?: number }[]; audioPaths?: string[] };
    expect(tlInput.segments?.[0]).toMatchObject({ speed: 2, zoomTo: 1.5, panX: 0.25 });
    expect(tlInput.audioPaths?.[0]).toContain("voiceover-e2e.wav");
  });

  test("export vidéo par lot avec preset", async ({ page }) => {
    await installMock(page, { route: "/library", assets: [media("ast_e1", "Vidéo une", "video"), media("ast_e2", "Vidéo deux", "video")] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    const checks = page.locator('input[type="checkbox"][aria-label]');
    await checks.nth(0).check();
    await checks.nth(1).check();
    await page.getByRole("button", { name: "Exporter vidéo (2)" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Exporter les vidéos par lot")).toBeVisible();
    await dlg.locator("select").selectOption("square");
    await dlg.getByRole("button", { name: "Exporter 2 vidéo(s)" }).click();
    await expect.poll(async () => (await lastCall(page, "video.batchExport"))?.input).toMatchObject({ exportPreset: "square" });
    await expect.poll(async () => ((await lastCall(page, "video.batchExport"))?.input as { assetIds?: string[] } | undefined)?.assetIds?.length ?? 0).toBe(2);
  });
});

test.describe("Agent et mises à jour 0.35", () => {
  test("étapes enrichies, comparaison, procédure apprise et exécution du plan", async ({ page }) => {
    const now = Date.now();
    await installMock(page, {
      route: "/agent",
      sessions: [{ id: "ses_ok", title: "Run réussi", kind: "main", createdAt: 1, updatedAt: now }],
      messages: { ses_ok: [{ id: 1, role: "user", content: "Créer un rapport", createdAt: 1 }, { id: 2, role: "assistant", content: "Rapport créé", createdAt: 2 }] },
      runs: {
        ses_ok: [
          { id: "run_ok", sessionId: "ses_ok", goal: "Créer un rapport", status: "completed", plan: { steps: ["Analyser la demande", "Rédiger le rapport"], current: 2 }, result: "Rapport créé", steps: 2, tokens: 420, model: "modele-test", hasCheckpoint: true, createdAt: now - 2000, endedAt: now - 1000 },
          { id: "run_old", sessionId: "ses_ok", goal: "Ancien essai", status: "completed", result: "OK", steps: 1, tokens: 100, model: "modele-test", createdAt: now - 90000, endedAt: now - 80000 },
        ],
      },
      audit: [{ id: 1, ts: now - 1500, runId: "run_ok", sessionId: "ses_ok", kind: "tool", tool: "create_document", arguments: {}, decision: "allow", status: "ok", result: "Rapport créé", durationMs: 340 }],
    });
    await page.goto("/");
    await expect(page.getByRole("button", { name: "Exécuter ce plan" })).toBeVisible();
    await page.getByRole("button", { name: "Apprendre cette procédure" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.learnSkill"))?.input.runId).toBe("run_ok");
    await page.getByRole("button", { name: "Voir les étapes" }).first().click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Chronologie des outils (largeur proportionnelle à la durée)")).toBeVisible();
    await expect(dlg.getByText("create_document")).toBeVisible();
    await expect(dlg.getByText("Coût estimé")).toBeVisible();
    await dlg.getByLabel("Comparer avec une autre exécution").selectOption("run_old");
    await expect(dlg.getByText(/Écart durée/)).toBeVisible();
    await dlg.getByRole("button", { name: "Fermer" }).last().click();
    await clearCalls(page);
    await page.getByRole("button", { name: "Exécuter ce plan" }).click();
    await expect.poll(async () => String((await lastCall(page, "agent.start"))?.input.prompt ?? "")).toContain("Exécute maintenant ce plan validé");
    await expect.poll(async () => String((await lastCall(page, "agent.start"))?.input.prompt ?? "")).toContain("Analyser la demande");
    await expect(page.getByText("Contexte local utilisé : 1 source(s)")).toBeVisible();
  });

  test("routage, index vectoriel et benchmark dans Connecteurs", async ({ page }) => {
    await installMock(page, { route: "/connectors" });
    await page.goto("/");
    await page.getByRole("radio", { name: /Navigateur, voix/ }).click();
    await expect(page.getByText("Index vectoriel local (RAG)")).toBeVisible();
    await expect(page.getByText("Benchmark local des modèles (30 derniers jours)")).toBeVisible();
    await page.getByRole("button", { name: "Indexer maintenant" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.ragIndex"))?.input.maxChunks).toBe(120);
  });

  test("mise à jour signée : signature vérifiée et retour arrière", async ({ page }) => {
    await installMock(page, { route: "/settings/about" });
    await page.goto("/");
    await expect(page.getByText("Signature vérifiée")).toBeVisible();
    await page.getByRole("button", { name: "Revenir à 0.34.0" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "update.rollback")).toBe(true);
  });
});

