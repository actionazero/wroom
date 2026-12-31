import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { ChatCompareDialog } from "../src/renderer/components/ChatCompare";
import { Composer } from "../src/renderer/screens/Composer";
import { Accounts } from "../src/renderer/screens/Accounts";
import { setState } from "../src/renderer/lib/store";
import { setDraft } from "../src/renderer/lib/composer";
import type { Snapshot } from "@shared/types";

const providers = [
  { id: "ollama", kind: "ollama", label: "Ollama (local)", baseUrl: "http://127.0.0.1:11434", hasKey: false, keyHint: null, chatModel: "gemma4:e2b", imageModel: "", videoModel: "", enabled: true, state: "ready", lastCheckAt: 1, lastError: null, latencyMs: 20, rev: 1, availableModels: ["gemma4:e2b"] },
  { id: "deepseek", kind: "openai", label: "DeepSeek", baseUrl: "https://api.deepseek.com", hasKey: true, keyHint: "…1234", chatModel: "deepseek-flash", imageModel: "", videoModel: "", enabled: true, state: "ready", lastCheckAt: 1, lastError: null, latencyMs: 200, rev: 2, availableModels: ["deepseek-flash"] },
];

function snap(overrides: Partial<Snapshot> = {}): Snapshot {
  return {
    accounts: [],
    proxies: [],
    batches: [],
    settings: {} as Snapshot["settings"],
    engine: { version: "0.43.0" } as Snapshot["engine"],
    capabilities: { "chat.text": true } as Snapshot["capabilities"],
    counts: { unfinished: 0, review: 0, failedUnseen: 0 },
    chains: [],
    recovered: null,
    providers,
    rev: 1,
    ...overrides,
  } as Snapshot;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null, compare: null, jobStreams: {}, jobSteps: {} });
  setDraft({ kind: "chat", prompt: "", chatFiles: [], conversation: null, autoMode: false });
});

describe("ChatCompareDialog", () => {
  it("shows the two model answers side by side", async () => {
    const invoke = vi.fn(async (command: string, input: Record<string, unknown>) => {
      if (command === "job.get") {
        const id = String(input.jobId);
        return {
          ok: true,
          data: {
            job: {
              id, kind: "chat", state: "completed", prompt: "Question ?",
              providerId: id === "job_a" ? "ollama" : "deepseek",
              model: id === "job_a" ? "gemma4:e2b" : "deepseek-flash",
              remoteModel: id === "job_a" ? "gemma4:e2b" : "deepseek-flash",
              resultText: id === "job_a" ? "Réponse du modèle A" : "Réponse du modèle B",
            },
          },
        };
      }
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ compare: { a: "job_a", b: "job_b", modelA: "gemma4:e2b", modelB: "deepseek-flash", prompt: "Question ?" } });
    render(<ChatCompareDialog />);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(await screen.findByText("Réponse du modèle A")).toBeInTheDocument();
    expect(await screen.findByText("Réponse du modèle B")).toBeInTheDocument();
    expect(screen.getAllByText("gemma4:e2b").length).toBeGreaterThan(0);
    expect(screen.getAllByText("deepseek-flash").length).toBeGreaterThan(0);
  });
});

describe("Model comparator launcher", () => {
  it("launches the same prompt on two selected models", async () => {
    const invoke = vi.fn(async (command: string) => {
      if (command === "chat.compare") return { ok: true, data: { comparisonId: "cmp_1", a: "job_a", b: "job_b" } };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ snap: snap() });
    setDraft({ kind: "chat", prompt: "Quelle est la capitale du Maroc ?", chatFiles: [], conversation: null, autoMode: false });
    render(<Composer />);
    const compare = screen.getByRole("button", { name: "Comparer" });
    fireEvent.click(compare);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Lancer la comparaison" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("chat.compare", expect.objectContaining({
      prompt: "Quelle est la capitale du Maroc ?",
      providerIdA: "ollama",
      modelA: "gemma4:e2b",
      providerIdB: "deepseek",
      modelB: "deepseek-flash",
    })));
  });
});

describe("Google Places key card", () => {
  it("saves the key through the server command", async () => {
    const invoke = vi.fn(async (command: string) => {
      if (command === "agent.placesStatus") return { ok: true, data: { configured: false, keyHint: null, provider: "openstreetmap" } };
      if (command === "agent.placesSetKey") return { ok: true, data: { configured: true, keyHint: "…9999", provider: "google_places" } };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ snap: snap({ providers: [] }) });
    render(<Accounts />);
    expect(await screen.findByText(/Lieux — Google Places/)).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Clé API Google Places"), { target: { value: "AIza-test-9999" } });
    fireEvent.click(screen.getByRole("button", { name: "Enregistrer la clé" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.placesSetKey", { apiKey: "AIza-test-9999" }));
    expect(await screen.findByText("Clé configurée")).toBeInTheDocument();
  });
});
