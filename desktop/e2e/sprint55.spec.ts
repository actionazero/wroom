import { test, expect } from "@playwright/test";
import { installMock, clearCalls, lastCall } from "./helpers";

const now = Date.now();
const secrets = [
  { id: "connector:con_tg:token", scope: "vault", kind: "connector", ownerId: "con_tg", field: "token", label: "Telegram équipe · Jeton du bot (BotFather)", present: true, createdAt: now - 100000, updatedAt: now - 50000, lastUsedAt: now - 1000, useCount: 4, bytes: 24 },
  { id: "connector:con_wa:token", scope: "vault", kind: "connector", ownerId: "con_wa", field: "token", label: "WhatsApp · Jeton d'accès Meta", present: false, createdAt: null, updatedAt: null, lastUsedAt: null, useCount: 0, bytes: 0 },
  { id: "agentDbKey", scope: "system", kind: "system", ownerId: "", field: "", label: "agentDbKey", present: true, createdAt: now - 200000, updatedAt: now - 200000, lastUsedAt: now - 100, useCount: 9, bytes: 64 },
];
const connectors = [
  { id: "con_tg", kind: "telegram", label: "Telegram équipe", config: {}, enabled: true, secretsSet: ["token"], lastCheck: null, lastError: null },
];

test.describe("Coffre de connexions (Sprint 6)", () => {
  test("gère les secrets, l'intégrité, l'export et le verrouillage par phrase secrète", async ({ page }) => {
    await installMock(page, { route: "/connectors", connectors, vaultSecrets: secrets, vaultPassphrase: "phrase-tres-longue" });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Connecteurs & outils" })).toBeVisible();
    await page.getByRole("radio", { name: "Coffre" }).click();
    await expect(page.getByRole("heading", { name: "Coffre de connexions" })).toBeVisible();
    await expect(page.getByText("Déverrouillé").first()).toBeVisible();
    await expect(page.getByText("Déverrouillage automatique").first()).toBeVisible();
    await expect(page.getByText("Trousseau système").first()).toBeVisible();
    await expect(page.getByTestId("vault-secret-connector:con_tg:token")).toContainText("Telegram équipe · Jeton du bot (BotFather)");
    await expect(page.getByTestId("vault-secret-connector:con_tg:token")).toContainText("Utilisé 4 fois");
    await expect(page.getByTestId("vault-secret-agentDbKey")).toContainText("Clé de chiffrement de la base");
    await expect(page.getByTestId("vault-secret-connector:con_wa:token")).toContainText("Non défini");

    // Rotation d'un secret.
    const tg = page.getByTestId("vault-secret-connector:con_tg:token");
    await tg.getByRole("button", { name: "Mettre à jour" }).click();
    await tg.getByLabel("Nouvelle valeur pour Telegram équipe · Jeton du bot (BotFather)").fill("nouveau-jeton-e2e");
    await clearCalls(page);
    await tg.getByRole("button", { name: "Enregistrer" }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.setSecret"))?.input).toMatchObject({ id: "connector:con_tg:token", value: "nouveau-jeton-e2e" });
    await expect(page.getByText("Secret mis à jour").first()).toBeVisible();

    // Définition d'un secret manquant.
    const wa = page.getByTestId("vault-secret-connector:con_wa:token");
    await wa.getByRole("button", { name: "Définir" }).click();
    await wa.getByLabel(/Nouvelle valeur pour/).fill("jeton-whatsapp-e2e");
    await clearCalls(page);
    await wa.getByRole("button", { name: "Enregistrer" }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.setSecret"))?.input).toMatchObject({ id: "connector:con_wa:token", value: "jeton-whatsapp-e2e" });

    // Vérification d'intégrité.
    await clearCalls(page);
    await page.getByRole("button", { name: "Vérifier l'intégrité" }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.verify"))?.input).toEqual({});
    await expect(page.getByTestId("vault-integrity")).toContainText("Intégrité OK : 3 secret(s) vérifié(s).");

    // Export chiffré.
    await page.getByLabel("Mot de passe d'export (8 caractères minimum)").fill("motdepasse-export");
    await clearCalls(page);
    await page.getByRole("button", { name: "Exporter", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.export"))?.input).toMatchObject({ passphrase: "motdepasse-export" });
    await expect(page.getByText(/secret\(s\) exporté\(s\) \(chiffré\)/).first()).toBeVisible();

    // Révocation d'un secret.
    const wa2 = page.getByTestId("vault-secret-connector:con_wa:token");
    await wa2.getByRole("button", { name: "Supprimer" }).click();
    const confirm = page.getByRole("dialog");
    await expect(confirm.getByText("Supprimer ce secret ?")).toBeVisible();
    await clearCalls(page);
    await confirm.getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.deleteSecret"))?.input).toMatchObject({ id: "connector:con_wa:token" });
    await expect(page.getByTestId("vault-secret-connector:con_wa:token")).toHaveCount(0);

    // Activation de la phrase secrète, verrouillage, mauvais puis bon déverrouillage.
    await page.getByLabel("Phrase secrète (8 caractères minimum)").fill("phrase-tres-longue");
    await clearCalls(page);
    await page.getByRole("button", { name: "Activer la phrase secrète" }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.enablePassphrase"))?.input).toMatchObject({ passphrase: "phrase-tres-longue" });
    await expect(page.getByText("Phrase secrète").first()).toBeVisible();
    await page.getByRole("button", { name: "Verrouiller maintenant" }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.lock"))?.input).toEqual({});
    await expect(page.getByLabel("Phrase secrète du coffre")).toBeVisible();
    await page.getByLabel("Phrase secrète du coffre").fill("mauvaise-phrase");
    await page.getByRole("button", { name: "Déverrouiller" }).click();
    await expect(page.getByText("Phrase secrète incorrecte.").first()).toBeVisible();
    await page.getByLabel("Phrase secrète du coffre").fill("phrase-tres-longue");
    await clearCalls(page);
    await page.getByRole("button", { name: "Déverrouiller" }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.unlock"))?.input).toMatchObject({ passphrase: "phrase-tres-longue" });
    await expect(page.getByRole("button", { name: "Verrouiller maintenant" })).toBeVisible();
  });

  test("démarre verrouillé en mode phrase secrète et importe un coffre chiffré", async ({ page }) => {
    await installMock(page, {
      route: "/connectors",
      connectors,
      vaultSecrets: secrets,
      vaultStatus: { mode: "passphrase", locked: true },
      vaultPassphrase: "phrase-de-test",
    });
    await page.goto("/");
    await page.getByRole("radio", { name: "Coffre" }).click();
    await expect(page.getByText("Verrouillé").first()).toBeVisible();
    await expect(page.getByText(/Coffre verrouillé : les secrets sont chiffrés/)).toBeVisible();
    await expect(page.getByRole("button", { name: "Mettre à jour" })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Exporter", exact: true })).toHaveCount(0);

    await page.getByLabel("Phrase secrète du coffre").fill("phrase-de-test");
    await clearCalls(page);
    await page.getByRole("button", { name: "Déverrouiller" }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.unlock"))?.input).toMatchObject({ passphrase: "phrase-de-test" });
    await expect(page.getByRole("button", { name: "Mettre à jour" })).toBeVisible();

    // Import d'un export chiffré (fichier + mot de passe).
    await page.locator('input[type="file"]').setInputFiles({ name: "wroom-connections-vault.json", mimeType: "application/json", buffer: Buffer.from('{"format":"wroom-connections-vault","version":1}') });
    await page.getByLabel("Mot de passe d'import").fill("motdepasse-import");
    await clearCalls(page);
    await page.getByRole("button", { name: "Importer", exact: true }).click();
    await expect.poll(async () => (await lastCall(page, "vaultConnections.import"))?.input).toMatchObject({ passphrase: "motdepasse-import" });
    await expect(page.getByText(/Coffre importé : 1 ajouté\(s\)/).first()).toBeVisible();
  });
});
