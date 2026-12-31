import { test, expect } from "@playwright/test";
import { installMock, calls, clearCalls, emitted, lastCall } from "./helpers";

test.describe("Studio", () => {
  test("génère une image puis une vidéo et affiche les jobs dans la timeline", async ({ page }) => {
    await installMock(page, { route: "/studio" });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: /Qu’aimeriez-vous créer aujourd’hui/ })).toBeVisible();
    await page.locator("#composer-input").fill("Un chat sur un toit");
    await page.getByRole("button", { name: "Envoyer (Entrer)" }).click();
    await expect.poll(async () => (await lastCall(page, "job.create"))?.input.prompt).toBe("Un chat sur un toit");
    await expect(page.getByText("Un chat sur un toit").first()).toBeVisible();

    await page.getByRole("radio", { name: "Video" }).click();
    await expect(page.getByRole("radio", { name: "Video" })).toHaveAttribute("aria-checked", "true");
    await expect(page.getByTitle("Durée de la vidéo")).toBeVisible();
    await page.locator("#composer-input").fill("Vague au lever du jour");
    await page.getByRole("button", { name: "Envoyer (Entrer)" }).click();
    await expect.poll(async () => (await lastCall(page, "job.create"))?.input.kind).toBe("video");
    await expect.poll(async () => (await lastCall(page, "job.create"))?.input.prompt).toBe("Vague au lever du jour");
    await expect(page.getByText("Vague au lever du jour").first()).toBeVisible();

    // Storyboard automatique multi-scènes (cohérence personnage/style + plan + lancement).
    await page.getByRole("button", { name: "Storyboard" }).click();
    const story = page.getByRole("dialog");
    await expect(story.getByText("Storyboard automatique multi-scènes")).toBeVisible();
    await story.locator("textarea").fill("Un astronaute explore une planète de glace");
    await story.locator("select").selectOption("2");
    await story.getByRole("button", { name: "Planifier les scènes" }).click();
    await expect.poll(async () => (await lastCall(page, "media.storyboard"))?.input.scenes).toBe(2);
    await expect(story.getByText(/Scène 1 :/)).toBeVisible();
    await clearCalls(page);
    await story.getByRole("button", { name: "Lancer les 2 scènes" }).click();
    await expect.poll(async () => (await calls(page)).filter((c) => c.command === "job.create").length).toBe(2);
  });
});

test.describe("Agent", () => {
  test("route /agent ouvre le Studio en mode Agent et affiche la réponse", async ({ page }) => {
    await installMock(page, { route: "/agent" });
    await page.goto("/");
    await expect(page.getByRole("radio", { name: "Agent" })).toHaveAttribute("aria-checked", "true");
    await expect(page.getByRole("button", { name: /Mode vocal/ })).toBeVisible();
    await page.locator("#composer-input").fill("Résume mes objectifs");
    await page.getByRole("button", { name: "Envoyer (Entrer)" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.start"))?.input.prompt).toBe("Résume mes objectifs");
    await expect(page.getByText("Réponse de test : Résume mes objectifs")).toBeVisible();
    await page.getByLabel("Projet de la conversation").fill("Projet Alpha");
    await page.getByLabel("Projet de la conversation").blur();
    await expect.poll(async () => (await lastCall(page, "agent.sessionMeta"))?.input.project).toBe("Projet Alpha");
  });

  test("approuve un outil agent pour la tâche puis refuse une action Computer Use", async ({ page }) => {
    await installMock(page, { route: "/studio" });
    await page.goto("/");
    await expect(page.locator("#composer-input")).toBeVisible();

    await emitted(page, "agent.approval", {
      id: "apr_e2e_agent",
      kind: "agent",
      tool: "run_shell",
      arguments: { command: "echo bonjour" },
      taskId: "run_e2e_agent",
      site: null,
    });
    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await expect(dialog.getByText("Approbation d'outil")).toBeVisible();
    await expect(dialog.getByTestId("computer-approval-args")).toContainText("echo bonjour");
    await clearCalls(page);
    await dialog.getByRole("button", { name: "Pour cette tâche" }).click();
    await expect
      .poll(async () => (await calls(page)).some((c) => c.command === "computer.resolveApproval" && c.input.id === "apr_e2e_agent" && c.input.allow === true && c.input.scope === "task"))
      .toBe(true);
    await expect
      .poll(async () => (await calls(page)).some((c) => c.command === "agent.grantTool"))
      .toBe(false);
    await expect(page.getByRole("dialog")).toHaveCount(0);

    await emitted(page, "computer.approval", {
      id: "apr_e2e_computer",
      kind: "computer",
      tool: "click",
      arguments: { x: 10, y: 20 },
    });
    await expect(page.getByText("Approbation Computer Use")).toBeVisible();
    await expect(page.locator('img[src^="data:image/png"]')).toBeVisible();
    await clearCalls(page);
    await page.getByRole("dialog").getByRole("button", { name: "Refuser" }).click();
    await expect
      .poll(async () => (await calls(page)).some((c) => c.command === "computer.resolveApproval" && c.input.id === "apr_e2e_computer" && c.input.allow === false))
      .toBe(true);
    await expect(page.getByRole("dialog")).toHaveCount(0);
  });
});

test.describe("Connecteurs", () => {
  test("crée, teste et supprime un connecteur webhook", async ({ page }) => {
    await installMock(page, { route: "/connectors" });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Connecteurs & outils" })).toBeVisible();
    await expect(page.getByText("Aucun connecteur configuré.")).toBeVisible();
    await page.getByRole("button", { name: "Nouveau connecteur" }).click();
    const dialog = page.getByRole("dialog");
    await dialog.locator("#con-label").fill("Mon webhook");
    await dialog.locator("#con-url").fill("https://hooks.example.test/hook");
    await dialog.locator("#con-secret").fill("s3cr3t");
    await dialog.getByRole("button", { name: "Enregistrer" }).click();
    await expect.poll(async () => (await lastCall(page, "connector.save"))?.input.kind).toBe("webhook");
    const saved = await lastCall(page, "connector.save");
    expect(saved?.input.secrets).toEqual({ secret: "s3cr3t" });
    expect(saved?.input.config).toEqual({ url: "https://hooks.example.test/hook" });
    await expect(page.getByRole("heading", { name: "Mon webhook" })).toBeVisible();
    await expect(page.getByText("secret").first()).toBeVisible();

    await clearCalls(page);
    await page.getByRole("button", { name: "Tester" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "connector.test")).toBe(true);
    await expect(page.getByText("Testé").first()).toBeVisible();

    await page.getByRole("button", { name: "Supprimer" }).click();
    const confirm = page.getByRole("dialog");
    await confirm.getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "connector.remove")).toBe(true);
    await expect(page.getByRole("heading", { name: "Mon webhook" })).toHaveCount(0);
  });

  test("runtime : sauvegardes, chiffrement, restauration, auto-test, navigateur et voix", async ({ page }) => {
    await installMock(page, { route: "/connectors" });
    await page.goto("/");
    await page.getByRole("radio", { name: /Navigateur, voix/ }).click();
    await expect(page.getByRole("heading", { name: "Sauvegardes automatiques et restauration" })).toBeVisible();
    await expect(page.getByText("Aucune sauvegarde complète pour l'instant.")).toBeVisible();
    await expect(page.getByText("barge-in prêt (micro + whisper)")).toBeVisible();

    await clearCalls(page);
    await page.getByRole("button", { name: "Sauvegarder maintenant" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.backupCreate")).toBe(true);
    await expect(page.locator("#main").getByText(/wroom-backup-e2e-/).first()).toBeVisible();

    await page.getByLabel("Mot de passe de chiffrement").fill("motdepasse123");
    await page.getByRole("button", { name: "Définir le mot de passe" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.setBackupPassphrase"))?.input.passphrase).toBe("motdepasse123");
    await expect(page.getByText("Chiffrement activé")).toBeVisible();

    await page.getByRole("button", { name: "Sauvegarder maintenant" }).click();
    await expect.poll(async () => (await calls(page)).filter((c) => c.command === "agent.backupCreate").length).toBe(2);
    await expect(page.getByText("Chiffrée").first()).toBeVisible();
    await clearCalls(page);
    await page.getByRole("button", { name: "Vérifier" }).first().click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.backupVerify")).toBe(true);

    await page.getByRole("button", { name: "Restaurer" }).first().click();
    const confirm = page.getByRole("dialog");
    await expect(confirm.getByText("Restaurer cette sauvegarde ?")).toBeVisible();
    await clearCalls(page);
    await confirm.getByRole("button", { name: "Restaurer" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.backupRestore")).toBe(true);
    await expect(page.getByText(/Restauration préparée/).first()).toBeVisible();

    await clearCalls(page);
    await page.getByRole("button", { name: "Auto-test" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.selfTest")).toBe(true);
    await expect(page.getByText("Auto-test : 2/2 contrôles OK")).toBeVisible();

    // Navigateur piloté : démarrage, pause, reprise, arrêt.
    await clearCalls(page);
    await page.getByRole("button", { name: "Démarrer", exact: true }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "browser.start")).toBe(true);
    await expect(page.getByText("En cours").first()).toBeVisible();
    await page.getByRole("button", { name: "Mettre en pause (prise en main)" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "browser.pause")).toBe(true);
    await expect(page.getByText("Agent en pause")).toBeVisible();
    await page.getByRole("button", { name: "Reprendre l'agent" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "browser.resume")).toBe(true);
    await page.getByRole("button", { name: "Arrêter", exact: true }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "browser.stop")).toBe(true);

    // Téléchargement du modèle Whisper (action mockée) et lecture TTS.
    await clearCalls(page);
    await page.getByRole("button", { name: /Installer Piper/ }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "voice.downloadPiper")).toBe(true);
    await page.getByRole("button", { name: "Lire", exact: true }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "voice.speak")).toBe(true);

    // Tunnel public et PWA URL.
    await page.getByRole("button", { name: "Démarrer le tunnel" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "tunnel.start")).toBe(true);
    await expect(page.getByText("https://e2e.trycloudflare.com").first()).toBeVisible();
    await expect(page.getByText(/127\.0\.0\.1:47821\/app/)).toBeVisible();

    // Réglage egress enregistré.
    await clearCalls(page);
    await page.locator("#set-egress-methods").fill("DELETE, PUT");
    await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "agent.settingsSet"))?.input.value).toBe("DELETE, PUT");
  });
});

test.describe("Espaces", () => {
  test("crée un espace, exécute son HTML sandboxé, partage en édition, consulte l'historique et supprime", async ({ page }) => {
    await installMock(page, { route: "/spaces" });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Espaces interactifs" })).toBeVisible();
    await page.getByRole("button", { name: "Créer un espace" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByText("Nouvel espace interactif")).toBeVisible();
    await dialog.locator("#space-title").fill("Mon tableau");
    await dialog.getByRole("button", { name: "Enregistrer" }).click();
    await expect.poll(async () => (await lastCall(page, "space.save"))?.input.title).toBe("Mon tableau");
    await expect(page.getByRole("heading", { name: "Mon tableau" })).toBeVisible();
    const frame = page.frameLocator('iframe[title="Mon tableau"]');
    await frame.locator("#new").fill("Tâche E2E");
    await frame.locator("#add").click();
    await expect.poll(async () => (await lastCall(page, "space.setState"))?.input.state instanceof Object).toBe(true);
    const savedState = (await lastCall(page, "space.setState"))?.input.state as { items?: { text: string }[] };
    expect(savedState.items?.[0]?.text).toBe("Tâche E2E");

    await clearCalls(page);
    await page.getByRole("button", { name: "Partager en édition" }).click();
    await expect.poll(async () => (await lastCall(page, "space.share"))?.input.editable).toBe(true);
    await expect(page.getByText("Partagé (édition)")).toBeVisible();

    await page.getByRole("button", { name: "Mettre à jour", exact: true }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "space.refreshNow")).toBe(true);

    await page.getByRole("button", { name: "Historique" }).click();
    const history = page.getByRole("dialog");
    await expect(history.getByText("Historique des versions")).toBeVisible();
    await history.getByRole("button", { name: "Restaurer" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "space.restoreVersion")).toBe(true);

    await page.getByRole("button", { name: "Supprimer" }).first().click();
    const confirm = page.getByRole("dialog");
    await expect(confirm.getByText("Supprimer cet espace ?")).toBeVisible();
    await clearCalls(page);
    await confirm.getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "space.delete")).toBe(true);
  });
});

test.describe("Recherche globale", () => {
  test("ouvre la recherche FTS globale depuis la barre latérale et navigue vers un résultat", async ({ page }) => {
    await installMock(page, { route: "/studio", sessions: [{ id: "ses_search", title: "Recherche FTS", kind: "main", createdAt: 1, updatedAt: 1 }] });
    await page.goto("/");
    await page.getByRole("button", { name: "Recherche globale" }).click();
    const dlg = page.getByRole("dialog");
    await dlg.getByLabel("Recherche globale").fill("voix");
    await expect.poll(async () => (await lastCall(page, "search.global"))?.input.query).toBe("voix");
    await expect(dlg.getByText("Recherche FTS")).toBeVisible();
    await dlg.getByText("Recherche FTS").click();
    await expect(page.getByRole("radio", { name: "Agent" })).toHaveAttribute("aria-checked", "true");
  });
});

test.describe("Activité", () => {
  test("filtre, calcule les statistiques, exporte JSON/CSV et supprime", async ({ page }) => {
    const now = Date.now();
    await installMock(page, {
      route: "/activity",
      audit: [
        { id: 1, ts: now - 1000, kind: "tool", tool: "web_fetch", decision: "allowed", status: "ok", result: "Résumé de page", durationMs: 120, arguments: { url: "https://example.com" } },
        { id: 2, ts: now - 2000, kind: "tool", tool: "run_shell", decision: "denied_policy", status: "denied", result: "Refusé par politique", durationMs: 10 },
        { id: 3, ts: now - 20 * 86_400_000, kind: "egress", tool: "GET", decision: "allowed", status: "error", result: "HTTP 502", durationMs: 30 },
      ],
    });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Activité" })).toBeVisible();
    await expect(page.locator("article")).toHaveCount(3);
    await expect(page.getByText("OK : 1")).toBeVisible();
    await expect(page.getByText("Erreurs : 1")).toBeVisible();
    await expect(page.getByText("Refusés : 1")).toBeVisible();
    await expect(page.getByText("3 / 3")).toBeVisible();
    await expect(page.getByText("Consommation & coûts (30 jours)")).toBeVisible();
    await clearCalls(page);
    await page.getByRole("button", { name: "Vérifier l'intégrité" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.auditVerify")).toBe(true);
    await expect(page.getByText(/Chaîne HMAC vérifiée/)).toBeVisible();

    await page.getByPlaceholder("Rechercher outil, décision, résultat, run…").fill("run_shell");
    await expect(page.locator("article")).toHaveCount(1);
    await expect(page.getByText("1 / 3")).toBeVisible();
    await page.getByRole("button", { name: "Réinitialiser" }).click();
    await expect(page.locator("article")).toHaveCount(3);

    await page.getByLabel("Filtrer par statut").selectOption("error");
    await expect(page.locator("article")).toHaveCount(1);
    await expect(page.locator("article")).toContainText("egress");
    await page.getByRole("button", { name: "Réinitialiser" }).click();

    await page.getByLabel("Filtrer par période").selectOption("24h");
    await expect(page.locator("article")).toHaveCount(2);
    await page.getByLabel("Filtrer par période").selectOption("all");

    // Export JSON: vrai téléchargement Chromium, contenu vérifié.
    const downloadPromise = page.waitForEvent("download");
    await page.getByRole("button", { name: "Exporter JSON" }).click();
    const download = await downloadPromise;
    expect(download.suggestedFilename()).toMatch(/^wroom-audit-\d+\.json$/);
    const stream = await download.createReadStream();
    const chunks: Buffer[] = [];
    for await (const chunk of stream) chunks.push(Buffer.from(chunk));
    const exported = JSON.parse(Buffer.concat(chunks).toString("utf8"));
    expect(exported.count).toBe(3);
    expect(exported.items).toHaveLength(3);

    await clearCalls(page);
    await page.getByRole("button", { name: "Exporter CSV" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.auditExport")).toBe(true);

    await clearCalls(page);
    await page.getByRole("button", { name: "Supprimer cette entrée" }).first().click();
    const confirm = page.getByRole("dialog");
    await confirm.getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.auditDelete" && c.input.id === 1)).toBe(true);
    await expect(page.locator("article")).toHaveCount(2);

    await page.getByRole("button", { name: "Tout effacer" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await calls(page)).some((c) => c.command === "agent.auditClear")).toBe(true);
    await expect(page.getByText("Aucune activité enregistrée")).toBeVisible();
  });
});
