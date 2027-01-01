import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { Goals } from "../src/renderer/screens/Goals";
import { setState } from "../src/renderer/lib/store";
import type { Goal, GoalTask, SentinelCapability } from "@shared/agent";

function task(id: string, title: string, status: string, extra: Partial<GoalTask> = {}): GoalTask {
  return {
    id,
    goalId: "goal_1",
    title,
    prompt: `${title} — prompt`,
    dependsOn: [],
    status,
    position: 0,
    createdAt: Date.now(),
    updatedAt: Date.now(),
    ...extra,
  };
}

function goal(overrides: Partial<Goal> = {}): Goal {
  const t1 = task("t1", "Rechercher les visuels Aube", "done", { result: "3 visuels trouvés dans la Bibliothèque.", sessionId: "ses_t1" });
  const t2 = task("t2", "Générer le packshot", "todo", { dependsOn: ["t1"], position: 1 });
  const t3 = task("t3", "Préparer la publication", "todo", { dependsOn: ["t2"], position: 2 });
  return {
    id: "goal_1",
    title: "Campagne Aube",
    description: "Lancer le packshot et préparer Instagram.",
    status: "active",
    progress: 33,
    milestones: [{ text: "Visuel validé" }],
    autonomy: "manual",
    orchestrating: false,
    tasks: [t1, t2, t3],
    ...overrides,
  };
}

function capability(overrides: Partial<SentinelCapability> = {}): SentinelCapability {
  return {
    id: "cap_1",
    tool: "library_publish",
    site: "instagram.com",
    label: "Publication Aube",
    maxUses: 3,
    used: 1,
    remaining: 2,
    expiresAt: Date.now() + 86_400_000,
    revokedAt: null,
    createdAt: Date.now(),
    active: true,
    risk: "external",
    sensitive: true,
    ...overrides,
  };
}

function setInvoke(fn: (command: string, input: Record<string, unknown>) => Promise<unknown> | unknown) {
  const mock = vi.fn(fn);
  (window.muse as unknown as { invoke: typeof mock }).invoke = mock;
  return mock;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("Objectifs orchestrés (Sprint 2)", () => {
  it("affiche le plan DAG, lance une tâche prête et met l'orchestration en pause", async () => {
    let data: Goal = goal({ orchestrating: true, autonomy: "manual" });
    const invoke = setInvoke(async (command, input) => {
      if (command === "goal.list") return { ok: true, data: { items: [structuredClone(data)] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      if (command === "goal.taskRun") {
        const t = data.tasks!.find((x) => x.id === input.id)!;
        t.status = "running";
        t.sessionId = "ses_t2";
        return { ok: true, data: { runId: "run_t2", sessionId: "ses_t2" } };
      }
      if (command === "goal.orchestrate") {
        data.orchestrating = false;
        return { ok: true, data: { goal: structuredClone(data), orchestrating: false, autonomy: data.autonomy } };
      }
      return { ok: true, data: {} };
    });
    render(<Goals />);
    const card = await screen.findByTestId("goal-card-goal_1");
    expect(within(card).getByText("Campagne Aube")).toBeInTheDocument();
    expect(within(card).getByText(/1\/3/)).toBeInTheDocument();
    expect(within(card).getByTestId("goal-task-t1")).toHaveTextContent("Rechercher les visuels Aube");
    expect(within(card).getByTestId("goal-task-t2")).toHaveTextContent("Dépend de #1");
    expect(within(card).getByTestId("goal-task-t2")).toHaveTextContent("À faire");
    expect(within(card).getByRole("button", { name: "Mettre en pause" })).toBeInTheDocument();
    expect(within(card).getByText("Orchestration manuelle")).toBeInTheDocument();

    // La tâche 2 est prête (dépend de la tâche 1 terminée) ; la tâche 3 ne l'est pas.
    const t2 = within(card).getByTestId("goal-task-t2");
    const t3 = within(card).getByTestId("goal-task-t3");
    expect(within(t2).getByRole("button", { name: "Lancer" })).toBeInTheDocument();
    expect(within(t3).queryByRole("button", { name: "Lancer" })).not.toBeInTheDocument();

    fireEvent.click(within(t2).getByRole("button", { name: "Lancer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.taskRun", { id: "t2" }));
    await waitFor(() => expect(within(card).getByTestId("goal-task-t2")).toHaveTextContent("En cours"));
    expect(within(card).getByTestId("goal-task-t2").querySelector("button")).toHaveTextContent("Ouvrir");

    fireEvent.click(within(card).getByRole("button", { name: "Mettre en pause" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.orchestrate", { id: "goal_1", orchestrating: false, autonomy: "manual" }));
  });

  it("décompose un objectif avec l'IA et affiche les nouvelles tâches", async () => {
    let data: Goal = goal({ tasks: [] });
    const invoke = setInvoke(async (command) => {
      if (command === "goal.list") return { ok: true, data: { items: [structuredClone(data)] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      if (command === "goal.plan") {
        data = goal({ progress: 0 });
        return { ok: true, data: { items: structuredClone(data.tasks), goal: structuredClone(data) } };
      }
      return { ok: true, data: {} };
    });
    render(<Goals />);
    const card = await screen.findByTestId("goal-card-goal_1");
    expect(within(card).queryByTestId("goal-task-t1")).not.toBeInTheDocument();
    fireEvent.click(within(card).getByRole("button", { name: "Décomposer avec l'IA" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.plan", { id: "goal_1" }));
    expect(await within(card).findByTestId("goal-task-t1")).toHaveTextContent("Rechercher les visuels Aube");
    expect(within(card).getByRole("button", { name: "Modifier le plan" })).toBeInTheDocument();
  });

  it("modifie le plan de tâches et enregistre les dépendances", async () => {
    const data = goal({ tasks: [] });
    const invoke = setInvoke(async (command, input) => {
      if (command === "goal.list") return { ok: true, data: { items: [structuredClone(data)] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      if (command === "goal.tasksSet") {
        expect(input).toMatchObject({
          id: "goal_1",
          tasks: [
            { title: "Analyser", prompt: "Lire les visuels", dependsOn: [] },
            { title: "Publier", prompt: "Préparer le post", dependsOn: [0] },
          ],
        });
        return { ok: true, data: { items: [], goal: data } };
      }
      return { ok: true, data: {} };
    });
    render(<Goals />);
    const card = await screen.findByTestId("goal-card-goal_1");
    fireEvent.click(within(card).getByRole("button", { name: "Composer le plan" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Ajouter une tâche" }));
    fireEvent.change(within(dialog).getByLabelText("Titre"), { target: { value: "Analyser" } });
    fireEvent.change(within(dialog).getByLabelText("Instructions pour l'agent"), { target: { value: "Lire les visuels" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Ajouter une tâche" }));
    const titles = within(dialog).getAllByLabelText("Titre");
    const prompts = within(dialog).getAllByLabelText("Instructions pour l'agent");
    fireEvent.change(titles[1], { target: { value: "Publier" } });
    fireEvent.change(prompts[1], { target: { value: "Préparer le post" } });
    fireEvent.click(within(dialog).getAllByRole("checkbox").at(-1)!);
    fireEvent.click(within(dialog).getByRole("button", { name: "Enregistrer le plan" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.tasksSet", expect.objectContaining({ id: "goal_1" })));
  });

  it("réessaie une tâche échouée et signale l'attente de l'orchestration", async () => {
    const failed = task("t2", "Générer le packshot", "failed", { dependsOn: ["t1"], error: "Quota fournisseur dépassé.", position: 1 });
    const data = goal({ orchestrating: true, autonomy: "auto", tasks: [task("t1", "Rechercher", "done"), failed] });
    const invoke = setInvoke(async (command, input) => {
      if (command === "goal.list") return { ok: true, data: { items: [structuredClone(data)] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      if (command === "goal.taskRetry") {
        data.tasks![1].status = "todo";
        data.tasks![1].error = null;
        return { ok: true, data: { task: data.tasks![1] } };
      }
      return { ok: true, data: {} };
    });
    render(<Goals />);
    const card = await screen.findByTestId("goal-card-goal_1");
    expect(within(card).getByText(/Orchestration en attente/)).toBeInTheDocument();
    const row = within(card).getByTestId("goal-task-t2");
    expect(row).toHaveTextContent("Échouée");
    expect(row).toHaveTextContent("Quota fournisseur dépassé.");
    fireEvent.click(within(row).getByRole("button", { name: "Réessayer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.taskRetry", { id: "t2" }));
  });

  it("active l'orchestration automatique sur un objectif planifié", async () => {
    const data = goal();
    const invoke = setInvoke(async (command, input) => {
      if (command === "goal.list") return { ok: true, data: { items: [structuredClone(data)] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      if (command === "goal.orchestrate") {
        data.autonomy = String(input.autonomy);
        data.orchestrating = Boolean(input.orchestrating);
        return { ok: true, data: { goal: structuredClone(data) } };
      }
      return { ok: true, data: {} };
    });
    render(<Goals />);
    const card = await screen.findByTestId("goal-card-goal_1");
    fireEvent.click(within(card).getByRole("radio", { name: "Auto" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.orchestrate", { id: "goal_1", orchestrating: false, autonomy: "auto" }));
    await waitFor(() => expect(within(card).getByRole("radio", { name: "Auto" })).toHaveAttribute("aria-checked", "true"));
    fireEvent.click(within(card).getByRole("button", { name: "Orchestrer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("goal.orchestrate", { id: "goal_1", orchestrating: true, autonomy: "auto" }));
  });
});

describe("Capacités Sentinel (Sprint 2)", () => {
  it("affiche les capacités actives, crée une capacité bornée et la révoque", async () => {
    const caps: SentinelCapability[] = [capability()];
    const invoke = setInvoke(async (command, input) => {
      if (command === "goal.list") return { ok: true, data: { items: [] } };
      if (command === "sentinel.list") return { ok: true, data: { items: structuredClone(caps) } };
      if (command === "agent.tools") return { ok: true, data: { items: [{ name: "library_publish" }, { name: "generate_image" }] } };
      if (command === "sentinel.create") {
        expect(input).toEqual({ label: "Génération Aube", tool: "generate_image", site: "", maxUses: 4, ttlHours: 168 });
        const created = capability({ id: "cap_2", tool: "generate_image", site: "", label: "Génération Aube", maxUses: 4, used: 0, remaining: 4, risk: "write" });
        caps.unshift(created);
        return { ok: true, data: { capability: created, items: structuredClone(caps) } };
      }
      if (command === "sentinel.revoke") {
        const hit = caps.find((c) => c.id === input.id);
        if (hit) { hit.active = false; hit.revokedAt = Date.now(); }
        return { ok: true, data: { revoked: true, items: structuredClone(caps) } };
      }
      return { ok: true, data: {} };
    });
    render(<Goals />);
    expect(await screen.findByText("Capacités Sentinel")).toBeInTheDocument();
    const existing = await screen.findByTestId("sentinel-cap-cap_1");
    expect(existing).toHaveTextContent("Publication Aube");
    expect(existing).toHaveTextContent("library_publish");
    expect(existing).toHaveTextContent("instagram.com");
    expect(existing).toHaveTextContent("1/3 utilisations");
    expect(existing).toHaveTextContent("Externe");

    fireEvent.click(screen.getByRole("button", { name: "Nouvelle capacité" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Libellé"), { target: { value: "Génération Aube" } });
    fireEvent.change(within(dialog).getByLabelText("Outil"), { target: { value: "generate_image" } });
    fireEvent.change(within(dialog).getByLabelText("Quota d'utilisations"), { target: { value: "4" } });
    fireEvent.change(within(dialog).getByLabelText("Validité"), { target: { value: "168" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Créer la capacité" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("sentinel.create", { label: "Génération Aube", tool: "generate_image", site: "", maxUses: 4, ttlHours: 168 }));
    expect(await screen.findByTestId("sentinel-cap-cap_2")).toHaveTextContent("Génération Aube");
    expect(screen.getByTestId("sentinel-cap-cap_2")).toHaveTextContent("0/4 utilisations");

    const existingRow = screen.getByTestId("sentinel-cap-cap_1");
    fireEvent.click(within(existingRow).getByRole("button", { name: "Révoquer" }));
    const confirm = await screen.findByRole("dialog");
    expect(within(confirm).getByText("Révoquer cette capacité ?")).toBeInTheDocument();
    fireEvent.click(within(confirm).getByRole("button", { name: "Révoquer" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("sentinel.revoke", { id: "cap_1" }));
    await waitFor(() => expect(screen.queryByTestId("sentinel-cap-cap_1")).not.toBeInTheDocument());
    expect(screen.getByText("Capacités inactives (1)")).toBeInTheDocument();
  });

  it("valide le quota avant de créer une capacité", async () => {
    const invoke = setInvoke(async (command) => {
      if (command === "goal.list") return { ok: true, data: { items: [] } };
      if (command === "sentinel.list") return { ok: true, data: { items: [] } };
      return { ok: true, data: {} };
    });
    render(<Goals />);
    await screen.findByText("Aucune capacité Sentinel. Créez-en une pour laisser l'agent utiliser un outil soumis à approbation sans confirmation, dans une limite de quota et de durée.");
    fireEvent.click(screen.getByRole("button", { name: "Nouvelle capacité" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Quota d'utilisations"), { target: { value: "-2" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Créer la capacité" }));
    expect(await within(dialog).findByText("Le quota doit être un entier positif ou nul (0 = illimité).")).toBeInTheDocument();
    expect(invoke).not.toHaveBeenCalledWith("sentinel.create", expect.anything());
  });
});
