import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { Mission, type MissionSnapshot } from "../src/renderer/screens/Mission";
import { setState } from "../src/renderer/lib/store";

const now = Date.now();
function snapshot(overrides: Partial<MissionSnapshot> = {}): MissionSnapshot {
  return {
    now,
    metrics: { active: 1, approvals: 1, completedToday: 1, failedToday: 0, usage24h: { count: 2, totalTokens: 3400, costUsd: 0.004 }, ideas: 1 },
    activeRuns: [
      {
        id: "run_active", sessionId: "ses_aube", goal: "Générer puis publier le visuel Aube", status: "running", steps: 2, tokens: 1400,
        createdAt: now - 60_000, sessionTitle: "Campagne Aube", project: "Campagne Aube", model: "google/gemini-3.5-flash-lite", costUsd: 0.0012,
        plan: { steps: ["Générer le visuel", "Publier après accord"], current: 1 },
        stepsPreview: [{ ts: now - 10_000, kind: "tool", tool: "generate_image", status: "ok", durationMs: 850 }],
      },
    ],
    recentRuns: [
      { id: "run_done", sessionId: "ses_aube", goal: "Analyser Meta Ads", status: "completed", steps: 3, tokens: 900, createdAt: now - 3_600_000, endedAt: now - 3_500_000, sessionTitle: "Campagne Aube", result: "CTR 2,43 %" },
    ],
    approvals: [
      { id: "apr_1", tool: "library_publish", arguments: { asset_id: "ast_aube", target: "instagram" }, taskId: "run_active", runId: "run_active", site: "instagram.com", createdAt: now - 5_000, goal: "Générer puis publier le visuel Aube", sessionId: "ses_aube", sessionTitle: "Campagne Aube" },
    ],
    inbox: [
      { id: "approval:apr_1", kind: "approval", ts: now - 5_000, approvalId: "apr_1", tool: "library_publish", arguments: { asset_id: "ast_aube", target: "instagram" }, site: "instagram.com", runId: "run_active", sessionId: "ses_aube", goal: "Générer puis publier le visuel Aube", sessionTitle: "Campagne Aube" },
      { id: "run:run_done", kind: "result", ts: now - 3_500_000, runId: "run_done", sessionId: "ses_aube", status: "completed", goal: "Analyser Meta Ads", sessionTitle: "Campagne Aube", result: "CTR 2,43 %", steps: 3, tokens: 900 },
      { id: "idea:idea_1", kind: "suggestion", ts: now - 60_000, ideaId: "idea_1", title: "Décliner Aube en Story", body: "Version 9:16 pour Instagram." },
    ],
    recentAssets: [],
    browser: { running: false, paused: false, url: null, title: null },
    ...overrides,
  };
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("Mission Control & Inbox (Sprint 1)", () => {
  it("affiche les KPI, la mission en direct, l'inbox et résout une approbation", async () => {
    const data = snapshot();
    const invoke = vi.fn(async (command: string, input: Record<string, unknown> = {}) => {
      if (command === "agent.mission") return { ok: true, data: structuredClone(data) };
      if (command === "computer.resolveApproval") {
        data.approvals = data.approvals.filter((a) => a.id !== input.id);
        data.inbox = data.inbox.filter((i) => !(i.kind === "approval" && i.approvalId === input.id));
        data.metrics = { ...data.metrics, approvals: 0 };
        return { ok: true, data: { resolved: true } };
      }
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    render(<Mission />);
    expect(await screen.findByRole("heading", { name: "Mission Control" })).toBeInTheDocument();
    expect(await screen.findByTestId("mission-kpi-Missions actives")).toHaveTextContent("1");
    expect(screen.getByTestId("mission-run-run_active")).toHaveTextContent("Générer le visuel");
    const approval = screen.getByTestId("mission-approval-apr_1");
    expect(approval).toHaveTextContent("Publier un média");
    expect(approval).toHaveTextContent("instagram.com");
    expect(screen.getByTestId("mission-suggestion-idea_1")).toHaveTextContent("Décliner Aube en Story");
    expect(screen.getByTestId("mission-inbox-run:run_done")).toHaveTextContent("CTR 2,43 %");

    fireEvent.click(within(approval).getByRole("button", { name: "Pour cette tâche" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_1", allow: true, scope: "task" }));
    await waitFor(() => expect(screen.queryByTestId("mission-approval-apr_1")).not.toBeInTheDocument());
  });

  it("affiche un état vide clair quand aucune mission ni approbation n'existe", async () => {
    const empty = snapshot({ metrics: { active: 0, approvals: 0, completedToday: 0, failedToday: 0, usage24h: { count: 0, totalTokens: 0, costUsd: 0 }, ideas: 0 }, activeRuns: [], recentRuns: [], approvals: [], inbox: [], recentAssets: [] });
    const invoke = vi.fn(async (command: string) => (command === "agent.mission" ? { ok: true, data: structuredClone(empty) } : { ok: true, data: {} }));
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    render(<Mission />);
    expect(await screen.findByText("Aucune mission en cours")).toBeInTheDocument();
    expect(screen.getByText("Inbox vide")).toBeInTheDocument();
    expect(screen.getByText("Aucun média dans la Bibliothèque.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Créer une campagne visuelle/ })).toBeInTheDocument();
  });
});

