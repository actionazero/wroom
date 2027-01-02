import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { ConnectionsVault } from "../src/renderer/screens/ConnectionsVault";
import { setState } from "../src/renderer/lib/store";

const now = Date.now();

type TestSecret = { id: string; scope: string; kind: string; ownerId: string; field: string; label: string; present: boolean; createdAt: number | null; updatedAt: number | null; lastUsedAt: number | null; useCount: number; bytes: number };

function baseItems(): TestSecret[] {
  return [
    { id: "connector:con_tg:token", scope: "vault", kind: "connector", ownerId: "con_tg", field: "token", label: "Telegram · Jeton du bot (BotFather)", present: true, createdAt: now - 100000, updatedAt: now - 50000, lastUsedAt: now - 1000, useCount: 4, bytes: 24 },
    { id: "connector:con_wa:token", scope: "vault", kind: "connector", ownerId: "con_wa", field: "token", label: "WhatsApp · Jeton d'accès Meta", present: false, createdAt: null, updatedAt: null, lastUsedAt: null, useCount: 0, bytes: 0 },
    { id: "agentDbKey", scope: "system", kind: "system", ownerId: "", field: "", label: "agentDbKey", present: true, createdAt: now - 200000, updatedAt: now - 200000, lastUsedAt: now - 100, useCount: 9, bytes: 64 },
  ];
}

function status(overrides: Record<string, unknown> = {}) {
  return { available: true, mode: "standard", locked: false, autoLockMinutes: 15, backend: "os", keyring: true, path: "/home/test/.config/wroom/connections-vault.json", entries: 3, vaultEntries: 2, systemEntries: 1, updatedAt: now, warning: null, ...overrides };
}

function setInvoke(handler: (command: string, input: Record<string, unknown>) => unknown) {
  const mock = vi.fn(async (command: string, input: Record<string, unknown> = {}) => handler(command, input));
  (window.muse as unknown as { invoke: typeof mock }).invoke = mock;
  return mock;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("Coffre de connexions (Sprint 6)", () => {
  it("affiche les secrets, met à jour, révoque, vérifie l'intégrité et active la phrase secrète", async () => {
    let items = baseItems();
    let st = status();
    const invoke = setInvoke((command, input) => {
      if (command === "vaultConnections.status") return { ok: true, data: structuredClone(st) };
      if (command === "vaultConnections.list") return { ok: true, data: { items: structuredClone(items) } };
      if (command === "vaultConnections.setSecret") {
        items = items.map((it) => it.id === input.id ? { ...it, present: true, updatedAt: now + 1, bytes: String(input.value).length } : it);
        st = { ...st, entries: 3 };
        return { ok: true, data: { id: input.id, status: structuredClone(st) } };
      }
      if (command === "vaultConnections.deleteSecret") {
        items = items.filter((it) => it.id !== input.id);
        st = { ...st, entries: items.length };
        return { ok: true, data: { id: input.id, deleted: true, status: structuredClone(st) } };
      }
      if (command === "vaultConnections.verify") return { ok: true, data: { ok: true, checked: 3, vaultChecked: 2, skippedLocked: 0, complete: true, errors: [] } };
      if (command === "vaultConnections.enablePassphrase") {
        st = { ...st, mode: "passphrase", locked: false };
        return { ok: true, data: structuredClone(st) };
      }
      if (command === "vaultConnections.lock") {
        st = { ...st, locked: true };
        return { ok: true, data: structuredClone(st) };
      }
      if (command === "vaultConnections.unlock") {
        st = { ...st, locked: false };
        return { ok: true, data: structuredClone(st) };
      }
      return { ok: true, data: {} };
    });
    render(<ConnectionsVault />);
    expect(await screen.findByRole("heading", { name: "Coffre de connexions" })).toBeInTheDocument();
    expect(screen.getByText("Déverrouillé")).toBeInTheDocument();
    expect(screen.getByText("Déverrouillage automatique")).toBeInTheDocument();
    expect(screen.getByText("Trousseau système")).toBeInTheDocument();
    expect(screen.getByText("3 secret(s) · 2 coffre · 1 système")).toBeInTheDocument();

    const tg = screen.getByTestId("vault-secret-connector:con_tg:token");
    expect(tg).toHaveTextContent("Telegram · Jeton du bot (BotFather)");
    expect(tg).toHaveTextContent("Défini");
    expect(tg).toHaveTextContent("Utilisé 4 fois");
    const sys = screen.getByTestId("vault-secret-agentDbKey");
    expect(sys).toHaveTextContent("Clé de chiffrement de la base");
    expect(within(sys).queryByRole("button", { name: "Mettre à jour" })).not.toBeInTheDocument();
    const missing = screen.getByTestId("vault-secret-connector:con_wa:token");
    expect(missing).toHaveTextContent("Non défini");

    // Mise à jour (rotation) d'un secret existant.
    fireEvent.click(within(tg).getByRole("button", { name: "Mettre à jour" }));
    fireEvent.change(within(tg).getByLabelText("Nouvelle valeur pour Telegram · Jeton du bot (BotFather)"), { target: { value: "nouveau-jeton" } });
    fireEvent.click(within(tg).getByRole("button", { name: "Enregistrer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("vaultConnections.setSecret", { id: "connector:con_tg:token", value: "nouveau-jeton" }));

    // Définition d'un secret manquant.
    fireEvent.click(within(missing).getByRole("button", { name: "Définir" }));
    fireEvent.change(within(missing).getByLabelText("Nouvelle valeur pour WhatsApp · Jeton d'accès Meta"), { target: { value: "jeton-wa" } });
    fireEvent.click(within(missing).getByRole("button", { name: "Enregistrer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("vaultConnections.setSecret", { id: "connector:con_wa:token", value: "jeton-wa" }));

    // Vérification d'intégrité.
    fireEvent.click(screen.getByRole("button", { name: "Vérifier l'intégrité" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("vaultConnections.verify", {}));
    expect(await screen.findByTestId("vault-integrity")).toHaveTextContent("Intégrité OK : 3 secret(s) vérifié(s).");

    // Révocation d'un secret.
    const tg2 = screen.getByTestId("vault-secret-connector:con_tg:token");
    fireEvent.click(within(tg2).getByRole("button", { name: "Supprimer" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Supprimer ce secret ?")).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Supprimer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("vaultConnections.deleteSecret", { id: "connector:con_tg:token" }));
    await waitFor(() => expect(screen.queryByTestId("vault-secret-connector:con_tg:token")).not.toBeInTheDocument());

    // Activation de la phrase secrète puis verrouillage / déverrouillage.
    fireEvent.change(screen.getByLabelText("Phrase secrète (8 caractères minimum)"), { target: { value: "phrase-tres-longue" } });
    fireEvent.click(screen.getByRole("button", { name: "Activer la phrase secrète" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("vaultConnections.enablePassphrase", { passphrase: "phrase-tres-longue" }));
    expect(await screen.findByRole("button", { name: "Verrouiller maintenant" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Verrouiller maintenant" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("vaultConnections.lock", {}));
    const unlockInput = await screen.findByLabelText("Phrase secrète du coffre");
    fireEvent.change(unlockInput, { target: { value: "phrase-tres-longue" } });
    fireEvent.click(screen.getByRole("button", { name: "Déverrouiller" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("vaultConnections.unlock", { passphrase: "phrase-tres-longue" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Verrouiller maintenant" })).toBeInTheDocument());
  });

  it("démarre verrouillé en mode phrase secrète et n'autorise les modifications qu'après déverrouillage", async () => {
    let st = status({ mode: "passphrase", locked: true });
    const invoke = setInvoke((command) => {
      if (command === "vaultConnections.status") return { ok: true, data: structuredClone(st) };
      if (command === "vaultConnections.list") return { ok: true, data: { items: baseItems() } };
      if (command === "vaultConnections.unlock") {
        st = { ...st, locked: false };
        return { ok: true, data: structuredClone(st) };
      }
      if (command === "vaultConnections.verify") return { ok: true, data: { ok: true, checked: 1, skippedLocked: 2, complete: false, errors: [] } };
      return { ok: true, data: {} };
    });
    render(<ConnectionsVault />);
    expect(await screen.findByText("Verrouillé")).toBeInTheDocument();
    expect(screen.getByText(/Coffre verrouillé : les secrets sont chiffrés/)).toBeInTheDocument();
    expect(screen.getByText("Phrase secrète")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Mettre à jour" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Exporter" })).not.toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Phrase secrète du coffre"), { target: { value: "phrase-de-test" } });
    fireEvent.click(screen.getByRole("button", { name: "Déverrouiller" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("vaultConnections.unlock", { passphrase: "phrase-de-test" }));
    expect(await screen.findByRole("button", { name: "Mettre à jour" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Vérifier l'intégrité" }));
    expect(await screen.findByTestId("vault-integrity")).toHaveTextContent("2 secret(s) non vérifié(s)");
  });
});
