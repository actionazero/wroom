import { test, expect } from "@playwright/test";
import { installMock, calls, clearCalls, emitted, lastCall } from "./helpers";

const now = Date.now();
const asset = {
  id: "ast_aube", jobId: "job_aube", batchId: null, kind: "image", prompt: "Packshot parfum Aube — lumière dorée",
  site: "muse", path: "/home/test/Pictures/Wroom/2027/01/aube.jpg", sha256: "sha-aube", mime: "image/jpeg",
  width: 1024, height: 1024, durationMs: null, bytes: 1_240_000, favorite: true, trashedAt: null, missing: false,
  accountAlias: null, parentAssetId: null, chainId: null, stepIndex: null, sourceStatus: null, sourceOwnerId: null,
  sourceVia: null, tags: ["packshot"], collectionId: null, createdAt: now - 60_000, rev: 1,
};

const sessions = [
  { id: "ses_aube", title: "Campagne Aube", kind: "main", project: "Campagne Aube", tags: "meta, visuel", createdAt: now - 600_000, updatedAt: now - 10_000 },
];

const runs = {
  ses_aube: [
    {
      id: "run_active", sessionId: "ses_aube", goal: "Génère un visuel Aube, retouche-le et prépare la publication", status: "running",
      source: "desktop", providerId: "openrouter", model: "google/gemini-3.5-flash-lite", steps: 2, tokens: 1450,
      createdAt: now - 95_000, endedAt: null,
      plan: { steps: ["Rechercher les visuels Aube", "Générer le packshot", "Publier après accord"], current: 1 },
    },
    {
      id: "run_done", sessionId: "ses_aube", goal: "Analyser les performances Meta Ads de la semaine", status: "completed",
      source: "desktop", providerId: "ollama", model: "gemma4:e2b", steps: 4, tokens: 2100, result: "CTR 2,43 % · 3 120 clics · 184,20 € dépensés. Le suivi est prêt.",
      createdAt: now - 3_600_000, endedAt: now - 3_540_000,
    },
    {
      id: "run_failed", sessionId: "ses_aube", goal: "Publier le post Facebook", status: "failed",
      source: "desktop", providerId: "ollama", model: "gemma4:e2b", steps: 1, tokens: 320, error: "Jeton Meta expiré.",
      createdAt: now - 7_200_000, endedAt: now - 7_190_000,
    },
  ],
};

test.describe("Mission Control & Inbox (Sprint 1)", () => {
  test("affiche les missions actives, l'inbox et résout approbation, arrêt et suggestion", async ({ page }) => {
    await installMock(page, {
      route: "/mission",
      sessions,
      runs,
      assets: [asset],
      approvals: [
        { id: "apr_mission", tool: "library_publish", arguments: { asset_id: "ast_aube", target: "instagram", caption: "Aube — première lumière" }, taskId: "run_active", site: "instagram.com", createdAt: now - 5_000 },
      ],
      ideas: [{ id: "idea_story", title: "Décliner Aube en Story", description: "Créer une version 9:16 pour Instagram avec le packshot et une accroche courte.", status: "new", source: "agent", createdAt: now - 60_000, updatedAt: now - 60_000 }],
      browserStatus: { running: true, paused: false, port: 9333, binary: "chromium", url: "https://www.instagram.com/", title: "Instagram" },
    });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Mission Control" })).toBeVisible();
    await expect(page.getByTestId("mission-kpi-Missions actives")).toContainText("1");
    await expect(page.getByTestId("mission-kpi-Approbations")).toContainText("1");
    await expect(page.getByText("Navigateur piloté actif")).toBeVisible();

    // Mission active : plan coché, outil, boutons d'action.
    const run = page.getByTestId("mission-run-run_active");
    await expect(run).toContainText("Campagne Aube");
    await expect(run).toContainText("Générer le packshot");
    await expect(run).toContainText("Publier après accord");
    await expect(run.getByRole("button", { name: "Arrêter" })).toBeVisible();
    await expect(run.getByRole("button", { name: "Ouvrir" })).toBeVisible();

    // Inbox : approbation actionnable avec portée « Pour cette tâche ».
    const approvalCard = page.getByTestId("mission-approval-apr_mission");
    await expect(approvalCard).toContainText("Approbation requise");
    await expect(approvalCard).toContainText("Publier un média");
    await expect(approvalCard).toContainText("library_publish");
    await expect(approvalCard).toContainText("instagram.com");
    await expect(approvalCard).toContainText('"asset_id": "ast_aube"');
    await clearCalls(page);
    await approvalCard.getByRole("button", { name: "Pour cette tâche" }).click();
    await expect.poll(async () => (await lastCall(page, "computer.resolveApproval"))?.input).toMatchObject({ id: "apr_mission", allow: true, scope: "task" });
    await expect(page.getByTestId("mission-approval-apr_mission")).toHaveCount(0);

    // Arrêt d'une mission en cours.
    await clearCalls(page);
    await run.getByRole("button", { name: "Arrêter" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.cancel"))?.input).toMatchObject({ runId: "run_active" });
    await expect(page.getByText("Aucune mission en cours")).toBeVisible();

    // Suggestion : préremplit le Studio Agent sans envoyer automatiquement.
    const suggestion = page.getByTestId("mission-suggestion-idea_story");
    await expect(suggestion).toContainText("Décliner Aube en Story");
    await clearCalls(page);
    await suggestion.getByRole("button", { name: "Confier à l'agent" }).click();
    await expect(page.getByRole("radio", { name: "Agent" })).toHaveAttribute("aria-checked", "true");
    await expect(page.locator("#composer-input")).toHaveValue(/Décliner Aube en Story/);
    expect((await calls(page)).some((c) => c.command === "agent.start")).toBe(false);
  });

  test("ouvre un résultat dans l'Agent et un média dans la Bibliothèque", async ({ page }) => {
    await installMock(page, { route: "/mission", sessions, runs, assets: [asset], approvals: [], ideas: [] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Mission Control" })).toBeVisible();

    // Inbox : résultat terminé et alerte d'échec.
    await expect(page.getByTestId("mission-inbox-run:run_done")).toContainText("CTR 2,43 %");
    await expect(page.getByTestId("mission-inbox-run:run_failed")).toContainText("Jeton Meta expiré");
    await page.getByTestId("mission-inbox-run:run_done").getByRole("button", { name: "Voir le résultat" }).click();
    await expect(page.getByRole("radio", { name: "Agent" })).toHaveAttribute("aria-checked", "true");

    // Retour Mission : clic sur un média récent → visionneuse de la Bibliothèque.
    await page.getByRole("button", { name: "Mission", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Mission Control" })).toBeVisible();
    await page.getByRole("button", { name: /Image : Packshot parfum Aube/ }).click();
    const viewer = page.getByRole("dialog", { name: "Agrandir" });
    await expect(viewer).toBeVisible();
    await expect(viewer.getByText("Packshot parfum Aube — lumière dorée")).toBeVisible();
    await expect(viewer.getByRole("button", { name: "Publier (Instagram / Facebook)" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("heading", { name: "Bibliothèque" })).toBeVisible();
  });


  test("une approbation de génération d'image affiche le libellé média et l'avertissement de crédits", async ({ page }) => {
    await installMock(page, { route: "/studio" });
    await page.goto("/");
    await expect(page.locator("#composer-input")).toBeVisible();
    await emitted(page, "agent.approval", { id: "apr_img", kind: "agent", tool: "generate_image", arguments: { prompt: "Packshot Aube sur pierre claire" }, taskId: "run_img", site: null });
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("Approbation d'outil")).toBeVisible();
    await expect(dlg).toContainText("Générer une image");
    await expect(dlg).toContainText("generate_image");
    await expect(dlg.getByText(/des crédits peuvent être consommés/)).toBeVisible();
    await expect(dlg.getByTestId("computer-approval-args")).toContainText("Packshot Aube sur pierre claire");
    await clearCalls(page);
    await dlg.getByRole("button", { name: "Une fois" }).click();
    await expect.poll(async () => (await lastCall(page, "computer.resolveApproval"))?.input).toMatchObject({ id: "apr_img", allow: true, scope: "once" });
  });

  test("état vide : aucune mission, inbox vide et actions rapides préremplies", async ({ page }) => {
    await installMock(page, { route: "/mission", sessions: [], runs: {}, assets: [], approvals: [], ideas: [] });
    await page.goto("/");
    await expect(page.getByText("Aucune mission en cours")).toBeVisible();
    await expect(page.getByText("Inbox vide")).toBeVisible();
    await expect(page.getByText("Aucun média dans la Bibliothèque.")).toBeVisible();
    await page.getByRole("button", { name: /Créer une campagne visuelle/ }).click();
    await expect(page.getByRole("radio", { name: "Agent" })).toHaveAttribute("aria-checked", "true");
    await expect(page.locator("#composer-input")).toHaveValue(/Crée un visuel de campagne/);
  });
});
