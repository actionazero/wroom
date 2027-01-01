import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { MemorySettings } from "../src/renderer/screens/Memory";
import { setState } from "../src/renderer/lib/store";

interface MemItem { id: number; text: string; tags: string; ts: number; embedded?: boolean }

function setup(initial?: { preferences?: string; interests?: string; memories?: MemItem[]; location?: { label: string; lat?: number | null; lon?: number | null; source?: string } }) {
  const db = {
    preferences: initial?.preferences ?? "- aime les restos calmes",
    interests: initial?.interests ?? "cuisine marocaine",
    memories: initial?.memories ?? [{ id: 7, text: "Allergie aux arachides", tags: "santé", ts: 1800000000000, embedded: true }],
    location: initial?.location ?? { label: "Rabat, Maroc", lat: 33.9716, lon: -6.8498, source: "manual" },
  };
  const invoke = vi.fn(async (command: string, input: Record<string, unknown> = {}) => {
    if (command === "memory.overview") {
      return {
        ok: true,
        data: {
          preferences: db.preferences,
          interests: db.interests,
          location: { ...db.location, hasCoordinates: db.location.lat != null && db.location.lon != null, resolvedAt: db.location.lat != null ? 1800000000000 : null },
          memories: db.memories,
        },
      };
    }
    if (command === "agent.settingsSet") {
      if (input.key === "userPreferences") db.preferences = String(input.value ?? "");
      if (input.key === "userInterests") db.interests = String(input.value ?? "");
      if (input.key === "userLocation") {
        db.location = { label: String(input.value ?? ""), lat: null, lon: null, source: input.value ? "manual" : "" };
      }
      return { ok: true, data: {} };
    }
    if (command === "memory.update") {
      const m = db.memories.find((x) => x.id === input.id);
      if (m) { m.text = String(input.text); m.tags = String(input.tags ?? ""); }
      return { ok: true, data: { updated: true } };
    }
    if (command === "memory.add") {
      const item = { id: 99, text: String(input.text), tags: String(input.tags ?? ""), ts: Date.now(), embedded: true };
      db.memories.unshift(item);
      return { ok: true, data: { item } };
    }
    if (command === "memory.delete") {
      db.memories = db.memories.filter((x) => x.id !== input.id);
      return { ok: true, data: { deleted: true } };
    }
    if (command === "memory.clearAll") {
      db.preferences = "";
      db.interests = "";
      db.memories = [];
      db.location = { label: "", lat: null, lon: null, source: "" };
      return { ok: true, data: { cleared: "all" } };
    }
    return { ok: true, data: {} };
  });
  (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
  return { invoke, db };
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("Panneau Mémoire (0.46)", () => {
  it("affiche préférences, intérêts, souvenirs et position, et permet de modifier/supprimer chaque élément", async () => {
    const { invoke } = setup();
    render(<MemorySettings />);
    expect(await screen.findByTestId("memory-settings")).toBeInTheDocument();
    expect(screen.getByText("Rabat, Maroc")).toBeInTheDocument();
    expect(screen.getByDisplayValue("- aime les restos calmes")).toBeInTheDocument();
    expect(screen.getByDisplayValue("cuisine marocaine")).toBeInTheDocument();
    expect(screen.getByText("Allergie aux arachides")).toBeInTheDocument();

    // Modifier les préférences.
    fireEvent.change(screen.getByLabelText("Préférences personnelles"), { target: { value: "- aime les restos calmes\n- budget 200 MAD" } });
    fireEvent.click(screen.getByRole("button", { name: "Enregistrer les préférences" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.settingsSet", { key: "userPreferences", value: "- aime les restos calmes\n- budget 200 MAD" }));

    // Modifier un souvenir.
    fireEvent.click(screen.getByRole("button", { name: "Modifier" }));
    const editDialog = await screen.findByRole("dialog");
    fireEvent.change(within(editDialog).getByLabelText("Souvenir"), { target: { value: "N'est plus allergique aux arachides" } });
    fireEvent.click(within(editDialog).getByRole("button", { name: "Enregistrer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("memory.update", { id: 7, text: "N'est plus allergique aux arachides", tags: "santé" }));
    await waitFor(() => expect(screen.getByText("N'est plus allergique aux arachides")).toBeInTheDocument());

    // Supprimer le souvenir (confirmation).
    fireEvent.click(screen.getByRole("button", { name: /^Supprimer$/ }));
    const confirmDelete = await screen.findByRole("dialog");
    fireEvent.click(within(confirmDelete).getByRole("button", { name: "Supprimer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("memory.delete", { id: 7 }));
    await waitFor(() => expect(screen.getByText("Aucun souvenir enregistré.")).toBeInTheDocument());

    // Supprimer les intérêts et la position.
    fireEvent.click(screen.getByRole("button", { name: "Supprimer les intérêts" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.settingsSet", { key: "userInterests", value: "" }));
    fireEvent.click(screen.getByRole("button", { name: "Supprimer la position" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.settingsSet", { key: "userLocation", value: "" }));
    await waitFor(() => expect(screen.getByText("Aucune position mémorisée pour l'instant.")).toBeInTheDocument());
  });

  it("tout effacer vide préférences, intérêts, souvenirs et position", async () => {
    const { invoke } = setup();
    render(<MemorySettings />);
    await screen.findByTestId("memory-settings");
    fireEvent.click(screen.getByRole("button", { name: "Tout effacer" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Tout effacer de la mémoire ?")).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Tout effacer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("memory.clearAll", {}));
    await waitFor(() => expect(screen.getByText("Aucun souvenir enregistré.")).toBeInTheDocument());
    expect(screen.getByLabelText("Préférences personnelles")).toHaveValue("");
    expect(screen.getByLabelText("Intérêts et contexte personnel")).toHaveValue("");
    expect(screen.getByText("Aucune position mémorisée pour l'instant.")).toBeInTheDocument();
  });
});
