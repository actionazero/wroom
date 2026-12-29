import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { Accounts } from "../src/renderer/screens/Accounts";
import { Onboarding } from "../src/renderer/screens/Onboarding";
import { setState } from "../src/renderer/lib/store";
import type { ProviderView, Snapshot } from "@shared/types";

const providers: ProviderView[] = [
  { id: "ollama", kind: "ollama", label: "Ollama (local)", baseUrl: "http://127.0.0.1:11434", hasKey: false, keyHint: null, chatModel: "gemma4:e2b", imageModel: "", videoModel: "", enabled: true, state: "ready", lastCheckAt: 1, lastError: null, latencyMs: 35, rev: 1 },
  { id: "openrouter", kind: "openrouter", label: "OpenRouter", baseUrl: "https://openrouter.ai/api/v1", hasKey: true, keyHint: "…9992", chatModel: "google/gemini-3.5-flash-lite", imageModel: "google/gemini-3.1-flash-image", videoModel: "meta/muse-video-2", enabled: true, state: "unknown", lastCheckAt: null, lastError: null, latencyMs: null, rev: 2 },
];

function fakeSnapshot(overrides: Partial<Snapshot> = {}): Snapshot {
  return {
    accounts: [],
    proxies: [],
    batches: [],
    settings: {
      onboardingStep: 0,
      riskAccepted: false,
      libraryDir: "/home/test/Pictures/Wroom",
      perAccountConcurrency: 1,
      globalConcurrency: 4,
      preSubmitRetries: 2,
      notifications: true,
      launchAtLogin: false,
      displayMode: "auto",
      lastRoute: "/studio",
      closeToTrayExplained: false,
      apiEnabled: false,
      apiPort: 47821,
      apiAccess: "local",
      apiNamedHost: "",
      apiDomainEnabled: false,
      apiDomainHost: "",
      apiDomainProxy: "managed",
      extendMaxSteps: 6,
      bridgeHttpEnabled: true,
      concurrencyUiPages: 8,
      language: "fr",
      updateCheck: true,
      computerEnabled: false,
      computerScope: "ask",
    },
    engine: { connected: true, uiChangedKinds: [], vibesUiChanged: false, diskFreeBytes: null, diskState: "ok", gpuCompositing: true, osTransparency: true, osReducedMotion: false, version: "0.2.2" },
    capabilities: {} as Snapshot["capabilities"],
    counts: { unfinished: 0, review: 0, failedUnseen: 0 },
    chains: [],
    recovered: null,
    providers,
    employees: [],
    rev: 1,
    ...overrides,
  } as Snapshot;
}

describe("Providers screen", () => {
  it("lists configured providers and their models", () => {
    setState({ snap: fakeSnapshot(), ready: true, pulls: {}, toasts: [] });
    render(<Accounts />);
    expect(screen.getByRole("heading", { name: "Fournisseurs & moteurs" })).toBeInTheDocument();
    expect(screen.getAllByText("Ollama (local)").length).toBeGreaterThan(0);
    expect(screen.getAllByText("OpenRouter").length).toBeGreaterThan(0);
    expect(screen.getByText("meta/muse-video-2")).toBeInTheDocument();
    expect(screen.getAllByText(/Clé API configurée/).length).toBeGreaterThan(0);
  });

  it("opens the add-provider dialog", () => {
    setState({ snap: fakeSnapshot(), ready: true, pulls: {}, toasts: [] });
    render(<Accounts />);
    fireEvent.click(screen.getAllByRole("button", { name: /Ajouter un fournisseur/ })[0]!);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByLabelText("Nom du fournisseur")).toBeInTheDocument();
    expect(screen.getByLabelText("URL de base")).toBeInTheDocument();
  });

  it("detects models and saves forced models from the picker", async () => {
    setState({ snap: fakeSnapshot(), ready: true, pulls: {}, toasts: [] });
    const invoke = vi.fn(async (command: string) => {
      if (command === "provider.detectModels") {
        const provider = { ...providers[1]!, forceModels: false, availableModels: ["google/gemini-3.5-flash-lite", "black-forest-labs/flux.2-pro"], modelsCheckedAt: Date.now(), modelsError: null };
        return { ok: true, data: { providerId: "openrouter", models: provider.availableModels, chat: ["google/gemini-3.5-flash-lite"], image: ["black-forest-labs/flux.2-pro"], video: [], count: 2, detectedAt: Date.now(), provider } };
      }
      if (command === "provider.setModels") return { ok: true, data: { ...providers[1], forceModels: true } };
      return { ok: true, data: null };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    render(<Accounts />);
    fireEvent.click(screen.getAllByRole("button", { name: "Détecter les modèles" })[1]!);
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText(/Modèles détectés — OpenRouter/)).toBeInTheDocument();
    const imageInput = screen.getByLabelText("Modèle d'image");
    fireEvent.change(imageInput, { target: { value: "custom/forced-image" } });
    expect(await screen.findByRole("alert")).toHaveTextContent(/custom\/forced-image/);
    fireEvent.click(screen.getByRole("switch", { name: "Forcer les modèles" }));
    fireEvent.click(screen.getByRole("button", { name: "Enregistrer les modèles" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("provider.setModels", expect.objectContaining({ id: "openrouter", imageModel: "custom/forced-image", forceModels: true })));
  });

  it("opens the Ollama model download dialog", () => {
    setState({ snap: fakeSnapshot(), ready: true, pulls: {}, toasts: [] });
    render(<Accounts />);
    fireEvent.click(screen.getByRole("button", { name: "Télécharger un modèle" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText("Télécharger un modèle Ollama")).toBeInTheDocument();
    expect(screen.getByLabelText("Nom du modèle (ex. gemma4:e2b)")).toHaveValue("gemma4:e2b");
  });
});

describe("Onboarding screen", () => {
  it("starts in French and requires the acknowledgement checkbox", () => {
    setState({ snap: fakeSnapshot(), ready: true, pulls: {}, toasts: [] });
    render(<Onboarding />);
    expect(screen.getByText("Bienvenue dans Wroom")).toBeInTheDocument();
    const next = screen.getByRole("button", { name: "Continuer" });
    expect(next).toBeDisabled();
    fireEvent.click(screen.getByRole("checkbox"));
    expect(next).toBeEnabled();
  });
});
