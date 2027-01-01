import { describe, it, expect, beforeEach, vi } from "vitest";
import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { Diagnostics } from "../src/renderer/screens/Diagnostics";
import { setState } from "../src/renderer/lib/store";

const health = {
  generatedAt: 1800000000000,
  score: 92,
  status: "attention",
  checks: [
    { id: "database", status: "ok", critical: true, bytes: 4096, freeRatio: 0.02, quickCheck: "ok" },
    { id: "audit", status: "ok", critical: true, checked: 12 },
    { id: "backups", status: "ok", critical: false, count: 2, latestAgeHours: 3 },
    { id: "disk", status: "ok", critical: true, freeBytes: 100 * 1024 * 1024 * 1024 },
    { id: "workspace", status: "ok", critical: false, files: 1, bytes: 84, skipped: 0, conflicts: 0, encrypted: true },
    { id: "worker", status: "ok", critical: false, running: true },
    { id: "maintenance", status: "warn", critical: false, lastOptimizeAt: 0, lastVacuumAt: 0, lastCleanupAt: 0, freeRatio: 0.02 },
    { id: "memory", status: "ok", critical: false, rssBytes: 256 * 1024 * 1024 },
    { id: "providers", status: "ok", critical: false, providers: 1 },
  ],
  storage: {
    totalBytes: 200 * 1024 * 1024,
    totalFiles: 42,
    cacheBytes: 4096,
    items: [
      { key: "databases", files: 2, bytes: 4096 },
      { key: "backups", files: 2, bytes: 80 * 1024 * 1024 },
      { key: "models", files: 0, bytes: 0 },
      { key: "browserProfile", files: 1, bytes: 100 * 1024 * 1024 },
      { key: "caches", files: 2, bytes: 4096 },
      { key: "logs", files: 0, bytes: 0 },
      { key: "other", files: 37, bytes: 20 * 1024 * 1024 },
    ],
  },
  runtime: {
    pid: 1234,
    uptimeSecs: 120,
    startupMs: 210,
    uiReadyMs: 340,
    uiScriptMs: 120,
    uiSnapshotMs: 80,
    process: { rssBytes: 256 * 1024 * 1024, peakRssBytes: 300 * 1024 * 1024, threads: 24, openFds: 48, cpuPercent: 1.5, loadAvg: [0.4, 0.2, 0.1] },
    dbPool: { opened: 3, idle: 2 },
    slowCommands: [
      { command: "job.query", count: 12, totalMs: 42, avgMs: 3.5, maxMs: 12, lastMs: 2 },
      { command: "diagnostics.status", count: 2, totalMs: 18, avgMs: 9, maxMs: 11, lastMs: 7 },
    ],
  },
  database: { ok: true, quickCheck: "ok", pageSize: 4096, pageCount: 64, freelistCount: 1, freeRatio: 0.02 },
  maintenance: { lastOptimizeAt: 0, lastVacuumAt: 0, lastCleanupAt: 0, lastCleanupBytes: 0, lastCleanupFiles: 0, lastBenchmark: null, history: [] },
};

function setup() {
  const invoke = vi.fn(async (command: string, input: Record<string, unknown> = {}) => {
    switch (command) {
      case "diagnostics.status":
        return {
          ok: true,
          data: {
            version: "0.47.0",
            pid: 1234,
            uptimeSecs: 120,
            worker: { running: true, pid: 1235 },
            egress: { running: true, url: "http://127.0.0.1:39833" },
            vault: { continuous: true },
            agentDb: { ok: true, bytes: 4096, pool: { opened: 3, idle: 2 } },
            workspace: { files: 1, bytes: 84, versions: 3, skipped: 0, conflicts: 0, maxFileBytes: 67108864, maxTotalBytes: 536870912 },
            backups: { count: 2, latest: { name: "wroom-backup.zip" }, hasPassphrase: false },
            audit: { integrity: { ok: true, checked: 12 }, head: { count: 12, lastHash: "abc" } },
            connectors: 0,
            providers: 1,
            api: { enabled: true, port: 47821 },
            diskFreeBytes: 100 * 1024 * 1024 * 1024,
          },
        };
      case "diagnostics.health":
        return { ok: true, data: structuredClone(health) };
      case "workspace.files":
        return { ok: true, data: { items: [] } };
      case "diagnostics.optimize":
        return {
          ok: true,
          data: {
            vacuum: !!input.vacuum,
            beforeBytes: 1048576,
            afterBytes: 900000,
            savedBytes: 148576,
            durationMs: 42,
            quickCheck: "ok",
            ok: true,
            freelistBefore: 24,
            freelistAfter: 2,
            freeRatioBefore: 0.12,
            freeRatioAfter: 0.01,
            lastOptimizeAt: Date.now(),
            lastVacuumAt: input.vacuum ? Date.now() : 0,
          },
        };
      case "diagnostics.cleanup":
        return {
          ok: true,
          data: {
            dryRun: !!input.dryRun,
            files: 2,
            bytes: 4096,
            categories: [
              { key: "thumbs", files: 2, bytes: 4096 },
              { key: "tmp", files: 0, bytes: 0 },
              { key: "publishCache", files: 0, bytes: 0 },
              { key: "logs", files: 0, bytes: 0 },
              { key: "screenshots", files: 0, bytes: 0 },
            ],
            scannedAt: Date.now(),
          },
        };
      case "diagnostics.benchmark":
        return { ok: true, data: { timestamp: Date.now(), dbReadMs: 1.2, dbWriteMs: 3.4, auditVerifyMs: 2.1, workspaceStatusMs: 0.8, totalMs: 18, auditEntries: 12, level: "ok" } };
      default:
        return { ok: true, data: {} };
    }
  });
  (window.muse as unknown as { invoke: typeof invoke }).invoke = invoke;
  return { invoke };
}

beforeEach(() => {
  setState({ approval: null, toasts: [], ready: true, live: "", snap: null });
});

describe("Santé & performance (0.47)", () => {
  it("affiche le score, les contrôles, les métriques et le stockage", async () => {
    const { invoke } = setup();
    render(<Diagnostics />);
    expect(await screen.findByTestId("health-score")).toHaveTextContent("92");
    expect(screen.getByText("Santé & entretien")).toBeInTheDocument();
    expect(screen.getByText("Performances et stockage")).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith("diagnostics.health", {});
    expect(screen.getByTestId("health-check-database")).toHaveTextContent("Base chiffrée");
    expect(screen.getByTestId("health-check-audit")).toHaveTextContent("12 entrée(s) vérifiée(s)");
    expect(screen.getByTestId("health-check-backups")).toHaveTextContent("2 sauvegarde(s)");
    expect(screen.getByTestId("health-check-disk")).toHaveTextContent("libres sur le disque");
    expect(screen.getByText("Mémoire (RSS)")).toBeInTheDocument();
    expect(screen.getByText("Démarrage backend")).toBeInTheDocument();
    expect(screen.getByText("job.query")).toBeInTheDocument();
    expect(screen.getByText("Répartition de l'espace disque")).toBeInTheDocument();
    expect(screen.getByText("Bases chiffrées")).toBeInTheDocument();
  });

  it("optimise, compacte, nettoie les caches et lance un benchmark", async () => {
    const { invoke } = setup();
    render(<Diagnostics />);
    await screen.findByTestId("health-score");

    fireEvent.click(screen.getByRole("button", { name: "Optimiser la base" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("diagnostics.optimize", { vacuum: false }));
    expect(await screen.findByTestId("optimize-result")).toHaveTextContent("fragments 12 % → 1 %");

    fireEvent.click(screen.getByRole("button", { name: "Compacter la base (VACUUM)" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Compacter la base maintenant ?")).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "Compacter" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("diagnostics.optimize", { vacuum: true }));

    fireEvent.click(screen.getByRole("button", { name: "Analyser les caches" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("diagnostics.cleanup", { dryRun: true }));
    const cleanButton = await screen.findByRole("button", { name: "Nettoyer 2 fichier(s)" });
    fireEvent.click(cleanButton);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("diagnostics.cleanup", { dryRun: false }));
    expect(await screen.findByTestId("cleanup-result")).toHaveTextContent("Caches nettoyés");

    fireEvent.click(screen.getByRole("button", { name: "Lancer un benchmark" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("diagnostics.benchmark", {}));
    await waitFor(() => expect(screen.getByTestId("benchmark-result")).toHaveTextContent("Lecture base"));
  });
});
