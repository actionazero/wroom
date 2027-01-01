import { test, expect } from "@playwright/test";
import { installMock, clearCalls, lastCall } from "./helpers";

const now = Date.now();
const profiles = [
  {
    id: "prof_research", name: "Chercheur", role: "Recherche & synthèse",
    instructions: "Croise les sources et cite les URLs.",
    providerId: "openrouter", model: "google/gemini-3.5-flash-lite",
    tools: ["web_search", "web_fetch", "read_file"], maxSteps: 16, color: "#3b82f6",
    enabled: true, createdAt: now - 100000, updatedAt: now - 100000,
  },
  {
    id: "prof_writer", name: "Rédacteur", role: "Rédaction & contenus",
    instructions: "Structure et relis avant de rendre.",
    providerId: null, model: null, tools: [], maxSteps: 12, color: "#8b5cf6",
    enabled: false, createdAt: now - 90000, updatedAt: now - 90000,
  },
];
const goal = {
  id: "goal_aube", title: "Campagne Aube", description: "Packshot et publication Instagram.",
  status: "active", progress: 0, milestones: [], autonomy: "auto", orchestrating: false,
  createdAt: now - 200000, updatedAt: now - 50000,
  tasks: [
    { id: "gt_research", goalId: "goal_aube", title: "Rechercher les visuels Aube", prompt: "Lister les visuels existants", dependsOn: [], agentId: "prof_research", status: "todo", runId: null, sessionId: null, result: null, error: null, position: 0, createdAt: now, updatedAt: now },
    { id: "gt_write", goalId: "goal_aube", title: "Rédiger la légende", prompt: "Préparer une légende Instagram", dependsOn: ["gt_research"], agentId: null, status: "todo", runId: null, sessionId: null, result: null, error: null, position: 1, createdAt: now, updatedAt: now },
  ],
};

test.describe("Équipe d'agents spécialisés & parallélisme (Sprint 4)", () => {
  test("gère les profils, crée depuis un modèle prédéfini et assigne une tâche", async ({ page }) => {
    await installMock(page, { route: "/goals", goals: [goal], sentinelCapabilities: [], agentProfiles: profiles });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Équipe d'agents" })).toBeVisible();
    const research = page.getByTestId("agent-profile-prof_research");
    await expect(research).toContainText("Chercheur");
    await expect(research).toContainText("Recherche & synthèse");
    await expect(research).toContainText("openrouter · google/gemini-3.5-flash-lite");
    await expect(research).toContainText("3 outil(s) autorisé(s)");
    const writer = page.getByTestId("agent-profile-prof_writer");
    await expect(writer).toContainText("Rédacteur");
    await expect(writer).toContainText("Tous les outils");
    await expect(page.getByTestId("goal-task-gt_research")).toContainText("Chercheur");

    // Activation d'un profil désactivé.
    await clearCalls(page);
    await writer.getByRole("switch", { name: "Profil actif" }).click();
    await expect.poll(async () => (await lastCall(page, "agentProfile.toggle"))?.input).toMatchObject({ id: "prof_writer", enabled: true });
    await expect(writer.getByRole("switch", { name: "Profil actif" })).toHaveAttribute("aria-checked", "true");

    // Création depuis le modèle prédéfini Analyste.
    await page.getByRole("button", { name: "Nouveau profil" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByRole("heading", { name: "Nouveau profil d'agent" })).toBeVisible();
    await dialog.getByRole("button", { name: "Analyste" }).click();
    await expect(dialog.getByLabel("Nom du profil")).toHaveValue("Analyste");
    await expect(dialog.getByLabel("Rôle")).toHaveValue("Analyse & chiffres");
    await expect(dialog.getByLabel("Étapes max")).toHaveValue("12");
    await dialog.getByLabel("Nom du profil").fill("Analyste Aube");
    await clearCalls(page);
    await dialog.getByRole("button", { name: "Créer le profil" }).click();
    await expect.poll(async () => (await lastCall(page, "agentProfile.save"))?.input).toMatchObject({
      name: "Analyste Aube", role: "Analyse & chiffres", maxSteps: 12, color: "#2bb673", enabled: true,
    });
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByText("Analyste Aube")).toBeVisible();

    // Assignation d'une tâche dans l'éditeur de plan.
    await page.getByTestId("goal-card-goal_aube").getByRole("button", { name: "Modifier le plan" }).click();
    const plan = page.getByRole("dialog");
    const selects = plan.getByLabel("Agent assigné");
    await expect(selects.first()).toHaveValue("prof_research");
    await selects.nth(1).selectOption("prof_writer");
    await clearCalls(page);
    await plan.getByRole("button", { name: "Enregistrer le plan" }).click();
    await expect.poll(async () => (await lastCall(page, "goal.tasksSet"))?.input).toMatchObject({
      id: "goal_aube",
      tasks: [
        { title: "Rechercher les visuels Aube", agentId: "prof_research" },
        { title: "Rédiger la légende", agentId: "prof_writer" },
      ],
    });
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.getByTestId("goal-card-goal_aube")).toContainText("Rédacteur");
  });

  test("supprime un profil et affiche le profil sur une mission active", async ({ page }) => {
    await installMock(page, {
      route: "/goals",
      goals: [goal],
      agentProfiles: profiles,
      sessions: [{ id: "ses_aube", title: "Campagne Aube", kind: "main", createdAt: now - 60000, updatedAt: now }],
      runs: { ses_aube: [{ id: "run_team", sessionId: "ses_aube", goal: "Rechercher les visuels Aube", status: "running", agentId: "prof_research", steps: 1, tokens: 120, createdAt: now - 30000, endedAt: null }] },
    });
    await page.goto("/");
    const writer = page.getByTestId("agent-profile-prof_writer");
    await writer.getByRole("button", { name: "Supprimer" }).click();
    const confirm = page.getByRole("dialog");
    await expect(confirm.getByText("Supprimer ce profil d'agent ?")).toBeVisible();
    await clearCalls(page);
    await confirm.getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await lastCall(page, "agentProfile.delete"))?.input).toMatchObject({ id: "prof_writer" });
    await expect(page.getByTestId("agent-profile-prof_writer")).toHaveCount(0);

    // La mission active affiche le profil Chercheur.
    await page.getByRole("button", { name: "Mission", exact: true }).click();
    const run = page.getByTestId("mission-run-run_team");
    await expect(run).toBeVisible();
    await expect(run).toContainText("Chercheur");
  });
});
