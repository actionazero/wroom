// Computer Use (Wayland) — shared types for the renderer and tests.
import type { ComputerScope } from "./types";

export interface ComputerApproval {
  id: string;
  tool: string;
  arguments: Record<string, unknown>;
}

export interface ComputerStatus {
  wayland: boolean;
  desktop: string;
  kde: boolean;
  screenshotTool: string;
  canScreenshot: boolean;
  screenshotError: string | null;
  inputBackend: string;
  canInput: boolean;
  inputError: string | null;
  hasGrim: boolean;
  hasSpectacle: boolean;
  hasWtype: boolean;
  hasWlrctl: boolean;
  hasYdotool: boolean;
  ydotooldRunning: boolean;
  uinputAccessible: boolean;
  enabled: boolean;
  scope: ComputerScope;
  screenshotsDir: string;
}

export const COMPUTER_TOOLS = ["screenshot", "cursor_move", "click", "type_text", "press_key"] as const;
export type ComputerTool = (typeof COMPUTER_TOOLS)[number];

export function isComputerTool(name: string): name is ComputerTool {
  return (COMPUTER_TOOLS as readonly string[]).includes(name);
}
