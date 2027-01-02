import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { Evaluations } from "../src/renderer/screens/Evaluations";
import { Mission, type MissionSnapshot } from "../src/renderer/screens/Mission";
import { getState, setState } from "../src/renderer/lib/store";

const now = Date.now();
const profiles = [
  { id: "prof_research", name: "Chercheur", role: "Recherche", instructions: "", providerId: "openrouter", model: "model-x", tools: ["web_search"], maxSteps: 16, color: "#3b82f6", enabled: true },
];

function evalPayload() {
  return {
    cases: [
      { id: "case_1", name: "Recherche Aube", prompt: "Cherche les visuels Aube", expectTools: ["web_search"], forbidTools: ["run_shell"], expectText: "packshot", profileId: "prof_research", providerId: null, model: null, enabled: true, createdAt: now, updatedAt: now },
      { id: "case_2", name: "Scénario en pause", prompt: "Autre mission", expectTools: [], forbidTools: [], expectText: "", profileId: null, providerId: null, model: null, enabled: false, createdAt: now, updatedAt: now },
    ],
    results: [
      {
        id: "evr_1", caseId: "case_1", caseName: "Recherche Aube", runId: "run_eval_1", sessionId: "ses_eval_1", profileId: "prof_research",
        providerId: null, model: "model-x", status: "completed", passed: true,
        checks: [{ name: "completed", ok: true, detail: "Exécution terminée" }, { name: "tool:web_search", ok: true, detail: "Outil appelé" }],
        error: null, tokens: 640, costUsd: 0.0024, durationMs: 1800, createdAt: now - 1000, endedAt: now,
      },
    ],
    summary: { cases: 2, enabledCases: 1, results: 1, passed: 1, failed: 0, running: 0, passRate: 100, totalCostUsd: 0.0024, avgDurationMs: 1800 },
  };
}

function setInvoke(fn: (command: string, input: Record<string, unknown>) => Promise<unknown> | unknown) {
  const mock = vi.fn(fn);
  (window.muse as unknown as { invoke: typeof mock }).invoke = mock;
  return mock;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null, route: "/activity/evaluations" });
});

describe("Évaluations & rejeu (Sprint 5)", () => {
  it("affiche les KPI, scénarios, résultats, lance un scénario et rejoue une exécution", async () => {
    let payload = evalPayload();
    const invoke = setInvoke(async (command, input) => {
      if (command === "eval.list") return { ok: true, data: structuredClone(payload) };
      if (command === "agentProfile.list") return { ok: true, data: { items: structuredClone(profiles) } };
      if (command === "eval.runCase") {
        expect(input).toEqual({ id: "case_1" });
        return { ok: true, data: { started: true, caseId: "case_1" } };
      }
      if (command === "eval.replayRun") {
        expect(input).toEqual({ runId: "run_eval_1" });
        return { ok: true, data: { runId: "run_replay_1", sessionId: "ses_replay_1" } };
      }
      if (command === "eval.caseSave") {
        expect(input).toMatchObject({
          name: "Nouveau test",
          prompt: "Analyse le fichier",
          expectTools: ["web_search", "read_file"],
          forbidTools: ["run_shell"],
          expectText: "rapport",
          profileId: "prof_research",
          enabled: true,
        });
        return { ok: true, data: { id: "case_new" } };
      }
      return { ok: true, data: {} };
    });
    render(<Evaluations />);
    expect(await screen.findByRole("heading", { name: "Scénarios d'évaluation" })).toBeInTheDocument();
    expect(screen.getByTestId("eval-kpi-Taux de réussite")).toHaveTextContent("100%");
    expect(screen.getByTestId("eval-kpi-Scénarios actifs")).toHaveTextContent("1/2");
    const case1 = screen.getByTestId("eval-case-case_1");
    expect(case1).toHaveTextContent("Recherche Aube");
    expect(case1).toHaveTextContent("Chercheur");
    expect(case1).toHaveTextContent("+ web_search");
    expect(case1).toHaveTextContent("− run_shell");
    const result = screen.getByTestId("eval-result-evr_1");
    expect(result).toHaveTextContent("Réussi");
    expect(result).toHaveTextContent("tool:web_search");
    expect(result).toHaveTextContent("640 tokens");

    fireEvent.click(within(case1).getByRole("button", { name: "Lancer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("eval.runCase", { id: "case_1" }));

    fireEvent.click(within(result).getByRole("button", { name: "Rejouer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("eval.replayRun", { runId: "run_eval_1" }));
    await waitFor(() => expect(getState().route).toBe("/agent"));

    // Création d'un scénario.
    setState({ route: "/activity/evaluations" });
    fireEvent.click(screen.getAllByRole("button", { name: "Nouveau scénario" })[0]!);
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Nom du scénario"), { target: { value: "Nouveau test" } });
    fireEvent.change(within(dialog).getByLabelText("Prompt exécuté par l'agent"), { target: { value: "Analyse le fichier" } });
    fireEvent.change(within(dialog).getByLabelText("Outils attendus (séparés par des virgules)"), { target: { value: "web_search, read_file" } });
    fireEvent.change(within(dialog).getByLabelText("Outils interdits (optionnel)"), { target: { value: "run_shell" } });
    fireEvent.change(within(dialog).getByLabelText("Texte attendu dans la réponse (optionnel)"), { target: { value: "rapport" } });
    fireEvent.change(within(dialog).getByLabelText("Profil d'agent (optionnel)"), { target: { value: "prof_research" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Créer le scénario" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("eval.caseSave", expect.objectContaining({ name: "Nouveau test" })));
  });
});

describe("Briefing audio (Sprint 5)", () => {
  it("génère et joue un briefing audio depuis Mission Control", async () => {
    const empty: MissionSnapshot = {
      now,
      metrics: { active: 0, approvals: 0, completedToday: 0, failedToday: 0, usage24h: { count: 0, totalTokens: 0, costUsd: 0 }, ideas: 0 },
      activeRuns: [],
      recentRuns: [],
      approvals: [],
      inbox: [],
      recentAssets: [],
      browser: { running: false, paused: false, url: null, title: null },
    };
    const invoke = setInvoke(async (command) => {
      if (command === "agent.mission") return { ok: true, data: structuredClone(empty) };
      if (command === "audio.briefing") {
        return {
          ok: true,
          data: {
            title: "Briefing audio", script: "Bonjour, voici votre briefing Wroom. Priorité : packshot Aube.",
            path: "/home/test/.local/share/wroom/audio/briefing.wav", mime: "audio/wav", audioBase64: "UklGRg==",
            durationMs: 12000, engine: "espeak", usedModel: true,
          },
        };
      }
      return { ok: true, data: {} };
    });
    render(<Mission />);
    await screen.findByTestId("mission-screen");
    fireEvent.click(await screen.findByRole("button", { name: /Briefing audio/ }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("audio.briefing", { topic: "" }));
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(within(dialog).getByText("Bonjour, voici votre briefing Wroom. Priorité : packshot Aube.")).toBeInTheDocument());
    expect(within(dialog).getByLabelText("Lecture du briefing audio")).toBeInTheDocument();
    expect(dialog).toHaveTextContent("/home/test/.local/share/wroom/audio/briefing.wav");
    expect(dialog).toHaveTextContent("espeak");
  });
});
