import { useCallback, useEffect, useMemo, useState } from "react";
import { Anchor, Download, FlaskConical, RefreshCw, ScrollText, Search, ShieldCheck, Trash2 } from "lucide-react";
import type { AuditEntry } from "@shared/agent";
import { t } from "@shared/i18n";
import { formatDateTime, formatNumber } from "@shared/format";
import { call } from "../lib/api";
import { navigate } from "../lib/router";
import { onEntity, pushToast } from "../lib/store";
import { Confirm } from "../components/Overlay";
import { cx } from "../lib/ui";
import { Button, IconButton, Pill, SectionTitle, Spinner, TextInput } from "../components/ui";
import { Evaluations } from "./Evaluations";

const STATUS_TONE: Record<string, "ok" | "danger" | "attention" | "neutral"> = { ok: "ok", error: "danger", denied: "danger", warning: "attention", completed: "ok", failed: "danger", cancelled: "neutral", running: "attention" };
const DECISION_LABEL: Record<string, string> = { allowed: "Autorisé (politique)", approved: "Approuvé", denied_policy: "Refusé (politique)", denied_user: "Refusé (utilisateur)", flagged: "Signalé (sécurité)" };

type DeleteTarget = { mode: "one"; entry: AuditEntry } | { mode: "filtered" } | { mode: "all" };

export function Activity({ initialTab }: { initialTab?: string }) {
  const isEvalRoute = initialTab === "evaluations" || initialTab === "evals";
  return isEvalRoute ? <ActivityEvaluations /> : <ActivityAudit />;
}

function ActivityEvaluations() {
  return (
    <div className="flex h-full min-h-0 flex-col px-8 pt-6">
      <SectionTitle
        actions={
          <Button size="sm" variant="ghost" icon={<ScrollText className="size-4" />} onClick={() => navigate("/activity")}>{t("Journal d'audit")}</Button>
        }
      >
        {t("Activité")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Évaluations & rejeu : scénarios de test, vérification des outils et du texte attendus, comparaison des modèles et des profils, rejeu d'exécutions.")}</p>
      <div className="scroll-area mt-4 min-h-0 flex-1 overflow-y-auto pb-5">
        <Evaluations />
      </div>
    </div>
  );
}

function ActivityAudit() {
  const [items, setItems] = useState<AuditEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [status, setStatus] = useState("");
  const [kind, setKind] = useState("");
  const [tool, setTool] = useState("");
  const [period, setPeriod] = useState("all");
  const [query, setQuery] = useState("");
  const [exporting, setExporting] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<DeleteTarget | null>(null);
  const [verifying, setVerifying] = useState(false);
  const [busyExport, setBusyExport] = useState("");
  const [integrity, setIntegrity] = useState<{ ok: boolean; checked: number; reason?: string } | null>(null);
  const [usage, setUsage] = useState<{ total?: { count?: number; totalTokens?: number; costUsd?: number }; byModel?: { providerId?: string; model?: string; kind?: string; count?: number; totalTokens?: number; costUsd?: number }[] } | null>(null);

  const verifyAudit = async () => {
    setVerifying(true);
    try {
      const r = await call<{ ok: boolean; checked: number; brokenId?: number | null; reason?: string }>("agent.auditVerify");
      setIntegrity(r);
      pushToast({ tone: r.ok ? "ok" : "danger", title: r.ok ? t("Journal d'audit intègre ({count} entrées)", { count: r.checked }) : t("Chaîne d'audit invalide : {reason}", { reason: r.reason ?? "" }) }, r.ok ? 3000 : 7000);
    } catch {
      /* toast */
    } finally {
      setVerifying(false);
    }
  };

  const refresh = useCallback(async () => {
    try {
      const r = await call<{ items: AuditEntry[] }>("agent.audit", { limit: 800 }, { quiet: true });
      setItems(r.items ?? []);
    } catch {
      // ignore
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
    call<{ total?: { count?: number; totalTokens?: number; costUsd?: number }; byModel?: { providerId?: string; model?: string; kind?: string; count?: number; totalTokens?: number; costUsd?: number }[] }>("usage.summary", { days: 30 }, { quiet: true }).then(setUsage, () => undefined);
    let timer: ReturnType<typeof setTimeout> | null = null;
    const off = onEntity((type) => {
      if (!type.startsWith("agent.") && type !== "space.updated") return;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => void refresh(), 800);
    });
    return () => {
      off();
      if (timer) clearTimeout(timer);
    };
  }, [refresh]);

  const kinds = useMemo(() => Array.from(new Set(items.map((i) => i.kind))).sort(), [items]);
  const tools = useMemo(() => Array.from(new Set(items.map((i) => i.tool).filter((x): x is string => !!x))).sort(), [items]);
  const statuses = useMemo(() => Array.from(new Set(items.map((i) => i.status))).sort(), [items]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const now = Date.now();
    const minTs = period === "1h" ? now - 3_600_000 : period === "24h" ? now - 86_400_000 : period === "7d" ? now - 7 * 86_400_000 : period === "30d" ? now - 30 * 86_400_000 : 0;
    return items.filter((it) => {
      if (status && it.status !== status) return false;
      if (kind && it.kind !== kind) return false;
      if (tool && (it.tool ?? "") !== tool) return false;
      if (minTs && it.ts < minTs) return false;
      if (!q) return true;
      return `${it.kind} ${it.tool ?? ""} ${it.decision ?? ""} ${it.result ?? ""} ${it.runId ?? ""} ${it.sessionId ?? ""} ${JSON.stringify(it.arguments ?? "")}`.toLowerCase().includes(q);
    });
  }, [items, query, status, kind, tool, period]);

  const stats = useMemo(() => {
    const ok = filtered.filter((i) => i.status === "ok" || i.status === "completed").length;
    const errors = filtered.filter((i) => i.status === "error" || i.status === "failed").length;
    const denied = filtered.filter((i) => i.status === "denied").length;
    const warnings = filtered.filter((i) => i.status === "warning").length;
    const totalMs = filtered.reduce((s, i) => s + (i.durationMs ?? 0), 0);
    return { ok, errors, denied, warnings, totalMs };
  }, [filtered]);

  const exportJson = () => {
    try {
      const blob = new Blob([JSON.stringify({ exportedAt: new Date().toISOString(), count: filtered.length, items: filtered }, null, 2)], { type: "application/json;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `wroom-audit-${Date.now()}.json`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
      pushToast({ tone: "ok", title: t("Journal exporté (JSON)"), body: `${filtered.length}` }, 3500);
    } catch {
      /* ignore */
    }
  };

  const exportCsv = async () => {
    setExporting(true);
    try {
      const r = await call<{ path: string; count: number }>("agent.auditExport");
      pushToast({ tone: "ok", title: t("Journal exporté"), body: `${r.path} (${r.count})` }, 7000);
    } catch {
      // toast
    } finally {
      setExporting(false);
    }
  };

  const createCheckpoint = async () => {
    setBusyExport("checkpoint");
    try {
      const r = await call<{ path: string; count: number }>("agent.auditCheckpoint");
      pushToast({ tone: "ok", title: t("Point d'ancrage d'audit créé"), body: `${r.path} (${r.count})` }, 7000);
    } catch {
      /* toast */
    } finally {
      setBusyExport("");
    }
  };
  const exportUsage = async (format: "json" | "csv") => {
    setBusyExport(`usage-${format}`);
    try {
      const r = await call<{ path: string }>("usage.export", { days: 30, format });
      pushToast({ tone: "ok", title: t("Usage exporté ({format})", { format: format.toUpperCase() }), body: r.path }, 7000);
    } catch {
      /* toast */
    } finally {
      setBusyExport("");
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    try {
      let deleted = 0;
      if (deleteTarget.mode === "one") {
        const r = await call<{ deleted: boolean }>("agent.auditDelete", { id: deleteTarget.entry.id }, { quiet: true });
        deleted = r.deleted ? 1 : 0;
      } else if (deleteTarget.mode === "filtered") {
        const r = await call<{ deleted: number }>("agent.auditDeleteMany", { ids: filtered.map((i) => i.id) }, { quiet: true });
        deleted = r.deleted ?? 0;
      } else {
        const r = await call<{ deleted: number }>("agent.auditClear", {}, { quiet: true });
        deleted = r.deleted ?? 0;
      }
      pushToast({ tone: "ok", title: t("{count} entrée(s) supprimée(s)", { count: deleted }) }, 3000);
      setDeleteTarget(null);
      await refresh();
    } catch {
      /* toast */
    } finally {
      setDeleting(false);
    }
  };

  const resetFilters = () => {
    setQuery("");
    setStatus("");
    setKind("");
    setTool("");
    setPeriod("all");
  };
  const hasFilters = !!(query || status || kind || tool || period !== "all");

  return (
    <div className="flex h-full min-h-0 flex-col px-8 pt-6">
      <SectionTitle
        actions={
          <>
            <Button size="sm" variant="ghost" icon={<FlaskConical className="size-4" />} onClick={() => navigate("/activity/evaluations")}>{t("Évaluations")}</Button>
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
            <Button size="sm" variant="ghost" icon={<ShieldCheck className="size-4" />} loading={verifying} onClick={() => void verifyAudit()}>{t("Vérifier l'intégrité")}</Button>
            <Button size="sm" variant="ghost" icon={<Anchor className="size-4" />} loading={busyExport === "checkpoint"} onClick={() => void createCheckpoint()}>{t("Point d'ancrage")}</Button>
            <Button size="sm" variant="ghost" icon={<Download className="size-4" />} loading={busyExport === "usage-json"} onClick={() => void exportUsage("json")}>{t("Usage JSON")}</Button>
            <Button size="sm" variant="ghost" icon={<Download className="size-4" />} loading={busyExport === "usage-csv"} onClick={() => void exportUsage("csv")}>{t("Usage CSV")}</Button>
            <Button size="sm" variant="ghost" icon={<Download className="size-4" />} onClick={exportJson} disabled={filtered.length === 0}>{t("Exporter JSON")}</Button>
            <Button size="sm" icon={<Download className="size-4" />} loading={exporting} onClick={() => void exportCsv()}>{t("Exporter CSV")}</Button>
            <Button size="sm" variant="ghost" icon={<Trash2 className="size-4" />} disabled={filtered.length === 0 || deleting} onClick={() => setDeleteTarget({ mode: "filtered" })}>{t("Supprimer le filtré")}</Button>
            <Button size="sm" variant="ghost" icon={<Trash2 className="size-4" />} disabled={items.length === 0 || deleting} onClick={() => setDeleteTarget({ mode: "all" })}>{t("Tout effacer")}</Button>
          </>
        }
      >
        {t("Activité")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Journal d'audit complet : exécutions de l'agent, appels d'outils, décisions d'approbation, erreurs et durées. Rien n'est envoyé à l'extérieur.")}</p>

      {integrity && (
        <p className={cx("mt-2 text-xs font-medium", integrity.ok ? "text-ok-ink" : "text-danger-ink")} role="status">
          {integrity.ok ? t("Chaîne HMAC vérifiée : {count} entrées intègres.", { count: integrity.checked }) : t("Intégrité compromise : {reason}", { reason: integrity.reason ?? "" })}
        </p>
      )}
      {usage?.total && (
        <details className="glass-card mt-3 rounded-lg px-4 py-2.5 text-sm">
          <summary className="flex cursor-pointer list-none flex-wrap items-center gap-2 text-ink-2">
            <span className="font-medium text-ink">{t("Consommation & coûts (30 jours)")}</span>
            <span>{t("{count} exécution(s)", { count: usage.total.count ?? 0 })}</span>
            <span className="font-mono text-xs">{formatNumber(usage.total.totalTokens ?? 0)} {t("tokens")}</span>
            <span className="font-mono text-xs">~${(usage.total.costUsd ?? 0).toFixed(4)}</span>
          </summary>
          {(usage.byModel?.length ?? 0) > 0 && (
            <table className="mt-2 w-full text-left text-xs">
              <thead className="text-ink-3">
                <tr><th className="py-1">{t("Fournisseur")}</th><th>{t("Modèle")}</th><th>{t("Type")}</th><th className="text-right">{t("Exécutions")}</th><th className="text-right">{t("Tokens")}</th><th className="text-right">{t("Coût estimé")}</th></tr>
              </thead>
              <tbody>
                {usage.byModel!.map((m, i) => (
                  <tr key={i} className="border-t border-line/60 text-ink">
                    <td className="py-1">{m.providerId || "—"}</td>
                    <td className="font-mono">{m.model || "—"}</td>
                    <td>{m.kind || "run"}</td>
                    <td className="text-right">{m.count ?? 0}</td>
                    <td className="text-right font-mono">{formatNumber(m.totalTokens ?? 0)}</td>
                    <td className="text-right font-mono">${(m.costUsd ?? 0).toFixed(4)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </details>
      )}

      <div className="mt-4 flex flex-wrap items-center gap-2">
        <div className="relative min-w-[220px] flex-1">
          <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-ink-3" aria-hidden />
          <TextInput value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("Rechercher outil, décision, résultat, run…")} className="h-9 pl-9" />
        </div>
        <select aria-label={t("Filtrer par statut")} value={status} onChange={(e) => setStatus(e.target.value)} className="h-9 rounded-full border border-line-strong bg-surface px-3 text-sm text-ink">
          <option value="">{t("Tous les statuts")}</option>
          {statuses.map((s) => <option key={s} value={s}>{s}</option>)}
        </select>
        <select aria-label={t("Filtrer par type")} value={kind} onChange={(e) => setKind(e.target.value)} className="h-9 rounded-full border border-line-strong bg-surface px-3 text-sm text-ink">
          <option value="">{t("Tous les types")}</option>
          {kinds.map((k) => <option key={k} value={k}>{k}</option>)}
        </select>
        <select aria-label={t("Filtrer par outil")} value={tool} onChange={(e) => setTool(e.target.value)} className="h-9 max-w-[180px] rounded-full border border-line-strong bg-surface px-3 text-sm text-ink">
          <option value="">{t("Tous les outils")}</option>
          {tools.map((x) => <option key={x} value={x}>{x}</option>)}
        </select>
        <select aria-label={t("Filtrer par période")} value={period} onChange={(e) => setPeriod(e.target.value)} className="h-9 rounded-full border border-line-strong bg-surface px-3 text-sm text-ink">
          <option value="all">{t("Toute la période")}</option>
          <option value="1h">{t("Dernière heure")}</option>
          <option value="24h">{t("24 heures")}</option>
          <option value="7d">{t("7 jours")}</option>
          <option value="30d">{t("30 jours")}</option>
        </select>
        {hasFilters && <Button size="sm" variant="ghost" onClick={resetFilters}>{t("Réinitialiser")}</Button>}
        <span className="text-xs text-ink-3">{filtered.length} / {items.length}</span>
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-2 text-xs">
        <Pill tone="ok">{`${t("OK")} : ${stats.ok}`}</Pill>
        <Pill tone={stats.errors ? "danger" : "neutral"}>{`${t("Erreurs")} : ${stats.errors}`}</Pill>
        <Pill tone={stats.denied ? "danger" : "neutral"}>{`${t("Refusés")} : ${stats.denied}`}</Pill>
        {stats.warnings > 0 && <Pill tone="attention">{`${t("Alertes")} : ${stats.warnings}`}</Pill>}
        <span className="text-ink-3">{t("Durée cumulée :")} {stats.totalMs >= 1000 ? `${(stats.totalMs / 1000).toFixed(1)} s` : `${stats.totalMs} ms`}</span>
      </div>

      <div className="scroll-area mt-3 min-h-0 flex-1 overflow-y-auto pb-5">
        {loading ? (
          <div className="flex justify-center py-12"><Spinner label={t("Chargement…")} /></div>
        ) : filtered.length === 0 ? (
          <div className="glass-card flex flex-col items-center rounded-lg px-6 py-12 text-center">
            <div className="flex size-14 items-center justify-center rounded-2xl bg-ink/5"><ScrollText className="size-7 text-ink-2" aria-hidden /></div>
            <h2 className="mt-3 text-lg font-semibold text-ink">{items.length === 0 ? t("Aucune activité enregistrée") : t("Aucune activité ne correspond aux filtres")}</h2>
            <p className="mt-1 max-w-md text-sm text-ink-2">{items.length === 0 ? t("Lancez une tâche dans l'écran Agent : les plans, outils et décisions apparaîtront ici.") : undefined}</p>
            {items.length > 0 && <Button size="sm" className="mt-3" onClick={resetFilters}>{t("Réinitialiser les filtres")}</Button>}
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            {filtered.map((it) => {
              const hasDetails = it.arguments != null || !!it.result || !!it.runId || !!it.sessionId;
              return (
                <article key={it.id} className="glass-card rounded-lg px-4 py-3">
                  <div className="flex items-start gap-2">
                    <details className="min-w-0 flex-1">
                      <summary className="flex cursor-pointer list-none flex-wrap items-center gap-2 text-sm">
                        <span className="font-mono text-xs text-ink-3">{formatDateTime(it.ts)}</span>
                        <Pill tone="neutral">{it.kind}</Pill>
                        {it.tool && <span className="font-mono text-xs font-medium text-ink">{it.tool}</span>}
                        {it.decision && <span className="text-xs text-ink-2">{t(DECISION_LABEL[it.decision] ?? it.decision)}</span>}
                        <span className="flex-1" />
                        {it.durationMs != null && <span className="font-mono text-xs text-ink-3">{it.durationMs} ms</span>}
                        <Pill tone={STATUS_TONE[it.status] ?? "neutral"}>{it.status}</Pill>
                      </summary>
                      {hasDetails && (
                        <div className="mt-3 flex flex-col gap-2 text-xs">
                          {(it.runId || it.sessionId) && (
                            <div className="flex flex-wrap gap-3 font-mono text-[11px] text-ink-3">
                              {it.runId && <span>run: {it.runId}</span>}
                              {it.sessionId && <span>session: {it.sessionId}</span>}
                              <span>id: {it.id}</span>
                            </div>
                          )}
                          <div className="grid grid-cols-1 gap-2 md:grid-cols-2">
                            {it.arguments != null && (
                              <div>
                                <div className="mb-1 text-ink-3">{t("Arguments")}</div>
                                <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-[10px] bg-ink/5 p-2 font-mono text-[11px] text-ink-2">{JSON.stringify(it.arguments, null, 2)}</pre>
                              </div>
                            )}
                            {it.result && (
                              <div>
                                <div className="mb-1 text-ink-3">{t("Résultat")}</div>
                                <pre className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-[10px] bg-ink/5 p-2 font-mono text-[11px] text-ink-2">{it.result}</pre>
                              </div>
                            )}
                          </div>
                        </div>
                      )}
                    </details>
                    <IconButton label={t("Supprimer cette entrée")} size="sm" onClick={() => setDeleteTarget({ mode: "one", entry: it })}>
                      <Trash2 className="size-3.5" />
                    </IconButton>
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </div>

      <Confirm
        open={!!deleteTarget}
        title={
          deleteTarget?.mode === "all"
            ? t("Effacer tout le journal d'audit ?")
            : deleteTarget?.mode === "filtered"
              ? t("Supprimer les {count} entrées filtrées ?", { count: filtered.length })
              : t("Supprimer cette entrée d'audit ?")
        }
        body={
          deleteTarget?.mode === "all"
            ? t("Toutes les entrées du journal d'activité seront définitivement supprimées. Les conversations, sauvegardes et fichiers ne sont pas touchés.")
            : deleteTarget?.mode === "filtered"
              ? t("Seules les entrées correspondant aux filtres actuels seront supprimées définitivement.")
              : deleteTarget?.mode === "one"
                ? `${deleteTarget.entry.kind}${deleteTarget.entry.tool ? ` · ${deleteTarget.entry.tool}` : ""} · ${formatDateTime(deleteTarget.entry.ts)}`
                : undefined
        }
        confirmLabel={t("Supprimer")}
        danger
        busy={deleting}
        onCancel={() => setDeleteTarget(null)}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  );
}
