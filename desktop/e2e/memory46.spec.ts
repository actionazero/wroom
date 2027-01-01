import { expect, test } from "@playwright/test";
import { clearCalls, installMock, lastCall } from "./helpers";

test.describe("Mémoire 0.46", () => {
  test("accessible depuis Réglages agent, modifie et supprime préférences, souvenirs et position", async ({ page }) => {
    await installMock(page, {
      route: "/connectors",
      memories: [{ id: 7, text: "Allergie aux arachides", tags: "santé", ts: 1800000000000, embedded: true }],
      agentSettings: {
        userLocation: "Rabat, Maroc",
        userLat: "33.971600",
        userLon: "-6.849800",
        userLocationSource: "manual",
        userPreferences: "- aime les restos calmes",
        userInterests: "cuisine marocaine",
      },
    });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Connecteurs & outils" })).toBeVisible();
    await page.getByRole("button", { name: "Mémoire", exact: true }).click();
    await expect(page.getByTestId("memory-settings")).toBeVisible();
    await expect(page.getByText("Rabat, Maroc")).toBeVisible();
    await expect(page.getByText("33.9716, -6.8498")).toBeVisible();
    await expect(page.getByText("Allergie aux arachides")).toBeVisible();

    await page.locator("#memory-preferences").fill("- aime les restos calmes\n- budget 200 MAD");
    await clearCalls(page);
    await page.getByRole("button", { name: "Enregistrer les préférences" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.settingsSet"))?.input).toMatchObject({ key: "userPreferences", value: "- aime les restos calmes\n- budget 200 MAD" });

    await page.getByRole("button", { name: "Modifier" }).click();
    const dialog = page.getByRole("dialog");
    await dialog.locator("#memory-text").fill("N'est plus allergique aux arachides");
    await dialog.getByRole("button", { name: "Enregistrer" }).click();
    await expect.poll(async () => (await lastCall(page, "memory.update"))?.input).toMatchObject({ id: 7, text: "N'est plus allergique aux arachides" });
    await expect(page.getByText("N'est plus allergique aux arachides")).toBeVisible();

    await page.getByRole("button", { name: "Supprimer", exact: true }).click();
    const confirm = page.getByRole("dialog");
    await clearCalls(page);
    await confirm.getByRole("button", { name: "Supprimer" }).click();
    await expect.poll(async () => (await lastCall(page, "memory.delete"))?.input).toMatchObject({ id: 7 });
    await expect(page.getByText("Aucun souvenir enregistré.")).toBeVisible();

    await page.getByRole("button", { name: "Tout effacer" }).click();
    const clearDialog = page.getByRole("dialog");
    await clearCalls(page);
    await clearDialog.getByRole("button", { name: "Tout effacer" }).click();
    await expect.poll(async () => (await lastCall(page, "memory.clearAll"))?.input).toEqual({});
    await expect(page.getByText("Aucune position mémorisée pour l'instant.")).toBeVisible();
    await expect(page.locator("#memory-preferences")).toHaveValue("");
    await expect(page.locator("#memory-interests")).toHaveValue("");
  });

  test("écran Mémoire dans Réglages et suppression d'un élément précis", async ({ page }) => {
    await installMock(page, {
      route: "/settings/memory",
      memories: [{ id: 3, text: "Préfère le vélo", tags: "trajets", ts: 1800000000000, embedded: false }],
      agentSettings: { userPreferences: "budget 150 MAD", userInterests: "projets web", userLocation: "Fribourg", userLat: "46.8", userLon: "7.15", userLocationSource: "ip" },
    });
    await page.goto("/");
    await expect(page.getByTestId("memory-settings")).toBeVisible();
    await expect(page.getByText("Détectée par IP (mise en cache)").first()).toBeVisible();
    await page.getByRole("button", { name: "Supprimer les intérêts" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.settingsSet"))?.input).toMatchObject({ key: "userInterests", value: "" });
    await page.getByRole("button", { name: "Supprimer la position" }).click();
    await expect.poll(async () => (await lastCall(page, "agent.settingsSet"))?.input).toMatchObject({ key: "userLocation", value: "" });
    await expect(page.getByText("Aucune position mémorisée pour l'instant.")).toBeVisible();
  });
});
