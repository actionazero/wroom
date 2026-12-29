import { useCallback, useEffect, useMemo, useState } from "react";
import { Download, RefreshCw, ScrollText, Search } from "lucide-react";
import type { AuditEntry } from "@shared/agent";
import { t } from "@shared/i18n";
import { formatDateTime } from "@shared/format";
import { call } from "../lib/api";
import { onEntity, pushToast } from "../lib/store";
import { Button, Pill, SectionTitle, Spinner, TextInput } from "../components/ui";

const STATUS_TONE: Record<string, "ok" | "danger" | "attention" | "neutral"> = { ok: "ok", error: "danger", denied: "danger", completed: "ok", failed: "danger", cancelled: "neutral", running: "attention" };
const DECISION_LABEL: Record<string, string> = { allowed: "Autorisé (politique)", approved: "Approuvé", denied_policy: "Refusé (politique)", denied_user: "Refusé (utilisateur)" };

export function Activity() {
  const [items, setItems] = useState<AuditEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [status, setStatus] = useState("");
  const [query, setQuery] = useState("");
  const [exporting, setExporting] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const r = await call<{ items: AuditEntry[] }>("agent.audit", { limit: 400 }, { quiet: true });
      setItems(r.items ?? []);
    } catch {
      // ignore
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
    let timer: ReturnType<typeof setTimeout> | null = null;
    const off = onEntity((type) => {
      if (!type.startsWith("agent.")) return;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => void refresh(), 800);
    });
    return () => {
      off();
      if (timer) clearTimeout(timer);
    };
  }, [refresh]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return items.filter((it) => {
      if (status && it.status !== status) return false;
      if (!q) return true;
      return `${it.kind} ${it.tool ?? ""} ${it.decision ?? ""} ${it.result ?? ""} ${JSON.stringify(it.arguments ?? "")}`.toLowerCase().includes(q);
    });
  }, [items, query, status]);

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

  return (
    <div className="flex h-full min-h-0 flex-col px-8 pt-6">
      <SectionTitle
        actions={
          <>
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
            <Button size="sm" icon={<Download className="size-4" />} loading={exporting} onClick={() => void exportCsv()}>{t("Exporter CSV")}</Button>
          </>
        }
      >
        {t("Activité")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Journal d'audit complet : exécutions de l'agent, appels d'outils, décisions d'approbation, erreurs et durées. Rien n'est envoyé à l'extérieur.")}</p>

      <div className="mt-4 flex flex-wrap items-center gap-2">
        <div className="relative min-w-[220px] flex-1">
          <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-ink-3" aria-hidden />
          <TextInput value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("Rechercher outil, décision, résultat…")} className="h-9 pl-9" />
        </div>
        <select aria-label={t("Filtrer par statut")} value={status} onChange={(e) => setStatus(e.target.value)} className="h-9 rounded-full border border-line-strong bg-surface px-3 text-sm text-ink">
          <option value="">{t("Tous les statuts")}</option>
          <option value="ok">{t("OK")}</option>
          <option value="error">{t("Erreur")}</option>
          <option value="denied">{t("Refusé")}</option>
          <option value="completed">completed</option>
          <option value="failed">failed</option>
          <option value="cancelled">cancelled</option>
          <option value="running">running</option>
        </select>
        <span className="text-xs text-ink-3">{filtered.length} / {items.length}</span>
      </div>

      <div className="scroll-area mt-3 min-h-0 flex-1 overflow-y-auto pb-5">
        {loading ? (
          <div className="flex justify-center py-12"><Spinner label={t("Chargement…")} /></div>
        ) : filtered.length === 0 ? (
          <div className="glass-card flex flex-col items-center rounded-lg px-6 py-12 text-center">
            <div className="flex size-14 items-center justify-center rounded-2xl bg-ink/5"><ScrollText className="size-7 text-ink-2" aria-hidden /></div>
            <h2 className="mt-3 text-lg font-semibold text-ink">{t("Aucune activité enregistrée")}</h2>
            <p className="mt-1 max-w-md text-sm text-ink-2">{t("Lancez une tâche dans l'écran Agent : les plans, outils et décisions apparaîtront ici.")}</p>
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            {filtered.map((it) => {
              const hasDetails = it.arguments != null || !!it.result;
              return (
                <article key={it.id} className="glass-card rounded-lg px-4 py-3">
                  <details>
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
                      <div className="mt-3 grid grid-cols-1 gap-2 text-xs md:grid-cols-2">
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
                    )}
                  </details>
                </article>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
