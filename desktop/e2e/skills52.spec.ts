import { test, expect } from "@playwright/test";
import { installMock, clearCalls, lastCall } from "./helpers";

const now = Date.now();
const skills = [
  {
    id: "skl_auto", name: "proc_packshot_aube", description: "Procédure apprise automatiquement — Campagne Aube",
    language: "procedure",
    code: "## Objectif\nGénérer le packshot Aube et préparer la publication.\n\n## Étapes\n1. Rechercher un visuel existant.\n2. Générer et retoucher au format Instagram.\n3. Demander l'accord avant publication.",
    enabled: true, source: "auto", sourceRunId: "run_packshot", usageCount: 4, successCount: 3, failureCount: 1,
    lastUsedAt: now - 60_000, version: 2, createdAt: now - 300_000, updatedAt: now - 60_000,
  },
  {
    id: "skl_manual", name: "script_export", description: "Export manuel d'un rapport", language: "bash", code: "echo ok",
    enabled: true, source: "manual", sourceRunId: null, usageCount: 0, successCount: 0, failureCount: 0,
    lastUsedAt: null, version: 1, createdAt: now - 500_000, updatedAt: now - 500_000,
  },
  {
    id: "skl_off", name: "proc_veille", description: "Veille marché hebdomadaire", language: "procedure",
    code: "## Veille\n1. Collecter les tendances.", enabled: false, source: "learned", sourceRunId: "run_veille",
    usageCount: 2, successCount: 1, failureCount: 1, lastUsedAt: now - 120_000, version: 1,
    createdAt: now - 400_000, updatedAt: now - 120_000,
  },
];

test.describe("Compétences V2 & apprentissage continu (Sprint 3)", () => {
  test("gère les compétences apprises, le détail, l'activation et l'apprentissage auto", async ({ page }) => {
    await installMock(page, { route: "/connectors/tools", skills });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Compétences & outils personnalisés" })).toBeVisible();
    const autoRow = page.getByTestId("skill-row-skl_auto");
    await expect(autoRow).toContainText("skill_proc_packshot_aube");
    await expect(autoRow).toContainText("Auto");
    await expect(autoRow).toContainText("v2");
    await expect(autoRow).toContainText("Utilisée 4 fois · 75% de réussite");
    await expect(page.getByTestId("skill-row-skl_manual")).toContainText("Jamais utilisée");
    await expect(page.getByTestId("skill-row-skl_off")).toContainText("Apprise");
    const autoSwitch = page.getByRole("switch", { name: "Apprentissage automatique des procédures" });
    await expect(autoSwitch).toHaveAttribute("aria-checked", "true");

    // Détail d'une procédure.
    await autoRow.getByRole("button", { name: "Voir" }).click();
    const dlg = page.getByRole("dialog");
    await expect(dlg.getByText("skill_proc_packshot_aube")).toBeVisible();
    await expect(dlg.getByText("Procédure réutilisable")).toBeVisible();
    await expect(dlg.locator("pre")).toContainText("Demander l'accord avant publication.");
    await dlg.getByRole("button", { name: "Fermer" }).last().click();
    await expect(page.getByRole("dialog")).toHaveCount(0);

    // Activation d'une compétence désactivée.
    const offRow = page.getByTestId("skill-row-skl_off");
    await clearCalls(page);
    await offRow.getByRole("switch", { name: "Compétence activée" }).click();
    await expect.poll(async () => (await lastCall(page, "skill.toggle"))?.input).toMatchObject({ id: "skl_off", enabled: true });

    // Coupure de l'apprentissage automatique.
    await clearCalls(page);
    await autoSwitch.click();
    await expect.poll(async () => (await lastCall(page, "agent.settingsSet"))?.input).toMatchObject({ key: "autoLearnSkills", value: false });
    await expect(autoSwitch).toHaveAttribute("aria-checked", "false");
  });

  test("une compétence apprise dans Mission ouvre directement Connecteurs › Outils & skills", async ({ page }) => {
    await installMock(page, { route: "/mission", skills: [skills[0]!] });
    await page.goto("/");
    const card = page.getByTestId("mission-skill-skl_auto");
    await expect(card).toBeVisible();
    await expect(card).toContainText("Compétence apprise");
    await expect(card).toContainText("proc_packshot_aube");
    await expect(card).toContainText("v2 · Auto");
    await card.getByRole("button", { name: "Voir les compétences" }).click();
    await expect(page.getByRole("heading", { name: "Compétences & outils personnalisés" })).toBeVisible();
    await expect(page.getByTestId("skill-row-skl_auto")).toBeVisible();
  });
});
