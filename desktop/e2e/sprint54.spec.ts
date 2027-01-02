import { test, expect } from "@playwright/test";
import { installMock, clearCalls, lastCall } from "./helpers";

const now = Date.now();
const profiles = [
  { id: "prof_research", name: "Chercheur", role: "Recherche & synthèse", instructions: "Cite les sources.", providerId: "openrouter", model: "model-x", tools: ["web_search"], maxSteps: 16, color: "#3b82f6", enabled: true, createdAt: now, updatedAt: now },
];
const evalCases = [
  { id: "case_1", name: "Recherche Aube", prompt: "Cherche les visuels Aube", expectTools: ["web_search"], forbidTools: ["run_shell"], expectText: "packshot", profileId: "prof_research", providerId: null, model: null, enabled: true, createdAt: now, updatedAt: now },
  { id: "case_2", name: "Scénario en pause", prompt: "Autre mission", expectTools: [], forbidTools: [], expectText: "", profileId: null, providerId: null, model: null, enabled: false, createdAt: now, updatedAt: now },
];
const evalResults = [
  { id: "evr_1", caseId: "case_1", caseName: "Recherche Aube", runId: "run_eval_old", sessionId: "ses_eval_old", profileId: "prof_research", providerId: null, model: "model-x", status: "completed", passed: true, checks: [{ name: "completed", ok: true, detail: "Exécution terminée" }, { name: "tool:web_search", ok: true, detail: "Outil appelé" }], error: null, tokens: 640, costUsd: 0.0024, durationMs: 1800, createdAt: now - 60000, endedAt: now - 58200 },
];

test.describe("Évaluations, rejeu & briefing audio (Sprint 5)", () => {
  test("affiche les scénarios, lance une évaluation, en crée un et rejoue un résultat", async ({ page }) => {
    await installMock(page, { route: "/activity/evaluations", evalCases, evalResults, agentProfiles: profiles });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Scénarios d'évaluation" })).toBeVisible();
    await expect(page.getByTestId("eval-kpi-Taux de réussite")).toContainText("100%");
    await expect(page.getByTestId("eval-kpi-Scénarios actifs")).toContainText("1/2");
    const case1 = page.getByTestId("eval-case-case_1");
    await expect(case1).toContainText("Recherche Aube");
    await expect(case1).toContainText("Chercheur");
    await expect(case1).toContainText("+ web_search");
    await expect(case1).toContainText("− run_shell");
    const result = page.getByTestId("eval-result-evr_1");
    await expect(result).toContainText("Réussi");
    await expect(result).toContainText("tool:web_search");
    await expect(result).toContainText("640 tokens");

    // Lancement d'un scénario → nouveau résultat.
    await clearCalls(page);
    await case1.getByRole("button", { name: "Lancer" }).click();
    await expect.poll(async () => (await lastCall(page, "eval.runCase"))?.input).toMatchObject({ id: "case_1" });
    await expect(page.locator('[data-testid^="eval-result-"]')).toHaveCount(2);

    // Création d'un scénario.
    await page.getByRole("button", { name: "Nouveau scénario" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByRole("heading", { name: "Nouveau scénario d'évaluation" })).toBeVisible();
    await dlg.getByLabel("Nom du scénario").fill("Synthèse fichier");
    await dlg.getByLabel("Prompt exécuté par l'agent").fill("Analyse le fichier et résume-le");
    await dlg.getByLabel("Outils attendus (séparés par des virgules)").fill("read_file, web_search");
    await dlg.getByLabel("Outils interdits (optionnel)").fill("run_shell");
    await dlg.getByLabel("Texte attendu dans la réponse (optionnel)").fill("rapport");
    await dlg.getByLabel("Profil d'agent (optionnel)").selectOption("prof_research");
    await clearCalls(page);
    await dlg.getByRole("button", { name: "Créer le scénario" }).click();
    await expect.poll(async () => (await lastCall(page, "eval.caseSave"))?.input).toMatchObject({
      name: "Synthèse fichier", prompt: "Analyse le fichier et résume-le",
      expectTools: ["read_file", "web_search"], forbidTools: ["run_shell"], expectText: "rapport", profileId: "prof_research", enabled: true,
    });
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByText("Synthèse fichier")).toBeVisible();

    // Rejeu d'un résultat → exécution relancée et ouverture dans le Studio Agent.
    await clearCalls(page);
    await page.getByTestId("eval-result-evr_1").getByRole("button", { name: "Rejouer" }).click();
    await expect.poll(async () => (await lastCall(page, "eval.replayRun"))?.input).toMatchObject({ runId: "run_eval_old" });
    await expect(page.locator("#composer-input")).toBeVisible();
  });

  test("génère un briefing audio depuis Mission Control", async ({ page }) => {
    await installMock(page, { route: "/mission", sessions: [], runs: {}, approvals: [], ideas: [] });
    await page.goto("/");
    await expect(page.getByRole("button", { name: /Briefing audio/ })).toBeVisible();
    await clearCalls(page);
    await page.getByRole("button", { name: /Briefing audio/ }).click();
    await expect.poll(async () => (await lastCall(page, "audio.briefing"))?.input).toMatchObject({ topic: "" });
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByRole("heading", { name: "Briefing audio", level: 2 })).toBeVisible();
    await expect(dlg.getByText(/Deux objectifs sont actifs/)).toBeVisible();
    await expect(dlg.getByLabel("Lecture du briefing audio")).toBeVisible();
    await expect(dlg).toContainText("espeak");
    await dlg.getByRole("button", { name: "Fermer" }).last().click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });
});
