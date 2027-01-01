import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { Composer } from "../src/renderer/screens/Composer";
import { setDraft } from "../src/renderer/lib/composer";
import { setState } from "../src/renderer/lib/store";
import type { Snapshot } from "@shared/types";

function snap(overrides: Partial<Snapshot> = {}): Snapshot {
  return {
    accounts: [],
    proxies: [],
    batches: [],
    settings: {} as Snapshot["settings"],
    engine: { version: "0.50.0" } as Snapshot["engine"],
    capabilities: { "image.text": true, "video.text": true } as Snapshot["capabilities"],
    counts: { unfinished: 0, review: 0, failedUnseen: 0 },
    chains: [],
    recovered: null,
    providers: [
      { id: "ollama", kind: "ollama", label: "Ollama (local)", baseUrl: "http://127.0.0.1:11434", hasKey: false, keyHint: null, chatModel: "gemma4:e2b", imageModel: "", videoModel: "", enabled: true, state: "ready", lastCheckAt: 1, lastError: null, latencyMs: 20, rev: 1, availableModels: ["gemma4:e2b"] },
    ],
    characters: [],
    promptPresets: [],
    savedViews: [],
    rev: 1,
    ...overrides,
  } as Snapshot;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
  setDraft({ kind: "image", prompt: "", autoMode: false, mode: "text", references: [], chatFiles: [], conversation: null, character: "", style: "", negative: "", characterId: "", socialPreset: "" });
});

describe("Organisation & création 0.49 — promptothèque", () => {
  it("enregistre, met en favori, utilise et supprime un prompt", async () => {
    const presets: Record<string, unknown>[] = [];
    const invoke = vi.fn(async (command: string, input: Record<string, unknown> = {}) => {
      if (command === "character.list") return { ok: true, data: { items: [] } };
      if (command === "promptPreset.list") return { ok: true, data: { items: structuredClone(presets) } };
      if (command === "promptPreset.save") {
        const p = { id: "prs_1", title: input.title, prompt: input.prompt, kind: input.kind ?? "image", tags: input.tags ?? "", favorite: false, createdAt: 1, updatedAt: 1 };
        presets.splice(0, presets.length, p);
        return { ok: true, data: { preset: p, items: structuredClone(presets) } };
      }
      if (command === "promptPreset.favorite") {
        const p = presets[0] as { favorite: boolean };
        p.favorite = !!input.value;
        return { ok: true, data: { preset: structuredClone(p), items: structuredClone(presets) } };
      }
      if (command === "promptPreset.delete") {
        presets.splice(0, presets.length);
        return { ok: true, data: { deleted: true, items: [] } };
      }
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ snap: snap() });
    render(<Composer />);
    fireEvent.change(document.getElementById("composer-input")!, { target: { value: "Un renard roux dans la neige" } });
    fireEvent.click(screen.getByRole("button", { name: "Promptothèque" }));
    const dlg = await screen.findByRole("dialog");
    fireEvent.change(screen.getByLabelText("Titre du prompt"), { target: { value: "Renard hiver" } });
    fireEvent.change(screen.getByLabelText("Tags du prompt"), { target: { value: "animal, hiver" } });
    fireEvent.click(within(dlg).getByRole("button", { name: "Enregistrer" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("promptPreset.save", expect.objectContaining({
        title: "Renard hiver",
        prompt: "Un renard roux dans la neige",
        kind: "image",
        tags: "animal, hiver",
      })),
    );
    expect(await within(dlg).findByText("Renard hiver")).toBeInTheDocument();
    fireEvent.click(within(dlg).getByRole("button", { name: "Ajouter aux favoris" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("promptPreset.favorite", { id: "prs_1", value: true }));
    await waitFor(() => expect(within(dlg).getByRole("button", { name: "Retirer des favoris" })).toBeInTheDocument());
    fireEvent.click(within(dlg).getByRole("button", { name: "Utiliser" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(document.getElementById("composer-input")).toHaveValue("Un renard roux dans la neige");

    fireEvent.click(screen.getByRole("button", { name: "Promptothèque" }));
    const dlg2 = await screen.findByRole("dialog");
    fireEvent.click(within(dlg2).getByRole("button", { name: "Supprimer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("promptPreset.delete", { id: "prs_1" }));
    await waitFor(() => expect(within(dlg2).getByText("Aucun prompt enregistré pour l'instant.")).toBeInTheDocument());
  });
});
