import { describe, it, expect, beforeEach, vi, type Mock } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { Agent } from "../src/renderer/screens/Agent";
import { Goals } from "../src/renderer/screens/Goals";
import { Activity } from "../src/renderer/screens/Activity";
import { Automations } from "../src/renderer/screens/Automations";
import { ComputerApprovalDialog } from "../src/renderer/components/ComputerApproval";
import { setState } from "../src/renderer/lib/store";
import type { Snapshot } from "@shared/types";
import { Composer } from "../src/renderer/screens/Composer";
import { getDraft, setDraft } from "../src/renderer/lib/composer";
import { registerAgentSend } from "../src/renderer/lib/agentBridge";

function setInvoke(fn: (command: string, input: Record<string, unknown>) => Promise<unknown>): Mock {
  const mock = vi.fn(fn);
  (window.muse as unknown as { invoke: Mock }).invoke = mock;
  return mock;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("Agent screen", () => {
  it("shows the empty state and starts a run with the typed goal", async () => {
    const invoke = setInvoke(async (command) => {
      if (command === "agent.sessions") return { ok: true, data: { items: [] } };
      if (command === "agent.settings") return { ok: true, data: { maxSteps: 12, heartbeatEnabled: false, heartbeatIntervalMin: 60, heartbeatQuietStart: "22:00", heartbeatQuietEnd: "08:00", searxUrl: "", embeddingModel: "nomic-embed-text", voiceModelPath: "", voicePiperModel: "", voiceLang: "fr", browserPort: 9333, allowUnsandboxed: false, inboundWebhookSecret: "secret" } };
      if (command === "agent.start") return { ok: true, data: { runId: "run_1", sessionId: "ses_1" } };
      if (command === "agent.session") return { ok: true, data: { session: { id: "ses_1", title: "Test" }, messages: [], runs: [] } };
      return { ok: true, data: {} };
    });
    render(<Agent />);
    expect(await screen.findByText("Que voulez-vous accomplir ?")).toBeInTheDocument();
    const textarea = screen.getByPlaceholderText(/Décrivez votre objectif/);
    fireEvent.change(textarea, { target: { value: "Résume mes objectifs" } });
    fireEvent.click(screen.getByRole("button", { name: "Envoyer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.start", { prompt: "Résume mes objectifs", sessionId: undefined, employeeId: undefined, providerId: undefined, model: undefined, reasoningEffort: "auto" }));
  });
});

describe("Agent dictation toggle", () => {
  it("starts recording, stops it and appends the transcribed text", async () => {
    const invoke = setInvoke(async (command) => {
      if (command === "agent.sessions") return { ok: true, data: { items: [] } };
      if (command === "agent.settings") return { ok: true, data: { reasoningEffort: "auto" } };
      if (command === "voice.recordStart") return { ok: true, data: { recording: true } };
      if (command === "voice.recordStop") return { ok: true, data: { text: "bonjour tout le monde" } };
      return { ok: true, data: {} };
    });
    render(<Agent />);
    fireEvent.click(await screen.findByRole("button", { name: "Activer la dictée" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("voice.recordStart", {}));
    fireEvent.click(await screen.findByRole("button", { name: "Désactiver la dictée" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("voice.recordStop", {}));
    await waitFor(() => expect(screen.getByPlaceholderText(/Décrivez votre objectif/)).toHaveValue("bonjour tout le monde"));
  });
});

describe("Agent model picker", () => {
  it("lists every detected model of enabled providers and sends the chosen one", async () => {
    const invoke = setInvoke(async (command) => {
      if (command === "agent.sessions") return { ok: true, data: { items: [] } };
      if (command === "agent.start") return { ok: true, data: { runId: "run_m", sessionId: "ses_m" } };
      if (command === "agent.session") return { ok: true, data: { session: { id: "ses_m", title: "Test" }, messages: [], runs: [] } };
      return { ok: true, data: {} };
    });
    const mk = (id: string, label: string, chatModel: string, availableModels: string[], enabled = true) => ({
      id, kind: id === "ollama" ? "ollama" : "openai", label, baseUrl: "http://x", hasKey: id !== "ollama", keyHint: null,
      chatModel, imageModel: "", videoModel: "", enabled, state: "ready", lastCheckAt: null, lastError: null, latencyMs: null, rev: 1, availableModels,
    });
    setState({
      approval: null, toasts: [], ready: true, live: "",
      snap: {
        providers: [
          mk("ollama", "Ollama (local)", "gemma4:e2b", ["gemma4:e2b", "qwen3:8b"]),
          mk("openrouter", "OpenRouter", "google/gemini-3.5-flash-lite", ["google/gemini-3.5-flash-lite", "anthropic/claude-sonnet-4"]),
          mk("deepseek", "DeepSeek", "deepseek-flash", ["deepseek-flash"], false),
        ],
      } as unknown as Snapshot,
    });
    render(<Agent />);
    fireEvent.click(await screen.findByRole("button", { name: "Modèle" }));
    expect(await screen.findByRole("option", { name: "qwen3:8b" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "anthropic/claude-sonnet-4" })).toBeInTheDocument();
    expect(screen.queryByRole("option", { name: "deepseek-flash" })).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Rechercher un modèle…"), { target: { value: "claude" } });
    expect(screen.queryByRole("option", { name: "qwen3:8b" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("option", { name: "anthropic/claude-sonnet-4" }));
    expect(screen.getByRole("button", { name: "Modèle" })).toHaveTextContent("OpenRouter · anthropic/claude-sonnet-4");
    fireEvent.change(screen.getByLabelText("Raisonnement"), { target: { value: "high" } });
    fireEvent.change(screen.getByPlaceholderText(/Décrivez votre objectif/), { target: { value: "Teste ce modèle" } });
    fireEvent.click(screen.getByRole("button", { name: "Envoyer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.start", expect.objectContaining({ providerId: "openrouter", model: "anthropic/claude-sonnet-4", reasoningEffort: "high" })));
    expect(invoke).toHaveBeenCalledWith("agent.settingsSet", { key: "reasoningEffort", value: "high" });
  });
});

describe("Studio composer — mode Agent intégré", () => {
  it("bascule en mode Agent et envoie l'objectif au moteur agent", async () => {
    setDraft({ kind: "image", prompt: "", references: [], chatFiles: [], conversation: null });
    let sent = "";
    const unregister = registerAgentSend(async (text) => {
      sent = text;
      return true;
    });
    try {
      render(<Composer />);
      fireEvent.click(screen.getByRole("radio", { name: "Agent" }));
      expect(getDraft().kind).toBe("agent");
      const textarea = screen.getByPlaceholderText(/Décrivez votre objectif/);
      fireEvent.change(textarea, { target: { value: "Fais le point sur mes objectifs" } });
      fireEvent.click(screen.getByRole("button", { name: "Envoyer (Entrer)" }));
      await waitFor(() => expect(sent).toBe("Fais le point sur mes objectifs"));
      expect(getDraft().prompt).toBe("");
    } finally {
      unregister();
      setDraft({ kind: "image" });
    }
  });
});

describe("Goals screen", () => {
  it("lists goals and launches the agent on one", async () => {
    const invoke = setInvoke(async (command) => {
      if (command === "goal.list") return { ok: true, data: { items: [{ id: "goal_1", title: "Apprendre Rust", description: "Lire la doc", status: "active", progress: 40, milestones: [{ text: "Chapitre 1" }] }] } };
      if (command === "goal.run") return { ok: true, data: { runId: "run_2" } };
      return { ok: true, data: {} };
    });
    render(<Goals />);
    expect(await screen.findByText("Apprendre Rust")).toBeInTheDocument();
    expect(screen.getByText("40 %")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Faire avancer par l'agent" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.run", { id: "goal_1" }));
  });

  it("opens the goal creation dialog", async () => {
    setInvoke(async () => ({ ok: true, data: { items: [] } }));
    render(<Goals />);
    expect(await screen.findByText("Aucun objectif pour l'instant")).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole("button", { name: "Nouvel objectif" })[0]!);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByLabelText("Titre")).toBeInTheDocument();
  });
});

describe("Activity screen", () => {
  it("shows the audit log and filters by search", async () => {
    setInvoke(async (command) => {
      if (command === "agent.audit") return { ok: true, data: { items: [
        { id: 1, ts: 1800000000000, kind: "tool", tool: "web_search", decision: "allowed", status: "ok", result: "3 résultats", durationMs: 42, arguments: { query: "wroom" } },
        { id: 2, ts: 1800000001000, kind: "run", decision: "completed", status: "completed", result: "Terminé" },
      ] } };
      return { ok: true, data: {} };
    });
    render(<Activity />);
    expect((await screen.findAllByText("web_search")).length).toBeGreaterThan(0);
    expect(screen.getByText("Terminé")).toBeInTheDocument();
    fireEvent.change(screen.getByPlaceholderText(/Rechercher outil/), { target: { value: "web_search" } });
    await waitFor(() => expect(screen.queryByText("Terminé")).not.toBeInTheDocument());
    expect(screen.getAllByText("web_search").length).toBeGreaterThan(0);
  });
});

describe("Agent approval dialog", () => {
  it("renders a generic agent tool approval request", async () => {
    const invoke = setInvoke(async () => ({ ok: true, data: { resolved: true } }));
    setState({ approval: { id: "apr_tool", kind: "agent", tool: "run_shell", arguments: { command: "ls -la" } } });
    render(<ComputerApprovalDialog />);
    expect(screen.getByText("Approbation d'outil")).toBeInTheDocument();
    expect(screen.getByText("Exécuter une commande")).toBeInTheDocument();
    expect(screen.getByTestId("computer-approval-args")).toHaveTextContent("ls -la");
    expect(screen.getByText(/sandbox/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Autoriser" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_tool", allow: true }));
  });

  it("can always allow an agent tool from the dialog", async () => {
    const invoke = setInvoke(async () => ({ ok: true, data: { resolved: true } }));
    setState({ approval: { id: "apr_always", kind: "agent", tool: "write_file", arguments: { path: "a.txt", content: "x" } } });
    render(<ComputerApprovalDialog />);
    fireEvent.click(screen.getByRole("button", { name: "Toujours autoriser cet outil" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.policySet", { tool: "write_file", policy: "allow" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_always", allow: true }));
  });

  it("clears the approval when the server signals resolution", async () => {
    setState({ approval: { id: "apr_gone", kind: "agent", tool: "run_shell", arguments: {} } });
    const { applyEvents } = await import("../src/renderer/lib/store");
    applyEvents([{ type: "approval.resolved", payload: { id: "apr_gone" }, rev: 0 }]);
    expect((await import("../src/renderer/lib/store")).getState().approval).toBeNull();
  });
});

describe("Automations screen", () => {
  it("shows the empty state and opens the creation dialog", async () => {
    setInvoke(async (command) => {
      if (command === "workflow.list") return { ok: true, data: { items: [] } };
      if (command === "agent.settings") return { ok: true, data: { maxSteps: 12, heartbeatEnabled: false, heartbeatIntervalMin: 60, heartbeatQuietStart: "22:00", heartbeatQuietEnd: "08:00", searxUrl: "", embeddingModel: "nomic-embed-text", voiceModelPath: "", voicePiperModel: "", voiceLang: "fr", browserPort: 9333, allowUnsandboxed: false, allowPrivateNetwork: false, retentionDays: 90, memoryReflection: true, maxTokensPerRun: 60000, purchaseGuard: true, blockedDomains: "", inboundWebhookSecret: "secret" } };
      return { ok: true, data: {} };
    });
    render(<Automations />);
    expect(await screen.findByText("Aucune automatisation")).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole("button", { name: "Nouvelle automatisation" })[0]!);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByLabelText("Prompt exécuté par l'agent")).toBeInTheDocument();
  });
});

describe("Streaming state", () => {
  it("accumulates agent.delta events and clears on assistant message", async () => {
    const { applyEvents, getState, setState: setStore } = await import("../src/renderer/lib/store");
    setStore({ streamText: "", streamRunId: null });
    applyEvents([{ type: "agent.run", payload: { run: { id: "run_s", status: "running" } }, rev: 0 }]);
    applyEvents([{ type: "agent.delta", payload: { runId: "run_s", delta: "Bon" }, rev: 0 }, { type: "agent.delta", payload: { runId: "run_s", delta: "jour" }, rev: 0 }]);
    expect(getState().streamText).toBe("Bonjour");
    expect(getState().streamRunId).toBe("run_s");
    applyEvents([{ type: "agent.message", payload: { message: { role: "assistant", content: "Bonjour", runId: "run_s" } }, rev: 0 }]);
    expect(getState().streamText).toBe("");
  });
});
