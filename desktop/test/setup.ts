import "@testing-library/jest-dom/vitest";
import { afterEach, vi } from "vitest";
import { cleanup } from "@testing-library/react";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

// Minimal Tauri bridge so components that call window.muse work under jsdom.
(globalThis as unknown as { window: Window }).window.muse = {
  invoke: vi.fn(async () => ({ ok: true as const, data: null })),
  onEvents: () => () => undefined,
  pathForFile: () => "",
  platform: "linux",
};

if (!window.matchMedia) {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: (query: string) => ({ matches: false, media: query, onchange: null, addEventListener: () => undefined, removeEventListener: () => undefined, addListener: () => undefined, removeListener: () => undefined, dispatchEvent: () => false }),
  });
}
