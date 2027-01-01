import { test, expect } from "@playwright/test";
import { installMock, clearCalls, lastCall } from "./helpers";

const now = Date.now();

const tasks = [
  {
    id: "gt_search", goalId: "goal_aube", title: "Rechercher les visuels Aube", prompt: "Lister les visuels Aube dans la Bibliothèque",
    dependsOn: [], status: "done", runId: "run_search", sessionId: "ses_aube", result: "3 visuels trouvés dans la Bibliothèque.",
    error: null, position: 0, createdAt: now - 300_000, updatedAt: now - 240_000,
  },
  {
    id: "gt_packshot", goalId: "goal_aube", title: "Générer le packshot Aube", prompt: "Créer un packshot doré et le retoucher au format Instagram",
    dependsOn: ["gt_search"], status: "todo", runId: null, sessionId: null, result: null,
    error: null, position: 1, createdAt: now - 300_000, updatedAt: now - 300_000,
  },
  {
    id: "gt_publish", goalId: "goal_aube", title: "Préparer la publication", prompt: "Rédiger la légende et demander accord avant publication",
    dependsOn: ["gt_packshot"], status: "todo", runId: null, sessionId: null, result: null,
    error: null, position: 2, createdAt: now - 300_000, updatedAt: now - 300_000,
  },
];

const goal = {
  id: "goal_aube", title: "Campagne Aube", description: "Lancer le packshot et préparer Instagram ce week-end.",
  status: "active", progress: 33, milestones: [{ text: "Visuel validé", done: false }],
  autonomy: "manual", orchestrating: false, tasks, createdAt: now - 400_000, updatedAt: now - 60_000,
};

const capability = {
  id: "cap_pub", tool: "library_publish", site: "instagram.com", label: "Publication Aube",
  maxUses: 3, used: 1, remaining: 2, expiresAt: now + 86_400_000, revokedAt: null,
  createdAt: now - 120_000, active: true, risk: "external", sensitive: true,
};

test.describe("Objectifs orchestrés & Sentinel (Sprint 2)", () => {
  test("affiche le plan DAG, orchestre, replanifie et gère les capacités Sentinel", async ({ page }) => {
    await installMock(page, { route: "/goals", goals: [goal], sentinelCapabilities: [capability] });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Objectifs" })).toBeVisible();
    const card = page.getByTestId("goal-card-goal_aube");
    await expect(card).toContainText("Campagne Aube");
    await expect(card).toContainText("1/3");
    const taskSearch = page.getByTestId("goal-task-gt_search");
    await expect(taskSearch).toContainText("Rechercher les visuels Aube");
    await expect(taskSearch).toContainText("Terminée");
    await taskSearch.getByText("Résultat", { exact: true }).click();
    await expect(taskSearch).toContainText("3 visuels trouvés dans la Bibliothèque.");
    const taskPackshot = page.getByTestId("goal-task-gt_packshot");
    await expect(taskPackshot).toContainText("Dépend de #1");
    await expect(taskPackshot.getByRole("button", { name: "Lancer" })).toBeVisible();
    await expect(page.getByTestId("goal-task-gt_publish").getByRole("button", { name: "Lancer" })).toHaveCount(0);

    // Orchestration automatique : choix du mode puis activation.
    await clearCalls(page);
    await card.getByRole("radio", { name: "Auto" }).click();
    await expect.poll(async () => (await lastCall(page, "goal.orchestrate"))?.input).toMatchObject({ id: "goal_aube", autonomy: "auto", orchestrating: false });
    await card.getByRole("button", { name: "Orchestrer" }).click();
    await expect.poll(async () => (await lastCall(page, "goal.orchestrate"))?.input).toMatchObject({ id: "goal_aube", autonomy: "auto", orchestrating: true });
    await expect(card.getByRole("button", { name: "Mettre en pause" })).toBeVisible();
    await expect(card).toContainText("Orchestration auto");
    await card.getByRole("button", { name: "Mettre en pause" }).click();
    await expect.poll(async () => (await lastCall(page, "goal.orchestrate"))?.input).toMatchObject({ id: "goal_aube", autonomy: "auto", orchestrating: false });

    // Replanification IA : le mock remplace le plan par trois tâches.
    await clearCalls(page);
    await card.getByRole("button", { name: "Replanifier avec l'IA" }).click();
    await expect.poll(async () => (await lastCall(page, "goal.plan"))?.input).toMatchObject({ id: "goal_aube" });
    await expect(card).toContainText("Rechercher les visuels existants");
    await expect(card).toContainText("Générer le packshot Aube");

    // Lancer la première tâche prête.
    await clearCalls(page);
    const firstReady = page.locator('[data-testid^="goal-task-"]').filter({ hasText: "Rechercher les visuels existants" });
    await firstReady.getByRole("button", { name: "Lancer" }).click();
    await expect.poll(async () => (await lastCall(page, "goal.taskRun"))?.input).toMatchObject({ id: expect.stringMatching(/^gt_e2e_/) });
    await expect(firstReady).toContainText("En cours");
    await expect(firstReady.getByRole("button", { name: "Ouvrir" })).toBeVisible();

    // Capacité Sentinel : création bornée puis révocation.
    const existingCap = page.getByTestId("sentinel-cap-cap_pub");
    await expect(existingCap).toContainText("Publication Aube");
    await expect(existingCap).toContainText("library_publish");
    await expect(existingCap).toContainText("instagram.com");
    await expect(existingCap).toContainText("1/3 utilisations");
    await expect(existingCap).toContainText("Externe");
    await page.getByRole("button", { name: "Nouvelle capacité" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByRole("heading", { name: "Nouvelle capacité Sentinel" })).toBeVisible();
    await dialog.getByLabel("Libellé").fill("Génération Aube");
    await dialog.getByLabel("Outil").selectOption("generate_image");
    await dialog.getByLabel("Site ou domaine").fill("instagram.com");
    await dialog.getByLabel("Quota d'utilisations").fill("4");
    await dialog.getByLabel("Validité").selectOption("168");
    await clearCalls(page);
    await dialog.getByRole("button", { name: "Créer la capacité" }).click();
    await expect.poll(async () => (await lastCall(page, "sentinel.create"))?.input).toMatchObject({ label: "Génération Aube", tool: "generate_image", site: "instagram.com", maxUses: 4, ttlHours: 168 });
    await expect(page.getByText("Génération Aube")).toBeVisible();
    await expect(page.getByText("0/4 utilisations")).toBeVisible();

    await clearCalls(page);
    await existingCap.getByRole("button", { name: "Révoquer" }).click();
    const confirm = page.getByRole("dialog");
    await expect(confirm.getByText("Révoquer cette capacité ?")).toBeVisible();
    await confirm.getByRole("button", { name: "Révoquer" }).click();
    await expect.poll(async () => (await lastCall(page, "sentinel.revoke"))?.input).toMatchObject({ id: "cap_pub" });
    await expect(page.getByTestId("sentinel-cap-cap_pub")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Capacités inactives (1)" })).toBeVisible();
  });

  test("modifie le plan de tâches dans l'éditeur puis l'enregistre", async ({ page }) => {
    await installMock(page, { route: "/goals", goals: [goal], sentinelCapabilities: [capability] });
    await page.goto("/");
    const card = page.getByTestId("goal-card-goal_aube");
    await card.getByRole("button", { name: "Modifier le plan" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByRole("heading", { name: "Plan de tâches" })).toBeVisible();
    await dialog.getByLabel("Titre").first().fill("Rechercher les visuels Aube (v2)");
    await dialog.getByRole("button", { name: "Ajouter une tâche" }).click();
    const titles = dialog.getByLabel("Titre");
    await titles.last().fill("Archiver les visuels validés");
    await dialog.getByLabel("Instructions pour l'agent").last().fill("Créer une collection Aube dans la Bibliothèque");
    await dialog.getByTestId("plan-task-3").getByRole("checkbox", { name: /#1 Rechercher les visuels Aube \(v2\)/ }).check();
    await clearCalls(page);
    await dialog.getByRole("button", { name: "Enregistrer le plan" }).click();
    await expect.poll(async () => (await lastCall(page, "goal.tasksSet"))?.input).toMatchObject({
      id: "goal_aube",
      tasks: [
        { title: "Rechercher les visuels Aube (v2)" },
        { title: "Générer le packshot Aube" },
        { title: "Préparer la publication" },
        { title: "Archiver les visuels validés", prompt: "Créer une collection Aube dans la Bibliothèque", dependsOn: [0] },
      ],
    });
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });
});
