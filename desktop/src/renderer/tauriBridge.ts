import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

// Tauri bridge: exposes the same `window.muse` door the renderer expects from the old Electron preload.
// invoke(command, input) → Rust `muse_cmd`; batched events arrive on the `muse:events` Tauri event.

type Batch = { type: string; payload: unknown; rev: number }[];
type Listener = (batch: Batch) => void;

/** Playwright E2E injects a deterministic bridge before the bundle runs (see e2e/helpers.ts). */
const e2eBridge = (window as unknown as { __WROOM_E2E_BRIDGE__?: MuseBridge }).__WROOM_E2E_BRIDGE__;

if (e2eBridge) {
  (window as unknown as { muse: MuseBridge }).muse = e2eBridge;
} else {
  const listeners = new Set<Listener>();
  let listening = false;

  const startListening = (): void => {
    if (listening) return;
    listening = true;
    void listen<Batch>("muse:events", (e) => {
      for (const l of listeners) l(e.payload);
    });
  };

  /** Paths handed over by the OS drag-and-drop event, matched back to a File by name when the renderer asks. */
  const droppedPaths: string[] = [];
  const startDropTracking = (): void => {
    void listen<{ paths?: string[] }>("tauri://drag-drop", (e) => {
      const paths = e.payload?.paths ?? [];
      droppedPaths.length = 0;
      droppedPaths.push(...paths);
    });
  };

  const platformName = (): string => {
    const ua = navigator.userAgent;
    if (/Windows/i.test(ua)) return "win32";
    if (/Mac OS X|Macintosh/i.test(ua) && !/Linux/i.test(ua)) return "darwin";
    return "linux";
  };

  startDropTracking();

  // Frameless window: drag from any element with the `.drag` class (the title bar strip) and double-click to maximize.
  document.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (!target) return;
    if (!target.closest(".drag")) return;
    if (target.closest("button, a, input, select, textarea, [data-no-drag]")) return;
    if (e.detail === 2) {
      void getCurrentWindow().toggleMaximize();
      return;
    }
    void getCurrentWindow().startDragging();
  });

  const bridge: MuseBridge = {
    invoke: (command: string, input?: unknown) =>
      invoke<{ ok: true; data: unknown } | { ok: false; error: string; code?: string }>("muse_cmd", { command, input: input ?? {} }),
    onEvents: (cb: Listener) => {
      startListening();
      listeners.add(cb);
      return () => {
        listeners.delete(cb);
      };
    },
    pathForFile: (file: File) => {
      const match = droppedPaths.find((p) => p === file.name || p.endsWith("/" + file.name) || p.endsWith("\\" + file.name));
      return match ?? "";
    },
    platform: platformName(),
  };

  (window as unknown as { muse: MuseBridge }).muse = bridge;
}
