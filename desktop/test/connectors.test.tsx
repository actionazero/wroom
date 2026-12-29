import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { Connectors } from "../src/renderer/screens/Connectors";
import { setState } from "../src/renderer/lib/store";

const kinds = [{ kind: "telegram", label: "Telegram", description: "Bot Telegram", fields: [{ name: "token", label: "Jeton", secret: true, required: true }] }];

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
  const invoke = vi.fn(async (command: string) => {
    if (command === "connector.kinds") return { ok: true, data: { items: kinds } };
    if (command === "connector.list") return { ok: true, data: { items: [] } };
    if (command === "mcpServer.list") return { ok: true, data: { items: [] } };
    if (command === "agent.tools") return { ok: true, data: { items: [] } };
    if (command === "skill.list") return { ok: true, data: { items: [] } };
    if (command === "memory.list") return { ok: true, data: { items: [] } };
    if (command === "agent.settings") return { ok: true, data: { maxSteps: 12, heartbeatEnabled: false, heartbeatIntervalMin: 60, heartbeatQuietStart: "22:00", heartbeatQuietEnd: "08:00", searxUrl: "", embeddingModel: "nomic-embed-text", voiceModelPath: "", voicePiperModel: "", voiceLang: "fr", browserPort: 9333, allowUnsandboxed: false, allowPrivateNetwork: false, retentionDays: 90, inboundWebhookSecret: "s" } };
    return { ok: true, data: {} };
  });
  (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
});

describe("Connectors screen", () => {
  it("opens the new connector dialog", async () => {
    render(<Connectors />);
    expect(await screen.findByText("Aucun connecteur configuré. Ajoutez-en un pour donner de nouvelles capacités à l'agent.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Nouveau connecteur" }));
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    expect(screen.getAllByText("Nouveau connecteur").length).toBeGreaterThan(0);
    expect(screen.getByLabelText("Type de connecteur")).toBeInTheDocument();
  });
});
