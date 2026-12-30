import { test, expect } from "@playwright/test";
import { installMock, calls, clearCalls, lastCall } from "./helpers";

test.describe("Palette de commandes et accessibilité", () => {
  test("Ctrl+K ouvre la palette, exécute des commandes et navigue au clavier", async ({ page }) => {
    await installMock(page, { route: "/studio" });
    await page.goto("/");
    await expect(page.locator("#composer-input")).toBeVisible();
    // Lien d'évitement accessible.
    const skip = page.locator('a[href="#main"]');
    await expect(skip).toHaveCount(1);
    await skip.focus();
    await expect(skip).toBeFocused();
    await expect(skip).toContainText("Aller au contenu principal");

    await page.keyboard.press("Control+k");
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Recherche globale")).toBeVisible();
    const input = dlg.getByLabel("Recherche globale");
    await input.press("ArrowDown");
    await input.press("ArrowUp");
    await input.fill("Diagnostics");
    await input.press("Enter");
    await expect(page.getByRole("heading", { name: "Diagnostics" })).toBeVisible();

    await page.keyboard.press("Control+k");
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);

    await clearCalls(page);
    await page.getByRole("button", { name: "Recherche globale" }).click();
    const input2 = page.getByRole("dialog").getByLabel("Recherche globale");
    await input2.fill("Créer une sauvegarde");
    await input2.press("Enter");
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.backupCreate")).toBe(true);
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });
});

test.describe("Diagnostics", () => {
  test("affiche la santé, exécute l'auto-test, récupération de clés, historique workspace et points d'ancrage", async ({ page }) => {
    await installMock(page, { route: "/diagnostics", audit: [{ id: 1, ts: Date.now(), kind: "tool", tool: "web_fetch", status: "ok", result: "ok" }] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Diagnostics" })).toBeVisible();
    await expect(page.getByText("Service et composants")).toBeVisible();
    await expect(page.getByText("Opérationnel")).toBeVisible();
    await expect(page.getByText("Actif (PID 1235)")).toBeVisible();
    await expect(page.getByText("SQLCipher AES-256")).toBeVisible();

    await clearCalls(page);
    await page.getByRole("button", { name: "Lancer l'auto-test" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "diagnostics.selfTest")).toBe(true);
    await expect(page.getByText("Résultats de l'auto-test")).toBeVisible();
    await expect(page.getByText("Tout est prêt")).toBeVisible();

    // Export et import d'une clé de récupération chiffrée.
    const passInputs = page.locator('input[type="password"]');
    await passInputs.first().fill("recuperation-123");
    await page.getByRole("button", { name: "Exporter une clé de récupération" }).click();
    await expect.poll(async () => (await lastCall(page, "vault.exportRecovery"))?.input.passphrase).toBe("recuperation-123");
    await expect(page.getByText(/wroom-recovery-e2e\.wroom/).first()).toBeVisible();
    await page.locator("textarea").first().fill("WROOM-RECOVERY-1:mockblob");
    await passInputs.last().fill("recuperation-123");
    await page.getByRole("button", { name: "Restaurer les clés" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "vault.importRecovery" && c.input.blob === "WROOM-RECOVERY-1:mockblob")).toBe(true);

    // Workspace : versions, diff et restauration.
    await clearCalls(page);
    await page.getByRole("button", { name: /docs\/note\.txt/ }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "workspace.history" && c.input.path === "docs/note.txt")).toBe(true);
    await page.getByRole("button", { name: /Version 2/ }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "workspace.diff")).toBe(true);
    await expect(page.getByText("Différences")).toBeVisible();
    await expect(page.getByText("+nouvelle ligne")).toBeVisible();
    await page.getByRole("button", { name: "Restaurer", exact: true }).first().click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "workspace.restoreVersion" && c.input.path === "docs/note.txt")).toBe(true);

    // Point d'ancrage d'audit, export d'usage et réparation depuis sauvegarde.
    await clearCalls(page);
    await page.getByRole("button", { name: "Créer un point d'ancrage d'audit" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.auditCheckpoint")).toBe(true);
    await page.getByRole("button", { name: "Usage CSV" }).click();
    await expect.poll(async () => (await lastCall(page, "usage.export"))?.input.format).toBe("csv");
    await page.getByRole("button", { name: "Réparer agent.db depuis la dernière sauvegarde valide" }).click();
    const confirm = page.getByRole("dialog");
    await expect(confirm.getByText(/La base actuelle sera déplacée/)).toBeVisible();
    await clearCalls(page);
    await confirm.getByRole("button", { name: "Réparer", exact: true }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.backupAutoRepair")).toBe(true);
  });
});

test.describe("Timeline vidéo", () => {
  test("undo/redo, réordonnancement, vignettes de keyframes et mixage multi-pistes audio", async ({ page }) => {
    const now = Date.now();
    await installMock(page, {
      route: "/library",
      assets: [{
        id: "ast_video_e2e", jobId: "job_e2e_1", kind: "video", prompt: "Vidéo test timeline", site: "muse",
        createdAt: now, updatedAt: now, favorite: false, trashedAt: null, missing: false,
        width: 1280, height: 720, durationMs: 8000, bytes: 5000, mime: "video/mp4", path: "/tmp/e2e.mp4", rev: 1,
      }],
    });
    await page.goto("/");
    await page.getByRole("button", { name: /Vidéo: Vidéo test timeline/ }).click();
    await page.getByRole("button", { name: "Timeline multi-scènes" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Timeline vidéo (segments, transitions, audio, images clés)")).toBeVisible();
    await dlg.getByRole("button", { name: "Ajouter un segment" }).click();
    await expect(dlg.getByText("Segment 2")).toBeVisible();
    await dlg.getByRole("button", { name: "Annuler" }).first().click();
    await expect(dlg.getByText("Segment 2")).toHaveCount(0);
    await dlg.getByRole("button", { name: "Rétablir" }).click();
    await expect(dlg.getByText("Segment 2")).toBeVisible();
    await dlg.locator('button[aria-label="Segment précédent"]').last().click();
    await clearCalls(page);
    await dlg.getByRole("button", { name: "Générer les vignettes" }).click();
    await expect.poll(async () => (await lastCall(page, "video.frames"))?.input.times).toEqual([0.5, 1, 2]);
    await dlg.locator('textarea[placeholder^="uploads/"]').fill("uploads/musique.mp3\nuploads/voix.mp3");
    await dlg.getByRole("button", { name: "Créer le montage" }).click();
    await expect.poll(async () => (await lastCall(page, "video.timeline"))?.input.audioPaths).toEqual(["uploads/musique.mp3", "uploads/voix.mp3"]);
  });
});

test.describe("Storyboard éditable et Activity", () => {
  test("modifie, réordonne et ajoute des scènes avant lancement puis exporte l'activité", async ({ page }) => {
    await installMock(page, { route: "/studio" });
    await page.goto("/");
    await page.getByRole("button", { name: "Storyboard" }).click();
    const dlg = page.getByRole("dialog");
    await dlg.locator("textarea").fill("Un robot explore une forêt");
    await dlg.locator("select").selectOption("2");
    await dlg.getByRole("button", { name: "Planifier les scènes" }).click();
    await expect(dlg.getByText("Scène 1 :")).toBeVisible();
    await dlg.getByLabel("Titre de la scène 1").fill("Ouverture modifiée");
    await dlg.getByLabel("Prompt de la scène 1").fill("Plan large sur le robot dans la forêt");
    await dlg.getByLabel("Durée de la scène 1").fill("8");
    await dlg.getByRole("button", { name: "Ajouter une scène" }).click();
    await expect(dlg.getByLabel("Titre de la scène 3")).toBeVisible();
    await dlg.getByRole("button", { name: "Descendre" }).first().click();
    await expect(dlg.getByLabel("Titre de la scène 1")).toHaveValue("Scène 2");
    await clearCalls(page);
    await dlg.getByRole("button", { name: "Lancer les 3 scènes" }).click();
    await expect.poll(async () => (await calls(page)).filter((c) => c.command === "job.create").length).toBe(3);
    const jobs = (await calls(page)).filter((c) => c.command === "job.create");
    expect(jobs.some((j) => j.input.prompt === "Plan large sur le robot dans la forêt" && j.input.durationS === 8)).toBe(true);
  });

  test("Activity exporte un point d'ancrage et l'usage", async ({ page }) => {
    const now = Date.now();
    await installMock(page, { route: "/activity", audit: [{ id: 1, ts: now, kind: "tool", tool: "web_fetch", decision: "allowed", status: "ok", result: "Résumé", durationMs: 12 }] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Activité" })).toBeVisible();
    await clearCalls(page);
    await page.getByRole("button", { name: "Point d'ancrage" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.auditCheckpoint")).toBe(true);
    await page.getByRole("button", { name: "Usage JSON" }).click();
    await expect.poll(async () => (await lastCall(page, "usage.export"))?.input.format).toBe("json");
    await page.getByRole("button", { name: "Usage CSV" }).click();
    await expect.poll(async () => (await lastCall(page, "usage.export"))?.input.format).toBe("csv");
  });
});
