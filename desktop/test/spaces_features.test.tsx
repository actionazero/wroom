import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { Spaces } from "../src/renderer/screens/Spaces";
import { setState } from "../src/renderer/lib/store";

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: { api: { listening: true, port: 47821, access: "local" } } as never });
});

describe("Spaces collaboration UI", () => {
  it("requests an editable share link and keeps read-only share separate", async () => {
    const invoke = vi.fn(async (command: string) => {
      if (command === "space.list") return { ok: true, data: { items: [{ id: "spc_1", title: "Tracker", description: "Suivi", icon: "📊", updatedAt: 1 }] } };
      if (command === "space.get") return { ok: true, data: { space: { id: "spc_1", title: "Tracker", description: "Suivi", icon: "📊", html: "<h1>Hi</h1>", state: {} } } };
      if (command === "space.share") return { ok: true, data: { token: "spc_tok", editToken: "spce_edit", path: "/v1/spaces/share/spc_tok" } };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    render(<Spaces />);
    expect(await screen.findByText("Tracker")).toBeInTheDocument();
    fireEvent.click(await screen.findByRole("button", { name: "Partager en édition" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("space.share", { id: "spc_1", editable: true }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(expect.stringContaining("?edit=spce_edit")));
  });
});
