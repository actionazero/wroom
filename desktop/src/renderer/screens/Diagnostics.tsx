import { AlertTriangle, CheckCircle2, Copy, Download, FileCheck2, History, KeyRound, LifeBuoy, RefreshCw, RotateCcw, ShieldCheck, Stethoscope, Wrench } from "lucide-react";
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
    const timer = setInterval(() => void refresh(), 15000);
    return () => clearInterval(timer);
  }, [refresh]);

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
