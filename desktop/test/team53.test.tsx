import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { Goals } from "../src/renderer/screens/Goals";
import { Mission, type MissionSnapshot } from "../src/renderer/screens/Mission";
import { setState } from "../src/renderer/lib/store";
import type { AgentProfile, Goal, GoalTask } from "@shared/agent";

const now = Date.now();
function profile(overrides: Partial<AgentProfile> = {}): AgentProfile {
  return {
    id: "prof_research",
    name: "Chercheur",
    role: "Recherche & synthèse",
    instructions: "Croise les sources et cite les URLs.",
    providerId: "openrouter",
    model: "google/gemini-3.5-flash-lite",
    tools: ["web_search", "web_fetch", "read_file"],
    maxSteps: 16,
    color: "#3b82f6",
    enabled: true,
    createdAt: now - 100000,
    updatedAt: now - 100000,
    ...overrides,
  };
}

function task(id: string, title: string, extra: Partial<GoalTask> = {}): GoalTask {
  return {
    id,
    goalId: "goal_1",
    title,
    prompt: `${title} — prompt`,
    dependsOn: [],
    status: "todo",
    position: 0,
    createdAt: now,
    updatedAt: now,
    ...extra,
  };
}

function goal(tasks: GoalTask[]): Goal {
  return {
    id: "goal_1",
    title: "Campagne Aube",
    description: "Packshot et publication.",
    status: "active",
    progress: 0,
    milestones: [],
    autonomy: "auto",
    orchestrating: false,
    tasks,
  };
}

function setInvoke(fn: (command: string, input: Record<string, unknown>) => Promise<unknown> | unknown) {
  const mock = vi.fn(fn);
  (window.muse as unknown as { invoke: typeof mock }).invoke = mock;
  return mock;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null, route: "/goals" });
});

describe("Équipe d'agents spécialisés & parallélisme (Sprint 4)", () => {
  it("affiche les profils, les assignations de tâches et permet d'activer/désactiver un profil", async () => {
    const profiles = [profile(), profile({ id: "prof_writer", name: "Rédacteur", role: "Rédaction", color: "#8b5cf6", tools: [], maxSteps: 12, enabled: false })];
    const tasks = [task("t1", "Rechercher les visuels Aube", { agentId: "prof_research" }), task("t2", "Rédiger la légende", { agentId: "prof_writer", position: 1 })];
    const invoke = setInvoke(async (command, input) => {
      if (command === "goal.list") return { ok: true, data: { items: [goal(tasks)] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      if (command === "agentProfile.list") return { ok: true, data: { items: structuredClone(profiles) } };
      if (command === "agentProfile.toggle") {
        const p = profiles.find((x) => x.id === input.id)!;
        p.enabled = Boolean(input.enabled);
        return { ok: true, data: { id: p.id, enabled: p.enabled, profile: p } };
      }
      if (command === "agent.tools") return { ok: true, data: { items: [{ name: "web_search" }, { name: "write_file" }] } };
      return { ok: true, data: {} };
    });
    render(<Goals />);
    expect(await screen.findByRole("heading", { name: "Équipe d'agents" })).toBeInTheDocument();
    const card = await screen.findByTestId("agent-profile-prof_research");
    expect(card).toHaveTextContent("Chercheur");
    expect(card).toHaveTextContent("Recherche & synthèse");
    expect(card).toHaveTextContent("3 outil(s) autorisé(s)");
    const writer = screen.getByTestId("agent-profile-prof_writer");
    expect(writer).toHaveTextContent("Rédacteur");
    expect(writer).toHaveTextContent("Tous les outils");

    const task1 = screen.getByTestId("goal-task-t1");
    expect(task1).toHaveTextContent("Chercheur");
    expect(screen.getByTestId("goal-task-t2")).toHaveTextContent("Rédacteur");

    fireEvent.click(within(writer).getByRole("switch", { name: "Profil actif" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agentProfile.toggle", { id: "prof_writer", enabled: true }));
  });

  it("crée un profil depuis un modèle prédéfini et l'assigne à une tâche dans le plan", async () => {
    const profiles = [profile()];
    const data = goal([task("t1", "Rechercher les visuels Aube")]);
    const invoke = setInvoke(async (command, input) => {
      if (command === "goal.list") return { ok: true, data: { items: [structuredClone(data)] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      if (command === "agentProfile.list") return { ok: true, data: { items: structuredClone(profiles) } };
      if (command === "agentProfile.save") {
        expect(input.tools).toEqual(expect.arrayContaining(["library_search", "generate_image", "edit_image"]));
        const created = profile({ ...(input as Partial<AgentProfile>), id: "prof_new", name: String(input.name), tools: input.tools as string[] });
        profiles.push(created);
        return { ok: true, data: { id: created.id, profile: created, items: structuredClone(profiles) } };
      }
      if (command === "goal.tasksSet") {
        expect(input).toMatchObject({
          id: "goal_1",
          tasks: [{ title: "Rechercher les visuels Aube", agentId: "prof_research" }],
        });
        return { ok: true, data: { items: [], goal: data } };
      }
      if (command === "agent.tools") return { ok: true, data: { items: [{ name: "web_search" }] } };
      return { ok: true, data: {} };
    });
    render(<Goals />);
    await screen.findByTestId("agent-profile-prof_research");

    // Création depuis le modèle Créatif.
    fireEvent.click(screen.getByRole("button", { name: "Nouveau profil" }));
    const createDialog = await screen.findByRole("dialog");
    fireEvent.click(within(createDialog).getByRole("button", { name: "Créatif" }));
    const nameInput = within(createDialog).getByLabelText("Nom du profil");
    expect(nameInput).toHaveValue("Créatif");
    fireEvent.change(nameInput, { target: { value: "Créatif Aube" } });
    fireEvent.click(within(createDialog).getByRole("button", { name: "Créer le profil" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agentProfile.save", expect.objectContaining({
      name: "Créatif Aube",
      role: "Direction artistique & médias",
      maxSteps: 16,
      color: "#e2557b",
      enabled: true,
    })));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    // Affectation dans l'éditeur de plan.
    const card = screen.getByTestId("goal-card-goal_1");
    fireEvent.click(within(card).getByRole("button", { name: "Modifier le plan" }));
    const planDialog = await screen.findByRole("dialog");
    const agentSelect = within(planDialog).getByLabelText("Agent assigné");
    expect(within(agentSelect).getByRole("option", { name: /Chercheur — Recherche & synthèse/ })).toBeInTheDocument();
    fireEvent.change(agentSelect, { target: { value: "prof_research" } });
    fireEvent.click(within(planDialog).getByRole("button", { name: "Enregistrer le plan" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.tasksSet", expect.objectContaining({ id: "goal_1" })));
  });

  it("supprime un profil après confirmation", async () => {
    const profiles = [profile()];
    const invoke = setInvoke(async (command) => {
      if (command === "goal.list") return { ok: true, data: { items: [] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      if (command === "agentProfile.list") return { ok: true, data: { items: structuredClone(profiles) } };
      if (command === "agentProfile.delete") {
        profiles.length = 0;
        return { ok: true, data: { deleted: true } };
      }
      return { ok: true, data: {} };
    });
    render(<Goals />);
    const card = await screen.findByTestId("agent-profile-prof_research");
    fireEvent.click(within(card).getByRole("button", { name: "Supprimer" }));
    const confirm = await screen.findByRole("dialog");
    expect(within(confirm).getByText("Supprimer ce profil d'agent ?")).toBeInTheDocument();
    fireEvent.click(within(confirm).getByRole("button", { name: "Supprimer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agentProfile.delete", { id: "prof_research" }));
    await waitFor(() => expect(screen.queryByTestId("agent-profile-prof_research")).not.toBeInTheDocument());
  });
});

describe("Mission — profil d'agent sur une exécution", () => {
  it("affiche le nom du profil sur la mission active", async () => {
    const snap: MissionSnapshot = {
      now,
      metrics: { active: 1, approvals: 0, completedToday: 0, failedToday: 0, usage24h: { count: 0, totalTokens: 0, costUsd: 0 }, ideas: 0 },
      activeRuns: [
        { id: "run_team", sessionId: "ses_team", goal: "Rechercher les visuels Aube", status: "running", steps: 1, tokens: 100, createdAt: now - 1000, sessionTitle: "Campagne Aube", agentId: "prof_research", agentName: "Chercheur", agentColor: "#3b82f6" },
      ],
      recentRuns: [],
      approvals: [],
      inbox: [],
      recentAssets: [],
      browser: { running: false, paused: false, url: null, title: null },
    };
    setInvoke(async (command) => (command === "agent.mission" ? { ok: true, data: structuredClone(snap) } : { ok: true, data: {} }));
    render(<Mission />);
    const card = await screen.findByTestId("mission-run-run_team");
    expect(card).toHaveTextContent("Chercheur");
  });
});
