import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { ComputerApprovalDialog } from "../src/renderer/components/ComputerApproval";
import { setState } from "../src/renderer/lib/store";

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("Scoped approval buttons", () => {
  it("offers Session, 1 heure and always, and grants scoped access", async () => {
    const invoke = vi.fn(async (command: string) => {
      if (command === "computer.resolveApproval" || command === "agent.resolveApproval") return { resolved: true };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ approval: { id: "apr_1", kind: "agent", tool: "browser_click", arguments: { selector: "#buy" } } });
    render(<ComputerApprovalDialog />);
    expect(screen.getByRole("button", { name: "Session" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "1 heure" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Toujours autoriser cet outil" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "1 heure" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("agent.grantTool", { tool: "browser_click", scope: "hour" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_1", allow: true }));
  });
});
