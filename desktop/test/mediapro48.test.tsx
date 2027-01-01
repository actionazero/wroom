import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { Composer } from "../src/renderer/screens/Composer";
import { getDraft, setDraft } from "../src/renderer/lib/composer";
import { setState } from "../src/renderer/lib/store";
import { MOTION_PRESETS, SOCIAL_PRESETS, consistencySuffix, motionPreset, socialPreset, socialPromptSuffix } from "@shared/mediaPro";
import type { Snapshot } from "@shared/types";

function snap(overrides: Partial<Snapshot> = {}): Snapshot {
  return {
    accounts: [],
    proxies: [],
    batches: [],
    settings: {} as Snapshot["settings"],
    engine: { version: "0.48.0" } as Snapshot["engine"],
    capabilities: { "image.text": true, "video.text": true, "video.reference": true } as Snapshot["capabilities"],
    counts: { unfinished: 0, review: 0, failedUnseen: 0 },
    chains: [],
    recovered: null,
    providers: [
      { id: "ollama", kind: "ollama", label: "Ollama (local)", baseUrl: "http://127.0.0.1:11434", hasKey: false, keyHint: null, chatModel: "gemma4:e2b", imageModel: "", videoModel: "", enabled: true, state: "ready", lastCheckAt: 1, lastError: null, latencyMs: 20, rev: 1, availableModels: ["gemma4:e2b"] },
    ],
    characters: [],
    rev: 1,
    ...overrides,
  } as Snapshot;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
  setDraft({ kind: "video", prompt: "", autoMode: false, mode: "text", references: [], chatFiles: [], conversation: null, character: "", style: "", negative: "", characterId: "", socialPreset: "", videoDuration: 5, videoResolution: "720p", videoAspect: "16:9" });
});

describe("Média pro 0.48 — presets et cohérence", () => {
  it("expose les presets réseaux sociaux et les mouvements d'animation", () => {
    expect(SOCIAL_PRESETS.length).toBeGreaterThanOrEqual(10);
    expect(socialPreset("instagram_reel")).toMatchObject({ width: 1080, height: 1920, videoAspect: "9:16", videoResolution: "1080p", videoDuration: 6 });
    expect(socialPromptSuffix(socialPreset("youtube_thumb"))).toContain("1280×720");
    expect(MOTION_PRESETS.length).toBeGreaterThanOrEqual(8);
    expect(motionPreset("zoomIn")?.prompt).toContain("zoom");
    expect(consistencySuffix({ description: "Léa rousse", style: "noir cinéma", negative: "lunettes" })).toBe("\n\nPersonnage cohérent : Léa rousse. Style cohérent : noir cinéma. À éviter : lunettes.");
  });

  it("applique un preset réseau social au mode vidéo et l'ajoute au prompt", async () => {
    const invoke = vi.fn(async (command: string, input: Record<string, unknown> = {}) => {
      if (command === "character.list") return { ok: true, data: { items: [] } };
      if (command === "job.create") return { ok: true, data: ["job_pro_1"] };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ snap: snap() });
    render(<Composer />);
    fireEvent.click(screen.getByRole("button", { name: "Réseaux sociaux" }));
    const menu = await screen.findByRole("menu", { name: "Preset réseau social" });
    fireEvent.click(within(menu).getByRole("menuitemradio", { name: /Instagram Reels/ }));
    expect(screen.getByRole("button", { name: "Instagram Reels 9:16" })).toBeInTheDocument();
    expect(screen.getByTitle("Durée de la vidéo")).toHaveTextContent("6 s");
    expect(screen.getByTitle("Résolution de la vidéo")).toHaveTextContent("1080p");
    expect(screen.getByTitle("Format de la vidéo")).toHaveTextContent("9:16");
    expect(getDraft().socialPreset).toBe("instagram_reel");

    fireEvent.change(document.getElementById("composer-input")!, { target: { value: "Un mannequin marche dans une rue" } });
    fireEvent.click(screen.getByRole("button", { name: "Envoyer (Entrer)" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("job.create", expect.objectContaining({
        kind: "video",
        durationS: 6,
        resolution: "1080p",
        aspectRatio: "9:16",
        prompt: expect.stringContaining("Format Instagram Reels (1080×1920, 9:16)"),
      })),
    );
  });

  it("enregistre et applique un profil personnage avec prompt négatif", async () => {
    const characters: Record<string, unknown>[] = [];
    const invoke = vi.fn(async (command: string, input: Record<string, unknown> = {}) => {
      if (command === "character.list") return { ok: true, data: { items: structuredClone(characters) } };
      if (command === "character.save") {
        const saved = { id: "chr_lea", name: input.name, description: input.description, style: input.style, negative: input.negative, referenceAssetId: null, createdAt: 1, updatedAt: 1 };
        characters.splice(0, characters.length, saved);
        return { ok: true, data: { character: saved, items: structuredClone(characters) } };
      }
      if (command === "library.query") return { ok: true, data: { items: [] } };
      if (command === "job.create") return { ok: true, data: ["job_pro_2"] };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ snap: snap() });
    render(<Composer />);
    fireEvent.click(screen.getByRole("button", { name: "Personnage & style" }));
    fireEvent.click(screen.getByRole("button", { name: "Profils personnages" }));
    const dlg = await screen.findByRole("dialog");
    fireEvent.change(screen.getByLabelText("Nom du personnage"), { target: { value: "Léa" } });
    fireEvent.change(screen.getByLabelText("Description cohérente"), { target: { value: "Détective rousse" } });
    fireEvent.change(screen.getByLabelText("Style cohérent"), { target: { value: "noir cinéma" } });
    fireEvent.change(screen.getByLabelText("À éviter"), { target: { value: "lunettes" } });
    fireEvent.click(within(dlg).getByRole("button", { name: "Enregistrer le profil" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("character.save", expect.objectContaining({
        name: "Léa",
        description: "Détective rousse",
        style: "noir cinéma",
        negative: "lunettes",
      })),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(document.getElementById("composer-character")).toHaveValue("Détective rousse");
    expect(document.getElementById("composer-style")).toHaveValue("noir cinéma");
    expect(document.getElementById("composer-negative")).toHaveValue("lunettes");

    fireEvent.change(document.getElementById("composer-input")!, { target: { value: "Léa enquête sous la pluie" } });
    fireEvent.click(screen.getByRole("button", { name: "Envoyer (Entrer)" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("job.create", expect.objectContaining({
        prompt: expect.stringContaining("Personnage cohérent : Détective rousse. Style cohérent : noir cinéma. À éviter : lunettes."),
      })),
    );
  });
});
