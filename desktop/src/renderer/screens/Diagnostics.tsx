import { AlertTriangle, CheckCircle2, Copy, Database, Download, FileCheck2, Gauge, History, KeyRound, LifeBuoy, RefreshCw, RotateCcw, ShieldCheck, Stethoscope, Timer, Trash2, Wrench } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { t } from "@shared/i18n";
import { formatBytes, formatDateTime } from "@shared/format";
import { call } from "../lib/api";
import { pushToast } from "../lib/store";
import { Confirm } from "../components/Overlay";
import { cx } from "../lib/ui";
import { Button, Pill, SectionTitle, Spinner, TextInput } from "../components/ui";

type Any = Record<string, any>;
type TestItem = { name: string; ok: boolean; detail: string; critical?: boolean };
type HealthCheck = { id: string; status: "ok" | "warn" | "critical"; critical?: boolean; [key: string]: any };
type Benchmark = { timestamp: number; dbReadMs: number; dbWriteMs: number; auditVerifyMs: number; workspaceStatusMs: number; totalMs: number; auditEntries?: number; level: string };
type CleanupResult = { dryRun: boolean; files: number; bytes: number; categories: { key: string; files: number; bytes: number }[]; scannedAt: number; recordedAt?: number };
type HealthReport = {
  generatedAt: number;
  score: number;
  status: "ok" | "attention" | "critical";
  checks: HealthCheck[];
  storage: { totalBytes: number; totalFiles: number; cacheBytes?: number; items: { key: string; files: number; bytes: number }[] };
  runtime: {
    pid: number;
    uptimeSecs: number;
    startupMs?: number;
    uiReadyMs?: number;
    uiScriptMs?: number;
    uiSnapshotMs?: number;
    process?: { rssBytes: number; peakRssBytes: number; threads: number; openFds: number; cpuPercent: number; loadAvg?: number[] };
    dbPool?: { opened: number; idle: number };
    slowCommands?: { command: string; count: number; totalMs: number; avgMs: number; maxMs: number; lastMs: number }[];
  };
  database: { ok: boolean; quickCheck?: string; pageSize?: number; pageCount?: number; freelistCount?: number; freeRatio?: number; tables?: Record<string, number> };
  maintenance: {
    lastOptimizeAt: number;
    lastVacuumAt: number;
    lastCleanupAt: number;
    lastCleanupBytes: number;
    lastCleanupFiles: number;
    lastBenchmark: Benchmark | null;
    history: { action: string; at: number; durationMs?: number; savedBytes?: number; bytes?: number; files?: number; level?: string }[];
  };
};

function healthStatusLabel(status: string): string {
  if (status === "ok") return t("Bon état");
  if (status === "attention") return t("À surveiller");
  return t("Critique");
}

function checkStatusLabel(status: string): string {
  if (status === "ok") return t("OK");
  if (status === "warn") return t("À surveiller");
  return t("Critique");
}

function healthCheckLabel(id: string): string {
  switch (id) {
    case "database":
      return t("Base chiffrée");
    case "audit":
      return t("Journal d'audit");
    case "backups":
      return t("Sauvegardes");
    case "disk":
      return t("Espace disque");
    case "workspace":
      return t("Workspace chiffré");
    case "worker":
      return t("Worker connecteurs");
    case "connectionsVault":
      return t("Coffre de connexions");
    case "maintenance":
      return t("Entretien de la base");
    case "memory":
      return t("Mémoire du processus");
    case "providers":
      return t("Fournisseurs actifs");
    default:
      return id;
  }
}

function healthCheckDetail(c: HealthCheck): string {
  switch (c.id) {
    case "database":
      return c.status === "ok"
        ? t("Intégrité OK · {size} · fragments {ratio} %", { size: formatBytes(c.bytes ?? 0), ratio: Math.round((c.freeRatio ?? 0) * 100) })
        : t("Base illisible ou corrompue — lancez une réparation.");
    case "audit":
      return c.status === "ok"
        ? t("{count} entrée(s) vérifiée(s)", { count: c.checked ?? 0 })
        : t("Chaîne HMAC invalide — vérifiez l'intégrité.");
    case "backups":
      if (!c.count) return t("Aucune sauvegarde");
      return c.latestAgeHours != null
        ? t("{count} sauvegarde(s) · dernière il y a {hours} h", { count: c.count, hours: Math.round(c.latestAgeHours) })
        : t("{count} sauvegarde(s)", { count: c.count });
    case "disk":
      return c.freeBytes != null ? t("{free} libres sur le disque", { free: formatBytes(c.freeBytes) }) : t("Espace disque inconnu");
    case "workspace":
      return t("{files} fichier(s) · {bytes} · {conflicts} conflit(s)", { files: c.files ?? 0, bytes: formatBytes(c.bytes ?? 0), conflicts: c.conflicts ?? 0 });
    case "worker":
      return c.running ? t("Worker connecteurs actif") : t("Worker connecteurs arrêté");
    case "connectionsVault":
      return c.locked
        ? t("Chiffré · verrouillé ({count} secret(s))", { count: c.entries ?? 0 })
        : t("Chiffré · {count} secret(s) · {mode}", { count: c.entries ?? 0, mode: c.mode === "passphrase" ? t("phrase secrète") : t("trousseau système") });
    case "maintenance":
      return c.lastOptimizeAt
        ? t("Dernière optimisation : {when} · fragments {ratio} %", { when: formatDateTime(c.lastOptimizeAt), ratio: Math.round((c.freeRatio ?? 0) * 100) })
        : t("Jamais optimisée — lancez « Optimiser la base ».");
    case "memory":
      return t("{rss} de mémoire résidente", { rss: formatBytes(c.rssBytes ?? 0) });
    case "providers":
      return t("{count} fournisseur(s) actif(s)", { count: c.providers ?? 0 });
    default:
      return "";
  }
}

function storageLabel(key: string): string {
  switch (key) {
    case "databases":
      return t("Bases chiffrées");
    case "backups":
      return t("Sauvegardes");
    case "models":
      return t("Modèles locaux");
    case "browserProfile":
      return t("Profil navigateur");
    case "caches":
      return t("Caches");
    case "logs":
      return t("Journaux");
    case "other":
      return t("Autres fichiers");
    default:
      return key;
  }
}

function cleanupLabel(key: string): string {
  switch (key) {
    case "thumbs":
      return t("Vignettes");
    case "tmp":
      return t("Fichiers temporaires (> 24 h)");
    case "publishCache":
      return t("Cache de publication (> 24 h)");
    case "logs":
      return t("Journaux (> 7 j)");
    case "screenshots":
      return t("Captures d'écran (> 30 j)");
    default:
      return key;
  }
}

function historyLabel(action: string): string {
  switch (action) {
    case "optimize":
      return t("Optimisation");
    case "vacuum":
      return t("Compactage (VACUUM)");
    case "cleanup":
      return t("Nettoyage des caches");
    case "benchmark":
      return t("Benchmark");
    default:
      return action;
  }
}

function Card({ title, sub, actions, children }: { title: string; sub?: string; actions?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="glass-card rounded-lg p-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-md font-semibold text-ink">{title}</h2>
          {sub && <p className="mt-1 text-sm text-ink-2">{sub}</p>}
        </div>
        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </div>
      <div className="mt-4 flex flex-col gap-3">{children}</div>
    </section>
  );
}

function Metric({ label, value, tone }: { label: string; value: React.ReactNode; tone?: "ok" | "attention" | "danger" }) {
  return (
    <div className="rounded-[12px] border border-line/60 bg-surface/60 px-3 py-2">
      <div className="text-[11px] uppercase tracking-wide text-ink-3">{label}</div>
      <div className={cx("mt-1 break-words text-sm font-medium", tone === "ok" ? "text-ok-ink" : tone === "attention" ? "text-attention-ink" : tone === "danger" ? "text-danger-ink" : "text-ink")}>{value}</div>
    </div>
  );
}

export function Diagnostics() {
  const [status, setStatus] = useState<Any | null>(null);
  const [loading, setLoading] = useState(true);
  const [testing, setTesting] = useState(false);
  const [test, setTest] = useState<{ ok: boolean; items: TestItem[] } | null>(null);
  const [recoveryPass, setRecoveryPass] = useState("");
  const [recoveryExport, setRecoveryExport] = useState<{ path: string; blob: string } | null>(null);
  const [importBlob, setImportBlob] = useState("");
  const [importPass, setImportPass] = useState("");
  const [busy, setBusy] = useState("");
  const [confirmRepair, setConfirmRepair] = useState(false);
  const [confirmLiveRestore, setConfirmLiveRestore] = useState(false);
  const [testAll, setTestAll] = useState<{ ok: boolean; failed: number; providers: { id: string; label: string; ok: boolean; error?: string | null; latencyMs?: number | null }[]; connectors: { id: string; label: string; ok: boolean; error?: unknown }[] } | null>(null);
  const [verifyAll, setVerifyAll] = useState<{ ok: boolean; count: number; invalid: number; items: { name: string; ok: boolean; error?: string }[] } | null>(null);
  const [checkpointPath, setCheckpointPath] = useState("");
  const [checkpointResult, setCheckpointResult] = useState<Any | null>(null);
  const [files, setFiles] = useState<{ path: string; bytes: number; updatedAt: number; versions: number }[]>([]);
  const [selectedFile, setSelectedFile] = useState("");
  const [history, setHistory] = useState<{ id: number; bytes: number; sha256: string; createdAt: number }[]>([]);
  const [diff, setDiff] = useState<Any | null>(null);
  const [selectedVersion, setSelectedVersion] = useState<number | null>(null);
  const [health, setHealth] = useState<HealthReport | null>(null);
  const [cleanup, setCleanup] = useState<CleanupResult | null>(null);
  const [benchmark, setBenchmark] = useState<Benchmark | null>(null);
  const [optResult, setOptResult] = useState<Any | null>(null);
  const [confirmVacuum, setConfirmVacuum] = useState(false);
  const [uiHeapBytes, setUiHeapBytes] = useState<number | null>(null);

  const refreshHealth = useCallback(async () => {
    try {
      const h = await call<HealthReport>("diagnostics.health", {}, { quiet: true });
      setHealth(h);
    } catch {
      /* ignore */
    }
  }, []);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const st = await call<Any>("diagnostics.status", {}, { quiet: true });
      setStatus(st);
    } catch {
      /* toast */
    } finally {
      setLoading(false);
    }
    try {
      const f = await call<{ items: typeof files }>("workspace.files", {}, { quiet: true });
      setFiles(f.items ?? []);
    } catch {
      /* ignore */
    }
  }, []);

  useEffect(() => {
    void refresh();
    void refreshHealth();
    const readHeap = () => {
      const mem = (performance as unknown as { memory?: { usedJSHeapSize?: number } }).memory;
      setUiHeapBytes(typeof mem?.usedJSHeapSize === "number" ? mem.usedJSHeapSize : null);
    };
    readHeap();
    // Refresh only while the window is visible: avoids paying for the full health scan in the background.
    const timer = setInterval(() => {
      if (document.hidden) return;
      void refresh();
      void refreshHealth();
      readHeap();
    }, 30000);
    return () => clearInterval(timer);
  }, [refresh, refreshHealth]);

  const optimizeDb = async (vacuum: boolean) => {
    setConfirmVacuum(false);
    setBusy(vacuum ? "vacuum" : "optimize");
    try {
      const r = await call<Any>("diagnostics.optimize", { vacuum });
      setOptResult(r);
      pushToast({ tone: "ok", title: t("Base optimisée"), body: t("{saved} libérés en {ms} ms", { saved: formatBytes(r.savedBytes ?? 0), ms: r.durationMs ?? 0 }) }, 4500);
      await refreshHealth();
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const scanCleanup = async () => {
    setBusy("cleanup-scan");
    try {
      const r = await call<CleanupResult>("diagnostics.cleanup", { dryRun: true });
      setCleanup(r);
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const applyCleanup = async () => {
    setBusy("cleanup-apply");
    try {
      const r = await call<CleanupResult>("diagnostics.cleanup", { dryRun: false });
      setCleanup(r);
      pushToast({ tone: "ok", title: t("Caches nettoyés"), body: t("{files} fichier(s) · {bytes} libérés", { files: r.files, bytes: formatBytes(r.bytes) }) }, 4500);
      await refreshHealth();
      await refresh();
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const runBenchmark = async () => {
    setBusy("benchmark");
    try {
      const r = await call<Benchmark>("diagnostics.benchmark", {});
      setBenchmark(r);
      pushToast({ tone: r.level === "ok" ? "ok" : "attention", title: t("Benchmark terminé"), body: t("{total} ms au total", { total: r.totalMs }) }, 4500);
      await refreshHealth();
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const runSelfTest = async () => {
    setTesting(true);
    try {
      const r = await call<{ ok: boolean; items: TestItem[] }>("diagnostics.selfTest", {});
      setTest(r);
      pushToast({ tone: r.ok ? "ok" : "danger", title: r.ok ? t("Auto-test réussi") : t("Auto-test : vérifiez les points critiques") }, 4000);
    } catch {
      /* toast */
    } finally {
      setTesting(false);
    }
  };

  const exportRecovery = async () => {
    if (recoveryPass.trim().length < 8) {
      pushToast({ tone: "danger", title: t("Mot de passe de récupération : 8 caractères minimum") });
      return;
    }
    setBusy("recovery-export");
    try {
      const r = await call<{ path: string; blob: string }>("vault.exportRecovery", { passphrase: recoveryPass.trim() });
      setRecoveryExport(r);
      pushToast({ tone: "ok", title: t("Clé de récupération exportée"), body: r.path }, 6000);
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const importRecovery = async () => {
    if (!importBlob.trim() || !importPass.trim()) return;
    setBusy("recovery-import");
    try {
      const r = await call<Any>("vault.importRecovery", { blob: importBlob.trim(), passphrase: importPass });
      setImportBlob("");
      pushToast({ tone: "ok", title: t("Clés restaurées depuis la récupération"), body: r.restored ? t("Redémarrez Wroom si des données restent indisponibles.") : "" }, 6000);
      await refresh();
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const runTestAll = async () => {
    setBusy("test-all");
    try {
      const r = await call<NonNullable<typeof testAll>>("diagnostics.testAll", {});
      setTestAll(r);
      pushToast({ tone: r.ok ? "ok" : "attention", title: r.ok ? t("Tous les fournisseurs et connecteurs répondent") : t("{count} test(s) en échec", { count: r.failed }) }, 4500);
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };
  const verifyAllBackups = async () => {
    setBusy("verify-all");
    try {
      const r = await call<NonNullable<typeof verifyAll>>("agent.backupVerifyAll", {});
      setVerifyAll(r);
      pushToast({ tone: r.ok ? "ok" : "danger", title: r.ok ? t("{count} sauvegarde(s) vérifiée(s)", { count: r.count }) : t("{count} sauvegarde(s) invalide(s)", { count: r.invalid }) }, 4500);
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };
  const restoreLive = async () => {
    setConfirmLiveRestore(false);
    const name = status?.backups?.latest?.name;
    if (!name) return;
    setBusy("restore-live");
    try {
      const r = await call<Any>("agent.backupRestoreLive", { name });
      pushToast({ tone: "ok", title: t("Restauration live effectuée"), body: t("Sauvegarde de sécurité : {name}", { name: r.safetyBackup ?? "" }) }, 7000);
      await refresh();
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const repair = async () => {
    setConfirmRepair(false);
    setBusy("repair");
    try {
      const r = await call<Any>("agent.backupAutoRepair", {});
      pushToast({ tone: "ok", title: t("Base réparée depuis {backup}", { backup: r.backup ?? "" }) }, 7000);
      await refresh();
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const createCheckpoint = async () => {
    setBusy("checkpoint");
    try {
      const r = await call<Any>("agent.auditCheckpoint", {});
      setCheckpointPath(r.path ?? "");
      setCheckpointResult(null);
      pushToast({ tone: "ok", title: t("Point d'ancrage d'audit créé"), body: r.path }, 6000);
      await refresh();
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const verifyCheckpoint = async () => {
    if (!checkpointPath.trim()) return;
    setBusy("checkpoint-verify");
    try {
      const r = await call<Any>("agent.auditCheckpointVerify", { path: checkpointPath.trim() });
      setCheckpointResult(r);
      pushToast({ tone: r.ok ? "ok" : "danger", title: r.ok ? t("Point d'ancrage valide") : t("Point d'ancrage invalide : {reason}", { reason: r.reason ?? "" }) }, r.ok ? 3500 : 7000);
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const exportUsage = async (format: "json" | "csv") => {
    setBusy(`usage-${format}`);
    try {
      const r = await call<{ path: string }>("usage.export", { days: 30, format });
      pushToast({ tone: "ok", title: t("Usage exporté ({format})", { format: format.toUpperCase() }), body: r.path }, 6000);
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const loadHistory = async (path: string) => {
    setSelectedFile(path);
    setDiff(null);
    setSelectedVersion(null);
    try {
      const r = await call<{ items: typeof history }>("workspace.history", { path }, { quiet: true });
      setHistory(r.items ?? []);
    } catch {
      setHistory([]);
    }
  };

  const loadDiff = async (path: string, toId?: number) => {
    try {
      const r = await call<Any>("workspace.diff", { path, toId }, { quiet: true });
      setDiff(r);
    } catch {
      /* toast */
    }
  };

  const restoreVersion = async (path: string, versionId: number) => {
    setBusy(`restore-${versionId}`);
    try {
      await call("workspace.restoreVersion", { path, versionId });
      pushToast({ tone: "ok", title: t("Version restaurée"), body: path }, 4000);
      await loadHistory(path);
      await refresh();
    } catch {
      /* toast */
    } finally {
      setBusy("");
    }
  };

  const vault = status?.vault ?? {};
  const ws = status?.workspace ?? {};
  const audit = status?.audit ?? {};
  const backups = status?.backups ?? {};
  const worker = status?.worker ?? {};
  const rt = health?.runtime;
  const proc = rt?.process;
  const latestBenchmark = benchmark ?? health?.maintenance?.lastBenchmark ?? null;
  const maintHistory = (health?.maintenance?.history ?? []).slice(-5).reverse();

  return (
    <div className="scroll-area flex h-full min-h-0 flex-col px-8 pb-10 pt-6">
      <SectionTitle
        actions={
          <>
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
            <Button size="sm" icon={<Stethoscope className="size-4" />} loading={testing} onClick={() => void runSelfTest()}>{t("Lancer l'auto-test")}</Button>
          </>
        }
      >
        {t("Diagnostics")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Santé complète de Wroom : service, worker, proxy egress, chiffrement, espace disque, sauvegardes, audit et workspace. Aucune clé API n'est affichée.")}</p>

      {loading && !status && <div className="mt-6 flex items-center gap-2 text-sm text-ink-2"><Spinner className="size-4" /> {t("Analyse en cours…")}</div>}

      {status && (
        <div className="mt-5 grid grid-cols-1 gap-4 xl:grid-cols-2">
          <Card
            title={t("Santé & entretien")}
            sub={t("Score global, contrôles automatiques et entretien de la base et des caches.")}
            actions={
              <>
                {health && <Pill tone={health.status === "ok" ? "ok" : health.status === "attention" ? "attention" : "danger"}>{healthStatusLabel(health.status)}</Pill>}
                <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refreshHealth()}>{t("Analyser")}</Button>
              </>
            }
          >
            {!health && (
              <div className="flex items-center gap-2 text-sm text-ink-2">
                <Spinner className="size-4" /> {t("Analyse de la santé en cours…")}
              </div>
            )}
            {health && (
              <>
                <div className="flex flex-wrap items-center gap-4 rounded-[12px] border border-line/60 bg-surface/50 p-4">
                  <div className="flex items-baseline gap-1">
                    <span data-testid="health-score" className={cx("text-4xl font-semibold tabular-nums", health.status === "ok" ? "text-ok-ink" : health.status === "attention" ? "text-attention-ink" : "text-danger-ink")}>{health.score}</span>
                    <span className="text-sm text-ink-3">/ 100</span>
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="text-sm font-medium text-ink">{t("Score de santé Wroom")}</div>
                    <p className="text-xs text-ink-2">{t("Base, audit, sauvegardes, disque, workspace, entretien et mémoire. Les contrôles critiques sont vérifiés à chaque analyse.")}</p>
                  </div>
                </div>
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  {health.checks.map((c) => (
                    <div key={c.id} className="flex items-start gap-2 rounded-[10px] border border-line/60 bg-surface/50 px-3 py-2 text-xs" data-testid={`health-check-${c.id}`}>
                      {c.status === "ok" ? <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-ok-ink" /> : <AlertTriangle className={cx("mt-0.5 size-4 shrink-0", c.status === "critical" ? "text-danger-ink" : "text-attention-ink")} />}
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center justify-between gap-2">
                          <span className="font-medium text-ink">{healthCheckLabel(c.id)}</span>
                          <span className={cx("shrink-0", c.status === "ok" ? "text-ok-ink" : c.status === "critical" ? "text-danger-ink" : "text-attention-ink")}>{checkStatusLabel(c.status)}</span>
                        </div>
                        <div className="text-ink-2">{healthCheckDetail(c)}</div>
                      </div>
                    </div>
                  ))}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <Button size="sm" variant="secondary" icon={<Wrench className="size-3.5" />} loading={busy === "optimize"} onClick={() => void optimizeDb(false)}>{t("Optimiser la base")}</Button>
                  <Button size="sm" variant="ghost" icon={<Database className="size-3.5" />} loading={busy === "vacuum"} onClick={() => setConfirmVacuum(true)}>{t("Compacter la base (VACUUM)")}</Button>
                  <Button size="sm" variant="ghost" icon={<Trash2 className="size-3.5" />} loading={busy === "cleanup-scan"} onClick={() => void scanCleanup()}>{t("Analyser les caches")}</Button>
                  <Button size="sm" variant="ghost" icon={<Timer className="size-3.5" />} loading={busy === "benchmark"} onClick={() => void runBenchmark()}>{t("Lancer un benchmark")}</Button>
                </div>
                {optResult && (
                  <div className="rounded-[10px] border border-ok-ink/30 bg-ok-soft/40 p-2 text-xs text-ink-2" data-testid="optimize-result">
                    {t("Base optimisée : {saved} libérés en {ms} ms · fragments {before} % → {after} %", {
                      saved: formatBytes(optResult.savedBytes ?? 0),
                      ms: optResult.durationMs ?? 0,
                      before: Math.round((optResult.freeRatioBefore ?? 0) * 100),
                      after: Math.round((optResult.freeRatioAfter ?? 0) * 100),
                    })}
                    {optResult.vacuum ? ` · VACUUM` : ""}
                  </div>
                )}
                {cleanup && (
                  <div className="rounded-[10px] border border-line/60 p-2 text-xs" data-testid="cleanup-result">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="font-medium text-ink">{cleanup.dryRun ? t("Caches analysés") : t("Caches nettoyés")}</span>
                      <span className="text-ink-3">{cleanup.files} {t("fichier(s)")} · {formatBytes(cleanup.bytes)}</span>
                    </div>
                    <div className="mt-2 flex flex-col gap-1">
                      {cleanup.categories.filter((c) => c.files > 0).map((c) => (
                        <div key={c.key} className="flex items-center justify-between gap-2 text-ink-2">
                          <span>{cleanupLabel(c.key)}</span>
                          <span className="tabular-nums">{c.files} · {formatBytes(c.bytes)}</span>
                        </div>
                      ))}
                      {cleanup.files === 0 && <span className="text-ink-3">{t("Aucun fichier de cache à nettoyer.")}</span>}
                    </div>
                    {cleanup.dryRun && cleanup.files > 0 && (
                      <div className="mt-2">
                        <Button size="sm" variant="secondary" icon={<Trash2 className="size-3.5" />} loading={busy === "cleanup-apply"} onClick={() => void applyCleanup()}>
                          {t("Nettoyer {files} fichier(s)", { files: cleanup.files })}
                        </Button>
                      </div>
                    )}
                  </div>
                )}
                <div className="grid grid-cols-2 gap-2">
                  <Metric label={t("Dernière optimisation")} value={health.maintenance.lastOptimizeAt ? formatDateTime(health.maintenance.lastOptimizeAt) : t("Jamais")} tone={health.maintenance.lastOptimizeAt ? "ok" : "attention"} />
                  <Metric label={t("Dernier compactage")} value={health.maintenance.lastVacuumAt ? formatDateTime(health.maintenance.lastVacuumAt) : t("Jamais")} />
                  <Metric label={t("Dernier nettoyage")} value={health.maintenance.lastCleanupAt ? formatDateTime(health.maintenance.lastCleanupAt) : t("Jamais")} />
                  <Metric label={t("Dernier gain de nettoyage")} value={health.maintenance.lastCleanupAt ? formatBytes(health.maintenance.lastCleanupBytes ?? 0) : "—"} />
                </div>
                {maintHistory.length > 0 && (
                  <div className="rounded-[10px] border border-line/60 p-2 text-xs">
                    <div className="font-medium text-ink">{t("Historique d'entretien")}</div>
                    <div className="mt-1 flex flex-col gap-1">
                      {maintHistory.map((h, i) => (
                        <div key={`${h.action}-${h.at}-${i}`} className="flex flex-wrap items-center justify-between gap-2 text-ink-2">
                          <span>{historyLabel(h.action)}</span>
                          <span className="text-ink-3">
                            {formatDateTime(h.at)}
                            {h.savedBytes != null ? ` · ${formatBytes(h.savedBytes)}` : ""}
                            {h.bytes != null ? ` · ${formatBytes(h.bytes)}` : ""}
                            {h.durationMs != null ? ` · ${h.durationMs} ms` : ""}
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </>
            )}
          </Card>

          <Card
            title={t("Performances et stockage")}
            sub={t("Mémoire, CPU, démarrage, commandes les plus lentes et répartition de l'espace disque.")}
            actions={health ? <Pill tone="neutral">{formatBytes(health.storage.totalBytes)}</Pill> : undefined}
          >
            {!health && (
              <div className="flex items-center gap-2 text-sm text-ink-2">
                <Spinner className="size-4" /> {t("Analyse en cours…")}
              </div>
            )}
            {health && (
              <>
                <div className="grid grid-cols-2 gap-2">
                  <Metric label={t("Mémoire (RSS)")} value={formatBytes(proc?.rssBytes ?? 0)} />
                  <Metric label={t("Pic mémoire")} value={formatBytes(proc?.peakRssBytes ?? 0)} />
                  <Metric label={t("CPU (depuis le dernier relevé)")} value={`${proc?.cpuPercent ?? 0} %`} />
                  <Metric label={t("Threads / descripteurs")} value={`${proc?.threads ?? 0} / ${proc?.openFds ?? 0}`} />
                  <Metric label={t("Démarrage backend")} value={`${rt?.startupMs ?? 0} ms`} />
                  <Metric label={t("Interface prête")} value={rt?.uiReadyMs ? `${rt.uiReadyMs} ms` : "—"} />
                  <Metric label={t("Script / snapshot UI")} value={`${rt?.uiScriptMs ?? 0} / ${rt?.uiSnapshotMs ?? 0} ms`} />
                  <Metric label={t("Heap interface")} value={uiHeapBytes != null ? formatBytes(uiHeapBytes) : "—"} />
                  <Metric label={t("Pool SQLCipher (ouvertes / en cache)")} value={`${rt?.dbPool?.opened ?? 0} / ${rt?.dbPool?.idle ?? 0}`} />
                  <Metric label={t("PID / uptime")} value={`${rt?.pid ?? status.pid ?? "?"} · ${Math.floor((rt?.uptimeSecs ?? status.uptimeSecs ?? 0) / 60)} min`} />
                </div>
                <div className="rounded-[10px] border border-line/60 p-3">
                  <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                    <span className="font-medium text-ink">{t("Répartition de l'espace disque")}</span>
                    <span className="text-ink-3">{formatBytes(health.storage.totalBytes)} · {health.storage.totalFiles} {t("fichier(s)")}</span>
                  </div>
                  <div className="mt-2 flex flex-col gap-1.5">
                    {health.storage.items.map((it) => {
                      const pct = health.storage.totalBytes > 0 ? Math.round((it.bytes / health.storage.totalBytes) * 100) : 0;
                      return (
                        <div key={it.key} className="grid grid-cols-[120px_1fr_minmax(0,120px)] items-center gap-2 text-xs">
                          <span className="truncate text-ink-2">{storageLabel(it.key)}</span>
                          <div className="h-2 overflow-hidden rounded-full bg-ink/5">
                            <div className="h-full rounded-full bg-ink/40" style={{ width: `${Math.max(pct, it.bytes > 0 ? 2 : 0)}%` }} />
                          </div>
                          <span className="text-right tabular-nums text-ink-3">{formatBytes(it.bytes)} · {it.files}</span>
                        </div>
                      );
                    })}
                  </div>
                </div>
                <div className="rounded-[10px] border border-line/60 p-3" data-testid="benchmark-result">
                  <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                    <span className="font-medium text-ink">{t("Dernier benchmark")}</span>
                    {latestBenchmark ? <Pill tone={latestBenchmark.level === "ok" ? "ok" : "attention"}>{latestBenchmark.level === "ok" ? t("Rapide") : t("À surveiller")}</Pill> : <span className="text-ink-3">{t("Jamais")}</span>}
                  </div>
                  {latestBenchmark ? (
                    <>
                      <div className="mt-2 grid grid-cols-2 gap-2 sm:grid-cols-4">
                        <Metric label={t("Lecture base")} value={`${latestBenchmark.dbReadMs} ms`} />
                        <Metric label={t("Écriture base")} value={`${latestBenchmark.dbWriteMs} ms`} />
                        <Metric label={t("Vérification audit")} value={`${latestBenchmark.auditVerifyMs} ms`} />
                        <Metric label={t("Statut workspace")} value={`${latestBenchmark.workspaceStatusMs} ms`} />
                      </div>
                      <div className="mt-1 text-[11px] text-ink-3">{formatDateTime(latestBenchmark.timestamp)} · {t("Total {ms} ms", { ms: latestBenchmark.totalMs })}</div>
                    </>
                  ) : (
                    <p className="mt-1 text-xs text-ink-3">{t("Lancez un benchmark pour mesurer la réactivité de la base et de l'audit.")}</p>
                  )}
                </div>
                <div>
                  <div className="text-sm font-medium text-ink">{t("Commandes les plus lentes")}</div>
                  {!rt?.slowCommands?.length ? (
                    <p className="mt-1 text-xs text-ink-3">{t("Aucune mesure pour l'instant.")}</p>
                  ) : (
                    <div className="mt-2 flex flex-col gap-1">
                      {rt.slowCommands.slice(0, 6).map((c) => (
                        <div key={c.command} className="flex items-center justify-between gap-2 text-xs">
                          <span className="truncate font-mono text-ink-2">{c.command}</span>
                          <span className="shrink-0 tabular-nums text-ink-3">{t("{count}× · moy. {avg} ms · max {max} ms", { count: c.count, avg: c.avgMs, max: c.maxMs })}</span>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </>
            )}
          </Card>

          <Card title={t("Service et composants")} actions={<Pill tone={status.agentDb?.ok && audit?.integrity?.ok ? "ok" : "danger"}>{status.agentDb?.ok && audit?.integrity?.ok ? t("Opérationnel") : t("Dégradé")}</Pill>}>
            <div className="grid grid-cols-2 gap-2">
              <Metric label={t("Version")} value={status.version} />
              <Metric label={t("Uptime")} value={`${Math.floor((status.uptimeSecs ?? 0) / 60)} min`} />
              <Metric label={t("Worker connecteurs")} value={worker.running ? t("Actif (PID {pid})", { pid: worker.pid ?? "?" }) : t("Arrêté")} tone={worker.running ? "ok" : "attention"} />
              <Metric label={t("Worker — redémarrages / crashes")} value={`${worker.restarts ?? 0} / ${worker.crashes ?? 0}`} tone={(worker.crashes ?? 0) > 0 ? "attention" : "ok"} />
              <Metric label={t("Connexions SQLCipher (ouvertes / en cache)")} value={`${status.agentDb?.pool?.opened ?? 0} / ${status.agentDb?.pool?.idle ?? 0}`} />
              <Metric label={t("API locale")} value={status.api?.enabled ? `http://127.0.0.1:${status.api.port}/v1` : t("Désactivée")} />
              <Metric label={t("Proxy egress")} value={status.egress?.running ? status.egress?.url : t("Inactif")} tone={status.egress?.running ? "ok" : "attention"} />
              <Metric label={t("Espace disque données")} value={status.diskFreeBytes != null ? formatBytes(status.diskFreeBytes) : t("Inconnu")} />
              <Metric label={t("Connecteurs actifs")} value={status.connectors ?? 0} />
              <Metric label={t("Fournisseurs actifs")} value={status.providers ?? 0} />
            </div>
          </Card>

          <Card title={t("Chiffrement et clés")} actions={<Pill tone={vault.continuous ? "ok" : "attention"}>{vault.continuous ? t("SQLCipher AES-256") : t("Coffre")}</Pill>}>
            <div className="grid grid-cols-2 gap-2">
              <Metric label={t("agent.db")} value={status.agentDb?.ok ? t("Lisible ({bytes})", { bytes: formatBytes(status.agentDb?.bytes ?? 0) }) : t("Illisible")} tone={status.agentDb?.ok ? "ok" : "danger"} />
              <Metric label={t("Workspace chiffré")} value={t("{files} fichier(s), {versions} version(s)", { files: ws.files ?? 0, versions: ws.versions ?? 0 })} tone="ok" />
              <Metric label={t("Workspace — octets")} value={formatBytes(ws.bytes ?? 0)} />
              <Metric label={t("Quotas workspace")} value={`${ws.maxFileBytes ? Math.round(ws.maxFileBytes / 1048576) : 0} Mo / ${ws.maxTotalBytes ? Math.round(ws.maxTotalBytes / 1048576) : 0} Mo`} />
              <Metric label={t("Fichiers ignorés (quota)")} value={ws.skipped ?? 0} tone={(ws.skipped ?? 0) > 0 ? "attention" : undefined} />
              <Metric label={t("Conflits préservés")} value={ws.conflicts ?? 0} tone={(ws.conflicts ?? 0) > 0 ? "attention" : undefined} />
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <TextInput type="password" value={recoveryPass} onChange={(e) => setRecoveryPass(e.target.value)} placeholder={t("Mot de passe de récupération (min. 8 caractères)")} aria-label={t("Mot de passe de récupération")} className="h-9 min-w-[220px] flex-1" />
              <Button size="sm" icon={<KeyRound className="size-3.5" />} loading={busy === "recovery-export"} onClick={() => void exportRecovery()}>{t("Exporter une clé de récupération")}</Button>
            </div>
            {recoveryExport && (
              <div className="rounded-[10px] border border-ok-ink/30 bg-ok-soft/40 p-2 text-xs">
                <div className="font-mono break-all text-ink-3">{recoveryExport.path}</div>
                <div className="mt-2 flex items-center gap-2">
                  <Button size="sm" variant="ghost" icon={<Copy className="size-3.5" />} onClick={() => void navigator.clipboard?.writeText(recoveryExport.blob).then(() => pushToast({ tone: "ok", title: t("Clé copiée") }))}>{t("Copier le blob")}</Button>
                  <span className="text-[11px] text-ink-3">{t("Conservez-le hors de cet ordinateur.")}</span>
                </div>
              </div>
            )}
            <div className="rounded-[10px] border border-line/60 p-3">
              <div className="text-sm font-medium text-ink">{t("Restaurer depuis une clé de récupération")}</div>
              <p className="mt-1 text-xs text-ink-2">{t("Collez le contenu WROOM-RECOVERY-1:… ou le chemin d'un fichier .wroom exporté.")}</p>
              <textarea value={importBlob} onChange={(e) => setImportBlob(e.target.value)} rows={2} placeholder="WROOM-RECOVERY-1:…" className="mt-2 w-full rounded-[10px] border border-line-strong bg-surface px-3 py-2 font-mono text-xs text-ink focus:outline-none" />
              <div className="mt-2 flex flex-wrap items-center gap-2">
                <TextInput type="password" value={importPass} onChange={(e) => setImportPass(e.target.value)} placeholder={t("Mot de passe de récupération")} aria-label={t("Mot de passe de récupération")} className="h-9 min-w-[200px] flex-1" />
                <Button size="sm" variant="secondary" loading={busy === "recovery-import"} disabled={!importBlob.trim() || !importPass.trim()} onClick={() => void importRecovery()}>{t("Restaurer les clés")}</Button>
              </div>
            </div>
          </Card>

          <Card title={t("Sauvegardes et intégrité")} actions={<Pill tone={audit?.integrity?.ok ? "ok" : "danger"}>{audit?.integrity?.ok ? t("Audit intègre") : t("Audit invalide")}</Pill>}>
            <div className="grid grid-cols-2 gap-2">
              <Metric label={t("Sauvegardes")} value={backups.count ?? 0} />
              <Metric label={t("Dernière sauvegarde")} value={backups.latest?.name ?? t("Aucune")} />
              <Metric label={t("Dernière sauvegarde auto")} value={backups.lastAutoBackup ? formatDateTime(backups.lastAutoBackup) : t("Jamais")} />
              <Metric label={t("Chiffrement sauvegardes")} value={backups.hasPassphrase ? t("Mot de passe défini") : t("Sans mot de passe")} />
              <Metric label={t("Entrées d'audit")} value={audit?.head?.count ?? 0} />
              <Metric label={t("Dernier hash d'audit")} value={<span className="font-mono text-[11px]">{(audit?.head?.lastHash ?? "").slice(0, 18)}…</span>} />
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Button size="sm" variant="secondary" icon={<ShieldCheck className="size-3.5" />} loading={busy === "checkpoint"} onClick={() => void createCheckpoint()}>{t("Créer un point d'ancrage d'audit")}</Button>
              <Button size="sm" variant="ghost" icon={<FileCheck2 className="size-3.5" />} loading={busy === "checkpoint-verify"} disabled={!checkpointPath.trim()} onClick={() => void verifyCheckpoint()}>{t("Vérifier un point d'ancrage")}</Button>
              <Button size="sm" variant="ghost" icon={<Download className="size-3.5" />} loading={busy === "usage-json"} onClick={() => void exportUsage("json")}>{t("Usage JSON")}</Button>
              <Button size="sm" variant="ghost" icon={<Download className="size-3.5" />} loading={busy === "usage-csv"} onClick={() => void exportUsage("csv")}>{t("Usage CSV")}</Button>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <TextInput value={checkpointPath} onChange={(e) => setCheckpointPath(e.target.value)} placeholder={t("Chemin du point d'ancrage .json")} aria-label={t("Chemin du point d'ancrage")} className="h-9 min-w-[220px] flex-1 font-mono text-xs" />
              {checkpointResult && <Pill tone={checkpointResult.ok ? "ok" : "danger"}>{checkpointResult.ok ? t("Valide") : checkpointResult.reason}</Pill>}
            </div>
            <div className="flex flex-wrap items-center gap-2 border-t border-line/60 pt-3">
              <Button size="sm" variant="ghost" icon={<ShieldCheck className="size-3.5" />} loading={busy === "verify-all"} onClick={() => void verifyAllBackups()}>{t("Vérifier toutes les sauvegardes")}</Button>
              <Button size="sm" variant="ghost" icon={<RotateCcw className="size-3.5" />} loading={busy === "restore-live"} disabled={!status?.backups?.latest?.name} onClick={() => setConfirmLiveRestore(true)}>{t("Restaurer la dernière sauvegarde maintenant")}</Button>
              <Button size="sm" variant="ghost" icon={<Stethoscope className="size-3.5" />} loading={busy === "test-all"} onClick={() => void runTestAll()}>{t("Tester fournisseurs et connecteurs")}</Button>
            </div>
            <div className="flex flex-wrap items-center gap-2 border-t border-line/60 pt-3">
              <Button size="sm" variant="ghost" icon={<LifeBuoy className="size-3.5" />} loading={busy === "repair"} onClick={() => setConfirmRepair(true)}>{t("Réparer agent.db depuis la dernière sauvegarde valide")}</Button>
              <span className="text-xs text-ink-3">{t("La base illisible est conservée dans backups/unreadable-agent-*.db.")}</span>
            </div>
            {verifyAll && (
              <div className="rounded-[10px] border border-line/60 p-2 text-xs">
                <div className="flex items-center gap-2"><Pill tone={verifyAll.ok ? "ok" : "danger"}>{verifyAll.ok ? t("Toutes valides") : t("{count} invalide(s)", { count: verifyAll.invalid })}</Pill><span className="text-ink-3">{verifyAll.count} archive(s)</span></div>
                {verifyAll.items.filter((i) => !i.ok).map((i) => <p key={i.name} className="mt-1 text-danger-ink">{i.name} — {i.error}</p>)}
              </div>
            )}
            {testAll && (
              <div className="rounded-[10px] border border-line/60 p-2 text-xs">
                <div className="flex items-center gap-2"><Pill tone={testAll.ok ? "ok" : "attention"}>{testAll.ok ? t("Tout répond") : t("{count} en échec", { count: testAll.failed })}</Pill></div>
                <div className="mt-2 grid grid-cols-1 gap-1 sm:grid-cols-2">
                  {testAll.providers.map((p) => <div key={`p-${p.id}`} className="flex items-center justify-between gap-2 rounded bg-surface/60 px-2 py-1"><span className="truncate">{p.label}</span><Pill tone={p.ok ? "ok" : "danger"}>{p.ok ? `${p.latencyMs ?? 0} ms` : t("Échec")}</Pill></div>)}
                  {testAll.connectors.map((c) => <div key={`c-${c.id}`} className="flex items-center justify-between gap-2 rounded bg-surface/60 px-2 py-1"><span className="truncate">{c.label}</span><Pill tone={c.ok ? "ok" : "danger"}>{c.ok ? "OK" : t("Échec")}</Pill></div>)}
                </div>
              </div>
            )}
          </Card>

          <Card title={t("Workspace — historique et versions")} sub={t("Liste des fichiers chiffrés, versions par fichier, diff et restauration.")}>
            <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
              <div className="flex max-h-[220px] flex-col gap-1 overflow-y-auto rounded-[10px] border border-line/60 p-2">
                {files.length === 0 && <p className="text-sm text-ink-3">{t("Aucun fichier dans le workspace.")}</p>}
                {files.map((f) => (
                  <button key={f.path} type="button" onClick={() => void loadHistory(f.path)} className={cx("flex items-center justify-between gap-2 rounded-[8px] px-2 py-1.5 text-left text-sm hover:bg-surface", selectedFile === f.path && "bg-surface font-medium text-ink")}>
                    <span className="min-w-0 truncate font-mono text-xs">{f.path}</span>
                    <span className="shrink-0 text-[11px] text-ink-3">{f.versions} v · {formatBytes(f.bytes)}</span>
                  </button>
                ))}
              </div>
              <div className="flex max-h-[220px] flex-col gap-1 overflow-y-auto rounded-[10px] border border-line/60 p-2">
                {!selectedFile && <p className="text-sm text-ink-3">{t("Sélectionnez un fichier pour voir ses versions.")}</p>}
                {selectedFile && history.length === 0 && <p className="text-sm text-ink-3">{t("Aucune version.")}</p>}
                {history.map((h, i) => (
                  <div key={h.id} className={cx("flex flex-wrap items-center gap-2 rounded-[8px] px-2 py-1.5 text-xs", selectedVersion === h.id && "bg-surface")}>
                    <button type="button" className="flex min-w-0 flex-1 flex-col text-left" onClick={() => { setSelectedVersion(h.id); void loadDiff(selectedFile, h.id); }}>
                      <span className="font-medium text-ink">{t("Version {n}", { n: history.length - i })} · {formatBytes(h.bytes)}</span>
                      <span className="text-ink-3">{formatDateTime(h.createdAt)} · <span className="font-mono">{h.sha256.slice(0, 10)}…</span></span>
                    </button>
                    <Button size="sm" variant="ghost" icon={<History className="size-3.5" />} loading={busy === `restore-${h.id}`} onClick={() => void restoreVersion(selectedFile, h.id)}>{t("Restaurer")}</Button>
                  </div>
                ))}
              </div>
            </div>
            {diff && (
              <div className="rounded-[10px] border border-line/60 bg-ink/5 p-2">
                <div className="flex items-center gap-3 text-xs text-ink-2">
                  <span>{t("Différences")}</span>
                  <span className="text-ok-ink">+{diff.added}</span>
                  <span className="text-danger-ink">−{diff.removed}</span>
                  {diff.truncated && <span className="text-attention-ink">{t("(tronqué)")}</span>}
                </div>
                <pre className="mt-2 max-h-[200px] overflow-auto whitespace-pre-wrap break-words font-mono text-[11px] text-ink-2">{(diff.lines ?? []).join("\n")}</pre>
              </div>
            )}
          </Card>

          {test && (
            <Card title={t("Résultats de l'auto-test")} actions={<Pill tone={test.ok ? "ok" : "danger"}>{test.ok ? t("Tout est prêt") : t("À vérifier")}</Pill>}>
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                {test.items.map((it) => (
                  <div key={it.name} className="flex items-start gap-2 rounded-[10px] border border-line/60 bg-surface/50 px-3 py-2 text-xs">
                    {it.ok ? <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-ok-ink" /> : <AlertTriangle className={cx("mt-0.5 size-4 shrink-0", it.critical ? "text-danger-ink" : "text-attention-ink")} />}
                    <div className="min-w-0">
                      <div className="font-medium text-ink">{it.name}</div>
                      <div className="text-ink-2">{t(it.detail)}</div>
                    </div>
                  </div>
                ))}
              </div>
            </Card>
          )}
        </div>
      )}

      <Confirm
        open={confirmLiveRestore}
        title={t("Restaurer la dernière sauvegarde maintenant ?")}
        body={t("Une sauvegarde de sécurité est créée avant l'opération. agent.db et le workspace sont restaurés immédiatement ; state.json (réglages) reste inchangé.")}
        confirmLabel={t("Restaurer maintenant")}
        cancelLabel={t("Annuler")}
        danger
        onCancel={() => setConfirmLiveRestore(false)}
        onConfirm={() => void restoreLive()}
      />
      <Confirm
        open={confirmVacuum}
        title={t("Compacter la base maintenant ?")}
        body={t("VACUUM réécrit agent.db pour récupérer les pages libres. L'opération peut prendre quelques secondes et s'effectue sans perte de données.")}
        confirmLabel={t("Compacter")}
        cancelLabel={t("Annuler")}
        busy={busy === "vacuum"}
        onCancel={() => setConfirmVacuum(false)}
        onConfirm={() => void optimizeDb(true)}
      />
      <Confirm
        open={confirmRepair}
        title={t("Réparer agent.db depuis la dernière sauvegarde ?")}
        body={t("La base actuelle sera déplacée dans backups/unreadable-agent-*.db avant remplacement par la sauvegarde vérifiée la plus récente. workspace.db n'est pas modifié.")}
        confirmLabel={t("Réparer")}
        cancelLabel={t("Annuler")}
        danger
        onCancel={() => setConfirmRepair(false)}
        onConfirm={() => void repair()}
      />
    </div>
  );
}
