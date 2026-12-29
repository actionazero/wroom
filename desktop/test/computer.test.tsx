import { describe, it, expect, beforeEach, vi, type Mock } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import type { ComputerStatus } from "@shared/computer";
import type { Settings, Snapshot } from "@shared/types";
import { ComputerSettings } from "../src/renderer/screens/SettingsComputer";
import { ComputerApprovalDialog } from "../src/renderer/components/ComputerApproval";
import { setState } from "../src/renderer/lib/store";

const status: ComputerStatus = {
  wayland: true,
  desktop: "Hyprland",
  kde: false,
  screenshotTool: "grim",
  canScreenshot: true,
  screenshotError: null,
  inputBackend: "ydotool",
  canInput: true,
  inputError: null,
  hasGrim: true,
  hasSpectacle: false,
  hasWtype: true,
  hasWlrctl: false,
  hasYdotool: true,
  ydotooldRunning: true,
  uinputAccessible: true,
  enabled: true,
  scope: "ask",
  screenshotsDir: "/home/test/.local/share/wroom/screenshots",
};

const baseSettings: Settings = {
  onboardingStep: 4,
  riskAccepted: true,
  libraryDir: "/home/test/Pictures/Wroom",
  perAccountConcurrency: 1,
  globalConcurrency: 4,
  preSubmitRetries: 2,
  notifications: true,
  launchAtLogin: false,
  displayMode: "auto",
  lastRoute: "/settings/computer",
  closeToTrayExplained: true,
  apiEnabled: false,
  apiPort: 47821,
  apiAccess: "local",
  apiNamedHost: "",
  apiDomainEnabled: false,
  apiDomainHost: "",
  apiDomainProxy: "managed",
  extendMaxSteps: 6,
  bridgeHttpEnabled: true,
  concurrencyUiPages: 1,
  language: "fr",
  updateCheck: true,
  computerEnabled: true,
  computerScope: "ask",
};

function snapshot(overrides: Partial<Settings> = {}): Snapshot {
  return {
    accounts: [],
    proxies: [],
    batches: [],
    settings: { ...baseSettings, ...overrides },
    engine: { version: "0.4.0" },
    capabilities: {},
    counts: { unfinished: 0, review: 0, failedUnseen: 0 },
    chains: [],
    recovered: null,
    providers: [],
    employees: [],
    rev: 1,
  } as unknown as Snapshot;
}

function setInvoke(fn: (command: string, input: Record<string, unknown>) => Promise<unknown>): Mock {
  const mock = vi.fn(fn);
  (window.muse as unknown as { invoke: Mock }).invoke = mock;
  return mock;
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "" });
});

describe("Computer Use settings", () => {
  it("shows the Wayland environment and tests a screenshot", async () => {
    const shot = "/home/test/.local/share/wroom/screenshots/computer-1.png";
    const invoke = setInvoke(async (command) => {
      if (command === "computer.status") return { ok: true, data: status };
      if (command === "computer.testScreenshot") return { ok: true, data: { path: shot, message: "ok" } };
      return { ok: true, data: {} };
    });
    setState({ snap: snapshot(), ready: true });
    render(<ComputerSettings />);
    expect(await screen.findByText("Hyprland")).toBeInTheDocument();
    expect(screen.getAllByText("grim").length).toBeGreaterThan(0);
    expect(invoke).toHaveBeenCalledWith("computer.status", {});
    const btn = screen.getByRole("button", { name: "Tester une capture d'écran" });
    await waitFor(() => expect(btn).toBeEnabled());
    fireEvent.click(btn);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.testScreenshot", {}));
    expect(await screen.findByText(shot)).toBeInTheDocument();
  });

  it("disables the test button when Computer Use is off", async () => {
    setInvoke(async (command) => {
      if (command === "computer.status") return { ok: true, data: { ...status, enabled: false } };
      return { ok: true, data: {} };
    });
    setState({ snap: snapshot({ computerEnabled: false }), ready: true });
    render(<ComputerSettings />);
    expect(screen.getByRole("switch", { name: "Activer Computer Use" })).toHaveAttribute("aria-checked", "false");
    await screen.findByText("Hyprland");
    expect(screen.getByRole("button", { name: "Tester une capture d'écran" })).toBeDisabled();
    expect(screen.getByText(/Computer Use est désactivé/)).toBeInTheDocument();
  });

  it("enables Computer Use and changes the approval scope", async () => {
    const invoke = setInvoke(async (command) => {
      if (command === "computer.status") return { ok: true, data: { ...status, enabled: true } };
      return { ok: true, data: baseSettings };
    });
    setState({ snap: snapshot({ computerEnabled: false }), ready: true });
    render(<ComputerSettings />);
    fireEvent.click(screen.getByRole("switch", { name: "Activer Computer Use" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("settings.set", { key: "computerEnabled", value: true }));
    fireEvent.click(screen.getByRole("radio", { name: "Toujours autoriser (Computer Use)" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("settings.set", { key: "computerScope", value: "always" }));
  });

  it("warns when the approval scope is always allow", async () => {
    setInvoke(async (command) => {
      if (command === "computer.status") return { ok: true, data: { ...status, scope: "always" } };
      return { ok: true, data: {} };
    });
    setState({ snap: snapshot({ computerScope: "always" }), ready: true });
    render(<ComputerSettings />);
    expect(screen.getByText(/seront exécutées sans confirmation/)).toBeInTheDocument();
  });
});

describe("Computer Use approval dialog", () => {
  it("shows the requested action and allows it", async () => {
    const invoke = setInvoke(async () => ({ ok: true, data: { resolved: true } }));
    setState({ approval: { id: "apr_1", tool: "type_text", arguments: { text: "bonjour" } } });
    render(<ComputerApprovalDialog />);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.getByText("Approbation Computer Use")).toBeInTheDocument();
    expect(screen.getByText("Saisir du texte")).toBeInTheDocument();
    expect(screen.getByTestId("computer-approval-args")).toHaveTextContent('"bonjour"');
    fireEvent.click(screen.getByRole("button", { name: "Autoriser" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_1", allow: true }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("denies the action on Escape and handles missing arguments", async () => {
    const invoke = setInvoke(async () => ({ ok: true, data: { resolved: true } }));
    setState({ approval: { id: "apr_2", tool: "screenshot", arguments: {} } });
    render(<ComputerApprovalDialog />);
    expect(screen.getByText("Capture d'écran")).toBeInTheDocument();
    expect(screen.getByText("Aucun argument")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("computer.resolveApproval", { id: "apr_2", allow: false }));
  });
});
