import { test, expect } from "@playwright/test";
import { installMock, calls, clearCalls, lastCall } from "./helpers";

const img = (id: string, prompt: string, sha: string, extra: Record<string, unknown> = {}) => ({
  id, jobId: "job_e2e_1", batchId: null, kind: "image", prompt, site: "muse",
  path: `/tmp/${id}.png`, sha256: sha, mime: "image/png", width: 100, height: 80, durationMs: null,
  bytes: 1234, favorite: false, trashedAt: null, missing: false, accountAlias: null,
  parentAssetId: null, chainId: null, stepIndex: null, sourceStatus: null, sourceOwnerId: null, sourceVia: null,
  tags: [], collectionId: null, createdAt: Date.now(), rev: 1, ...extra,
});

test.describe("Bibliothèque 0.32", () => {
  test("collections, tags, EXIF, édition d'image et doublons", async ({ page }) => {
    await installMock(page, {
      route: "/library",
      assets: [img("ast_1", "Paysage alpha", "dup-sha", { createdAt: 1000 }), img("ast_2", "Paysage alpha copie", "dup-sha", { createdAt: 2000 })],
    });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    await page.getByRole("button", { name: "Collections" }).click();
    await page.getByText("Gérer les collections…").click();
    const colDlg = page.getByRole("dialog");
    await colDlg.getByLabel("Nom de la nouvelle collection").fill("Clients");
    await colDlg.getByRole("button", { name: "Créer" }).click();
    await expect.poll(async () => (await lastCall(page, "library.collectionSave"))?.input.name).toBe("Clients");
    await colDlg.getByRole("button", { name: "Fermer" }).last().click();

    await page.getByRole("button", { name: /Paysage alpha/ }).first().click();
    await page.getByRole("button", { name: "Informations, EXIF & tags" }).click();
    const meta = page.getByRole("dialog");
    await expect(meta.getByText("WroomCam")).toBeVisible();
    await meta.getByLabel("Tags (séparés par des virgules)").fill("paysage, client");
    await meta.getByRole("button", { name: "Enregistrer" }).click();
    await expect.poll(async () => (await lastCall(page, "library.setMeta"))?.input.tags).toEqual(["paysage", "client"]);

    await page.getByRole("button", { name: "Modifier l'image (recadrer, redimensionner, convertir)" }).click();
    const edit = page.getByRole("dialog");
    await edit.getByRole("button", { name: "Pivoter 90°" }).click();
    await edit.locator("select").selectOption("jpeg");
    await edit.locator('input[placeholder="auto"]').first().fill("50");
    await edit.getByRole("button", { name: "Appliquer" }).click();
    await expect.poll(async () => (await lastCall(page, "image.edit"))?.input.rotate).toBe(90);
    const editCall = await lastCall(page, "image.edit");
    expect(editCall?.input.format).toBe("jpeg");
    expect(editCall?.input.width).toBe(50);

    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Doublons" }).click();
    const dup = page.getByRole("dialog");
    await expect(dup.getByText("Doublons dans la bibliothèque")).toBeVisible();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "library.duplicates")).toBe(true);
    await dup.getByRole("button", { name: /Nettoyer les doublons/ }).click();
    await expect.poll(async () => (await lastCall(page, "library.trash"))?.input.assetIds).toEqual(["ast_2"]);
  });

  test("traitement d'images par lot, audio vidéo et sous-titres Whisper", async ({ page }) => {
    const video = {
      ...img("ast_vid", "Vidéo démo", "sha-vid", { kind: "video", mime: "video/mp4", width: 1280, height: 720, durationMs: 8000 }),
    };
    await installMock(page, {
      route: "/library",
      assets: [img("ast_b1", "Image un", "sha-1"), img("ast_b2", "Image deux", "sha-2"), video],
    });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    const checks = page.locator('input[type="checkbox"][aria-label]');
    await checks.nth(0).check();
    await checks.nth(1).check();
    await page.getByRole("button", { name: "Traiter par lot (2)" }).click();
    const batch = page.getByRole("dialog");
    await expect(batch.getByText("Traitement d'images par lot")).toBeVisible();
    await batch.locator('input[type="number"]').first().fill("50");
    await batch.locator("select").selectOption("webp");
    await batch.getByRole("button", { name: "Traiter 2 image(s)" }).click();
    await expect.poll(async () => (await lastCall(page, "image.batchEdit"))?.input).toMatchObject({ width: 50, format: "webp" });
    await expect.poll(async () => ((await lastCall(page, "image.batchEdit"))?.input as { assetIds?: string[] } | undefined)?.assetIds?.length ?? 0).toBe(2);

    await page.getByRole("button", { name: /Vidéo: Vidéo démo/ }).click();
    await page.getByRole("button", { name: "Éditer l'audio (extraire / remplacer)" }).click();
    const audio = page.getByRole("dialog");
    await audio.getByRole("button", { name: "Extraire l'audio" }).click();
    await expect.poll(async () => (await lastCall(page, "video.extractAudio"))?.input.format).toBe("mp3");
    await expect(audio.locator('input[placeholder="uploads/audio.mp3"]')).toHaveValue("uploads/audio-test.mp3");
    await audio.locator('input[type="number"]').first().fill("0.8");
    await audio.getByRole("button", { name: "Remplacer la bande-son" }).click();
    await expect.poll(async () => (await lastCall(page, "video.replaceAudio"))?.input).toMatchObject({ audioPath: "uploads/audio-test.mp3", volume: 0.8 });

    await page.getByRole("button", { name: "Sous-titres (Whisper)" }).click();
    const subs = page.getByRole("dialog");
    await subs.locator("select").first().selectOption("fr");
    await subs.getByRole("button", { name: "Générer les sous-titres" }).click();
    await expect.poll(async () => (await lastCall(page, "video.subtitles"))?.input).toMatchObject({ language: "fr", burn: false });
    const cueText = subs.getByLabel("Texte du sous-titre 1");
    await expect(cueText).toHaveValue("Bonjour Wroom");
    await cueText.fill("Bonjour Wroom corrigé");
    await subs.getByRole("button", { name: "Ajouter un sous-titre ici" }).click();
    await expect(subs.getByLabel("Texte du sous-titre 2")).toBeVisible();
    await subs.getByRole("button", { name: "Enregistrer et incruster" }).click();
    await expect.poll(async () => (await lastCall(page, "video.subtitlesApply"))?.input).toMatchObject({ language: "fr", burn: true, fontSize: 20, position: "bottom" });
    await expect.poll(async () => String((await lastCall(page, "video.subtitlesApply"))?.input.srt ?? "")).toContain("Bonjour Wroom corrigé");
  });

  test("recadrage visuel par ratio et mixage audio avancé", async ({ page }) => {
    const video = { ...img("ast_vid2", "Vidéo mixage", "sha-vid2", { kind: "video", mime: "video/mp4", width: 1280, height: 720, durationMs: 8000 }) };
    await installMock(page, { route: "/library", assets: [img("ast_crop", "Image à recadrer", "sha-crop", { width: 100, height: 80 }), video] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    await page.getByRole("button", { name: /Image à recadrer/ }).click();
    await page.getByRole("button", { name: "Modifier l'image (recadrer, redimensionner, convertir)" }).click();
    const dlg = page.getByRole("dialog");
    await dlg.getByText("Zone de recadrage (déplacer ou redimensionner)").or(dlg.locator('[aria-label="Zone de recadrage (déplacer ou redimensionner)"]')).first().waitFor();
    await dlg.getByRole("button", { name: "1:1", exact: true }).click();
    await dlg.getByRole("button", { name: "Appliquer" }).click();
    await expect.poll(async () => (await lastCall(page, "image.edit"))?.input.crop).toEqual({ x: 10, y: 0, w: 80, h: 80 });
    await page.keyboard.press("Escape");

    await page.getByRole("button", { name: /Vidéo: Vidéo mixage/ }).click();
    await page.getByRole("button", { name: "Timeline multi-scènes" }).click();
    const tl = page.getByRole("dialog");
    await tl.locator('textarea[placeholder^="uploads/"]').fill("uploads/musique.mp3 | volume=1 | fadeIn=0 | fadeOut=0");
    await expect(tl.getByText("Mixage visuel des pistes")).toBeVisible();
    await tl.locator('label:has-text("Volume") input[type="range"]').fill("0.5");
    await tl.getByRole("button", { name: "Créer le montage" }).click();
    await expect.poll(async () => (await lastCall(page, "video.timeline"))?.input).toMatchObject({ audioTracks: [{ path: "uploads/musique.mp3", volume: 0.5, fadeInS: 0, fadeOutS: 0 }] });
  });

  test("traitement vidéo par lot : extraction audio", async ({ page }) => {
    const v1 = { ...img("ast_vb1", "Vidéo une", "sha-vb1", { kind: "video", mime: "video/mp4", durationMs: 5000 }) };
    const v2 = { ...img("ast_vb2", "Vidéo deux", "sha-vb2", { kind: "video", mime: "video/mp4", durationMs: 6000 }) };
    await installMock(page, { route: "/library", assets: [v1, v2] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    const checks = page.locator('input[type="checkbox"][aria-label]');
    await checks.nth(0).check();
    await checks.nth(1).check();
    await page.getByRole("button", { name: "Vidéo par lot (2)" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Traitement vidéo par lot")).toBeVisible();
    await dlg.locator("select").first().selectOption("extractAudio");
    await dlg.getByRole("button", { name: "Traiter 2 vidéo(s)" }).click();
    await expect.poll(async () => (await lastCall(page, "video.batchProcess"))?.input).toMatchObject({ action: "extractAudio", format: "mp3" });
    await expect.poll(async () => ((await lastCall(page, "video.batchProcess"))?.input as { assetIds?: string[] } | undefined)?.assetIds?.length ?? 0).toBe(2);
  });

  test("comparaison côte à côte et export ZIP multi-sélection", async ({ page }) => {
    await installMock(page, {
      route: "/library",
      assets: [img("ast_a", "Premier", "sha-a", { createdAt: 1000 }), img("ast_b", "Second", "sha-b", { createdAt: 2000 })],
    });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
    const checks = page.locator('input[type="checkbox"][aria-label]');
    await checks.nth(0).check();
    await checks.nth(1).check();
    await page.getByRole("button", { name: "Comparer" }).click();
    await expect(page.getByRole("dialog").getByText("Comparaison côte à côte")).toBeVisible();
    await page.getByRole("dialog").getByRole("button", { name: "Fermer" }).last().click();
    await page.getByRole("button", { name: "Exporter ZIP" }).click();
    await expect.poll(async () => (await lastCall(page, "library.exportZip"))?.input.assetIds).toHaveLength(2);
  });
});

test.describe("Agent, accessibilité, mémoire et automatisations 0.32", () => {
  test("reprend un run échoué, clone jusqu'à un message, règle taille/contraste et aide clavier", async ({ page }) => {
    await installMock(page, {
      route: "/agent",
      sessions: [{ id: "ses_fail", title: "Run échoué", kind: "main", createdAt: 1, updatedAt: 2 }],
      messages: { ses_fail: [{ id: 1, role: "user", content: "Objectif initial", createdAt: 1 }, { id: 2, role: "assistant", content: "Réponse partielle", createdAt: 2 }] },
      runs: { ses_fail: [{ id: "run_fail", sessionId: "ses_fail", goal: "Objectif initial", status: "failed", error: "Erreur réseau", steps: 1, hasCheckpoint: true, createdAt: 1 }] },
    });
    await page.goto("/");
    await expect(page.getByRole("button", { name: "Reprendre l'exécution" })).toBeVisible();
    await expect(page.getByText("Checkpoint disponible").first()).toBeVisible();
    await page.getByRole("button", { name: "Voir les étapes" }).first().click();
    await expect.poll(async () => (await lastCall(page, "agent.runSteps"))?.input.runId).toBe("run_fail");
    const stepsDlg = page.getByRole("dialog");
    await expect(stepsDlg.getByText("web_search")).toBeVisible();
    await stepsDlg.getByRole("button", { name: "Fermer" }).last().click();
    await clearCalls(page);
    await page.getByRole("button", { name: "Reprendre l'exécution" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.runResume"))?.input.runId).toBe("run_fail");
    await page.getByRole("button", { name: "Cloner la conversation jusqu'ici" }).first().click();
    await expect.poll(async () => (await lastCall(page, "agent.sessionFork"))?.input.messageId).toBe(1);
    await page.getByRole("button", { name: "Mode plan" }).click();
    await page.locator("#composer-input").fill("Organiser le lancement du produit");
    await page.getByRole("button", { name: "Envoyer" }).click();
    await expect.poll(async () => String((await lastCall(page, "agent.start"))?.input.prompt ?? "")).toContain("[Mode plan");

    await page.getByRole("button", { name: "Paramètres" }).click();
    await expect(page.getByRole("heading", { name: "Paramètres" })).toBeVisible();
    await page.getByLabel("Taille du texte de l'interface").selectOption("120");
    expect(await page.evaluate(() => localStorage.getItem("wroom.uiScale"))).toBe("120");
    await page.getByRole("switch", { name: "Contraste élevé" }).click();
    expect(await page.evaluate(() => document.documentElement.dataset.contrast)).toBe("high");
    await page.locator("body").click({ position: { x: 5, y: 5 } });
    await page.keyboard.press("?");
    await expect(page.getByRole("dialog").getByText("Raccourcis clavier et accessibilité")).toBeVisible();
    await expect(page.getByRole("dialog").getByText("Palette de commandes et recherche globale")).toBeVisible();
  });

  test("thème sombre appliqué instantanément et mémorisé", async ({ page }) => {
    await installMock(page, { route: "/settings/general" });
    await page.goto("/");
    await page.getByRole("radio", { name: "Sombre", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "settings.set"))?.input).toMatchObject({ key: "theme", value: "dark" });
    await expect.poll(async () => page.evaluate(() => document.documentElement.dataset.theme)).toBe("dark");
    await page.getByRole("radio", { name: "Clair", exact: true }).click();
    await expect.poll(async () => page.evaluate(() => document.documentElement.dataset.theme)).toBe("light");
  });

  test("routage intelligent : statut circuit breaker et stratégie persistée", async ({ page }) => {
    await installMock(page, { route: "/connectors" });
    await page.goto("/");
    await page.getByRole("radio", { name: /Navigateur, voix/ }).click();
    await expect(page.getByText("État du routage et circuit breaker")).toBeVisible();
    await page.locator("#set-routing").selectOption("cost");
    await clearCalls(page);
    await page.getByRole("button", { name: "Enregistrer" }).first().click();
    await expect.poll(async () => (await lastCall(page, "agent.settingsSet"))?.input).toMatchObject({ key: "modelRouting", value: "cost" });
  });

  test("mémoire V2 : recherche, export, nettoyage ; automatisation : test à blanc et historique", async ({ page }) => {
    await installMock(page, {
      route: "/connectors",
      memories: [{ id: 1, text: "Préférence : répondre en français", tags: "pref", ts: Date.now(), embedded: true }],
      workflows: [{ id: "wf_demo", name: "Veille matin", enabled: true, triggerKind: "interval", triggerConfig: { intervalMinutes: 60 }, prompt: "Résume les actualités", createdAt: 1, updatedAt: 1 }],
      audit: [{ id: 1, ts: Date.now(), kind: "workflow", tool: "wf_demo", status: "ok", result: "Exécution automatique réussie" }],
    });
    await page.goto("/");
    await page.getByRole("radio", { name: "Outils & skills" }).click();
    await expect(page.getByRole("heading", { name: "Mémoire long terme" })).toBeVisible();
    await page.getByLabel("Rechercher dans les souvenirs").fill("français");
    await page.getByRole("button", { name: "Rechercher", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "memory.search"))?.input.query).toBe("français");
    await expect(page.getByText(/recherche vectorielle \+ mots-clés/)).toBeVisible();
    await page.getByRole("button", { name: "Exporter", exact: true }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "memory.export")).toBe(true);
    await page.getByRole("button", { name: "Nettoyer", exact: true }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "memory.cleanup")).toBe(true);

    await page.getByRole("button", { name: "Automatisations" }).click();
    await expect(page.getByRole("heading", { name: "Automatisations" })).toBeVisible();
    await page.getByRole("button", { name: "Tester à blanc" }).click();
    const dry = page.getByRole("dialog");
    await expect(dry.getByText("Test à blanc — Veille matin")).toBeVisible();
    await expect(dry.getByText("Validation réussie")).toBeVisible();
    await dry.getByRole("button", { name: "Fermer" }).last().click();
    await page.getByRole("button", { name: "Historique" }).click();
    const hist = page.getByRole("dialog");
    await expect(hist.getByText("Historique des automatisations")).toBeVisible();
    await expect(hist.getByText("Exécution automatique réussie")).toBeVisible();
  });
});
