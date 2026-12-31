import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { ComputerApprovalDialog } from "../src/renderer/components/ComputerApproval";
import { setState } from "../src/renderer/lib/store";

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("Scoped approval buttons", () => {
  it("offers once, task, site and always scopes and lets the server remember them", async () => {
    const invoke = vi.fn(async (command: string) => {
      if (command === "computer.resolveApproval" || command === "agent.resolveApproval") return { ok: true, data: { resolved: true } };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ approval: { id: "apr_1", kind: "agent", tool: "browser_click", arguments: { selector: "#buy" }, taskId: "job_1", site: "example.com" } });
    render(<ComputerApprovalDialog />);
    expect(screen.getByRole("button", { name: "Une fois" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Pour cette tâche" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Pour ce site" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Toujours autoriser cet outil" })).toBeInTheDocument();
    expect(screen.getByText("example.com")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Pour cette tâche" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_1", allow: true, scope: "task" }));
  });

  it("sends the site and always scopes to the server without client-side grants", async () => {
    const invoke = vi.fn(async (command: string) => {
      if (command === "computer.resolveApproval") return { ok: true, data: { resolved: true } };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ approval: { id: "apr_2", kind: "agent", tool: "browser_click", arguments: { selector: "#buy" }, taskId: "job_2", site: "shop.example.com" } });
    render(<ComputerApprovalDialog />);
    fireEvent.click(screen.getByRole("button", { name: "Pour ce site" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_2", allow: true, scope: "site" }));
    expect(invoke).not.toHaveBeenCalledWith("agent.grantTool", expect.anything());
  });

  it("sends always to the server without a client-side policy call", async () => {
    const invoke = vi.fn(async (command: string) => {
      if (command === "computer.resolveApproval") return { ok: true, data: { resolved: true } };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ approval: { id: "apr_3", kind: "agent", tool: "write_file", arguments: { path: "a.txt" }, taskId: "job_3", site: null } });
    render(<ComputerApprovalDialog />);
    fireEvent.click(screen.getByRole("button", { name: "Toujours autoriser cet outil" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_3", allow: true, scope: "always" }));
    expect(invoke).not.toHaveBeenCalledWith("agent.policySet", expect.anything());
  });

  it("hides the site scope when the tool has no site and allows once", async () => {
    const invoke = vi.fn(async (command: string) => {
      if (command === "computer.resolveApproval") return { ok: true, data: { resolved: true } };
      return { ok: true, data: {} };
    });
    (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
    setState({ approval: { id: "apr_4", kind: "agent", tool: "run_shell", arguments: { command: "ls" }, taskId: "job_4", site: null } });
    render(<ComputerApprovalDialog />);
    expect(screen.queryByRole("button", { name: "Pour ce site" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Une fois" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_4", allow: true, scope: "once" }));
  });
});
