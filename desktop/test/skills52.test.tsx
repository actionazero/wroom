import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { Connectors } from "../src/renderer/screens/Connectors";
import { Mission, type MissionSnapshot } from "../src/renderer/screens/Mission";
import { getState, setState } from "../src/renderer/lib/store";
import type { SkillTool } from "@shared/agent";

const now = Date.now();
function skill(overrides: Partial<SkillTool> = {}): SkillTool {
  return {
    id: "skl_auto",
    name: "proc_packshot_aube",
    description: "Procédure apprise automatiquement — Campagne Aube",
    language: "procedure",
    code: "## Objectif\nGénérer le packshot Aube\n## Étapes\n1. Chercher un visuel\n2. Retoucher au format Instagram",
    enabled: true,
    source: "auto",
    sourceRunId: "run_packshot",
    usageCount: 4,
    successCount: 3,
    failureCount: 1,
    lastUsedAt: now - 1000,
    version: 2,
    createdAt: now - 100000,
    updatedAt: now - 5000,
    ...overrides,
  };
}

function setInvoke(fn: (command: string, input: Record<string, unknown>) => Promise<unknown> | unknown) {
  const mock = vi.fn(fn);
  (window.muse as unknown as { invoke: typeof mock }).invoke = mock;
  return mock;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null, route: "/connectors" });
});

describe("Compétences V2 (Sprint 3)", () => {
  it("affiche les compétences apprises, leurs statistiques, le détail et l'activation", async () => {
    const skills: SkillTool[] = [
      skill(),
      skill({ id: "skl_manual", name: "script_export", description: "Script manuel", language: "bash", source: "manual", enabled: true, code: "echo ok", usageCount: 0, successCount: 0, failureCount: 0, version: 1 }),
      skill({ id: "skl_off", name: "proc_off", description: "Procédure désactivée", source: "learned", enabled: false, version: 1 }),
    ];
    const settings = { autoLearnSkills: true, memoryReflection: true };
    const invoke = setInvoke(async (command, input) => {
      if (command === "connector.kinds") return { ok: true, data: { items: [] } };
      if (command === "connector.list") return { ok: true, data: { items: [] } };
      if (command === "mcpServer.list") return { ok: true, data: { items: [] } };
      if (command === "agent.tools") return { ok: true, data: { items: [] } };
      if (command === "skill.list") return { ok: true, data: { items: structuredClone(skills) } };
      if (command === "agent.settings") return { ok: true, data: { ...settings } };
      if (command === "memory.list") return { ok: true, data: { items: [] } };
      if (command === "skill.toggle") {
        const s = skills.find((x) => x.id === input.id)!;
        s.enabled = Boolean(input.enabled);
        return { ok: true, data: { id: s.id, enabled: s.enabled, skill: s } };
      }
      if (command === "agent.settingsSet") {
        if (input.key === "autoLearnSkills") settings.autoLearnSkills = Boolean(input.value);
        return { ok: true, data: { ...settings } };
      }
      return { ok: true, data: {} };
    });
    render(<Connectors initialTab="tools" />);
    expect(await screen.findByRole("heading", { name: "Compétences & outils personnalisés" })).toBeInTheDocument();

    const autoRow = await screen.findByTestId("skill-row-skl_auto");
    expect(autoRow).toHaveTextContent("skill_proc_packshot_aube");
    expect(autoRow).toHaveTextContent("Auto");
    expect(autoRow).toHaveTextContent("v2");
    expect(autoRow).toHaveTextContent("Utilisée 4 fois · 75% de réussite");
    expect(screen.getByTestId("skill-row-skl_manual")).toHaveTextContent("Jamais utilisée");
    expect(screen.getByTestId("skill-row-skl_off")).toHaveTextContent("Apprise");

    // Détail : instructions complètes et métadonnées.
    fireEvent.click(within(autoRow).getByRole("button", { name: "Voir" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("skill_proc_packshot_aube")).toBeInTheDocument();
    expect(within(dialog).getByText("Procédure réutilisable")).toBeInTheDocument();
    expect(within(dialog).getByText(/Générer le packshot Aube/)).toBeInTheDocument();
    expect(within(dialog).getByText("Utilisée 4 fois · 75% de réussite")).toBeInTheDocument();
    fireEvent.click(within(dialog).getAllByRole("button", { name: "Fermer" }).at(-1)!);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    // Activation / désactivation d'une compétence.
    const offRow = screen.getByTestId("skill-row-skl_off");
    const toggle = within(offRow).getByRole("switch", { name: "Compétence activée" });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    fireEvent.click(toggle);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("skill.toggle", { id: "skl_off", enabled: true }));

    // Interrupteur d'apprentissage automatique.
    const autoSwitch = screen.getByRole("switch", { name: "Apprentissage automatique des procédures" });
    expect(autoSwitch).toHaveAttribute("aria-checked", "true");
    fireEvent.click(autoSwitch);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.settingsSet", { key: "autoLearnSkills", value: false }));
    await waitFor(() => expect(autoSwitch).toHaveAttribute("aria-checked", "false"));
  });

  it("ouvre le Studio Agent sur un résultat et affiche une compétence apprise dans l'Inbox Mission", async () => {
    const snap: MissionSnapshot = {
      now,
      metrics: { active: 0, approvals: 0, completedToday: 0, failedToday: 0, usage24h: { count: 0, totalTokens: 0, costUsd: 0 }, ideas: 0 },
      activeRuns: [],
      recentRuns: [],
      approvals: [],
      inbox: [
        { id: "skill:skl_auto", kind: "skill", ts: now - 2000, skillId: "skl_auto", title: "proc_packshot_aube", body: "Procédure apprise automatiquement — Campagne Aube", source: "auto", version: 2 },
      ],
      recentAssets: [],
      browser: { running: false, paused: false, url: null, title: null },
    };
    setInvoke(async (command) => {
      if (command === "agent.mission") return { ok: true, data: structuredClone(snap) };
      return { ok: true, data: {} };
    });
    render(<Mission />);
    const card = await screen.findByTestId("mission-skill-skl_auto");
    expect(card).toHaveTextContent("Compétence apprise");
    expect(card).toHaveTextContent("proc_packshot_aube");
    expect(card).toHaveTextContent("Procédure apprise automatiquement");
    expect(card).toHaveTextContent("v2 · Auto");
    fireEvent.click(within(card).getByRole("button", { name: "Voir les compétences" }));
    await waitFor(() => expect(getState().route).toBe("/connectors/tools"));
  });
});
