import { useCallback, useEffect, useState } from "react";
import { Clock3, Pencil, Play, Plus, RefreshCw, Trash2, Workflow as WorkflowIcon } from "lucide-react";
import type { AgentSettings, Workflow } from "@shared/agent";
import { t } from "@shared/i18n";
import { formatDateTime } from "@shared/format";
import { call } from "../lib/api";
import { pushToast, useUi } from "../lib/store";
import { Confirm, Dialog } from "../components/Overlay";
import { Button, Field, IconButton, Pill, SectionTitle, Spinner, Switch, TextInput } from "../components/ui";

const TRIGGER_LABEL: Record<string, string> = {
  manual: "Manuel",
  interval: "Intervalle",
  daily: "Quotidien",
  cron: "Cron",
  rss: "Nouveaux éléments RSS",
  webhook: "Webhook entrant",
  email: "E-mail non lu",
  calendar: "Événement calendrier",
};

interface FormState {
  id?: string;
  name: string;
  prompt: string;
  triggerKind: string;
  enabled: boolean;
  intervalMinutes: string;
  time: string;
  cron: string;
  rssUrl: string;
  rssConnector: string;
  emailIntervalMinutes: string;
  calLeadMinutes: string;
  calDays: string;
}

const EMPTY_FORM: FormState = { name: "", prompt: "", triggerKind: "manual", enabled: true, intervalMinutes: "60", time: "09:00", cron: "0 9 * * *", rssUrl: "", rssConnector: "", emailIntervalMinutes: "5", calLeadMinutes: "15", calDays: "1" };

function toForm(w: Workflow): FormState {
  const c = (w.triggerConfig ?? {}) as Record<string, unknown>;
  return {
    id: w.id,
    name: w.name,
    prompt: w.prompt,
    triggerKind: w.triggerKind,
    enabled: w.enabled,
    intervalMinutes: String(c.intervalMinutes ?? 60),
    time: String(c.time ?? "09:00"),
    cron: String(c.cron ?? "0 9 * * *"),
    rssUrl: String(c.url ?? ""),
    rssConnector: String(c.connector ?? ""),
    emailIntervalMinutes: String(c.intervalMinutes ?? 5),
    calLeadMinutes: String(c.leadMinutes ?? 15),
    calDays: String(c.days ?? 1),
  };
}

function triggerSummary(w: Workflow): string {
  const c = (w.triggerConfig ?? {}) as Record<string, unknown>;
  switch (w.triggerKind) {
    case "interval":
      return `${t("Toutes les")} ${c.intervalMinutes ?? 60} min`;
    case "daily":
      return `${t("Chaque jour à")} ${c.time ?? "09:00"}`;
    case "cron":
      return `cron ${c.cron ?? ""}`;
    case "rss":
      return `${t("Flux RSS")} ${c.url ?? c.connector ?? ""}`;
    case "email":
      return `${t("E-mail non lu toutes les")} ${c.intervalMinutes ?? 5} min`;
    case "calendar":
      return `${t("Événement dans")} ${c.leadMinutes ?? 15} min`;
    default:
      return t(TRIGGER_LABEL[w.triggerKind] ?? w.triggerKind);
  }
}

function WorkflowDialog({ open, initial, webhookUrl, onClose, onSaved }: { open: boolean; initial: FormState; webhookUrl: string; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState<FormState>(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setForm(initial);
      setError(null);
    }
  }, [open, initial]);

  const save = async () => {
    if (!form.name.trim() || !form.prompt.trim()) {
      setError(t("Le nom et le prompt sont requis."));
      return;
    }
    const config: Record<string, unknown> = {};
    if (form.triggerKind === "interval") config.intervalMinutes = Number(form.intervalMinutes) || 60;
    if (form.triggerKind === "daily") config.time = form.time;
    if (form.triggerKind === "cron") config.cron = form.cron;
    if (form.triggerKind === "rss") {
      config.intervalMinutes = Number(form.intervalMinutes) || 15;
      if (form.rssUrl.trim()) config.url = form.rssUrl.trim();
      if (form.rssConnector.trim()) config.connector = form.rssConnector.trim();
    }
    if (form.triggerKind === "email") {
      config.intervalMinutes = Number(form.emailIntervalMinutes) || 5;
      if (form.rssConnector.trim()) config.connector = form.rssConnector.trim();
    }
    if (form.triggerKind === "calendar") {
      config.leadMinutes = Number(form.calLeadMinutes) || 15;
      config.days = Number(form.calDays) || 1;
      if (form.rssConnector.trim()) config.connector = form.rssConnector.trim();
    }
    setBusy(true);
    try {
      await call("workflow.save", { id: form.id, name: form.name.trim(), prompt: form.prompt.trim(), triggerKind: form.triggerKind, triggerConfig: config, enabled: form.enabled });
      pushToast({ tone: "ok", title: t("Automatisation enregistrée") }, 2500);
      onSaved();
      onClose();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={form.id ? t("Modifier l'automatisation") : t("Nouvelle automatisation")}
      width={560}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{t("Enregistrer")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label={t("Nom")} htmlFor="wf-name">
          <TextInput id="wf-name" value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} placeholder={t("Ex. Veille tech du matin")} />
        </Field>
        <Field label={t("Prompt exécuté par l'agent")} htmlFor="wf-prompt">
          <textarea id="wf-prompt" rows={3} value={form.prompt} onChange={(e) => setForm({ ...form, prompt: e.target.value })} placeholder={t("Décrivez ce que l'agent doit faire à chaque déclenchement…")} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-base text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        <Field label={t("Déclencheur")} htmlFor="wf-kind">
          <select id="wf-kind" value={form.triggerKind} onChange={(e) => setForm({ ...form, triggerKind: e.target.value })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
            {Object.entries(TRIGGER_LABEL).map(([k, label]) => (
              <option key={k} value={k}>{t(label)}</option>
            ))}
          </select>
        </Field>
        {(form.triggerKind === "interval" || form.triggerKind === "rss") && (
          <Field label={t("Intervalle (minutes)")} htmlFor="wf-interval">
            <TextInput id="wf-interval" type="number" min={1} value={form.intervalMinutes} onChange={(e) => setForm({ ...form, intervalMinutes: e.target.value })} />
          </Field>
        )}
        {form.triggerKind === "daily" && (
          <Field label={t("Heure (HH:MM)")} htmlFor="wf-time">
            <TextInput id="wf-time" value={form.time} onChange={(e) => setForm({ ...form, time: e.target.value })} placeholder="09:00" />
          </Field>
        )}
        {form.triggerKind === "cron" && (
          <Field label={t("Expression cron (min heure jour mois jour-semaine)")} htmlFor="wf-cron" hint={t("Ex. 0 9 * * 1-5 pour 9 h du lundi au vendredi. Le planificateur vérifie toutes les 15 s.")}>
            <TextInput id="wf-cron" value={form.cron} onChange={(e) => setForm({ ...form, cron: e.target.value })} placeholder="0 9 * * *" />
          </Field>
        )}
        {form.triggerKind === "rss" && (
          <>
            <Field label={t("URL du flux RSS/Atom (optionnelle si connecteur)")} htmlFor="wf-rss-url">
              <TextInput id="wf-rss-url" value={form.rssUrl} onChange={(e) => setForm({ ...form, rssUrl: e.target.value })} placeholder="https://…/feed.xml" />
            </Field>
            <Field label={t("Ou identifiant du connecteur RSS")} htmlFor="wf-rss-conn">
              <TextInput id="wf-rss-conn" value={form.rssConnector} onChange={(e) => setForm({ ...form, rssConnector: e.target.value })} placeholder="con_…" />
            </Field>
          </>
        )}
        {form.triggerKind === "email" && (
          <>
            <Field label={t("Intervalle de vérification (minutes)")} htmlFor="wf-email-int">
              <TextInput id="wf-email-int" type="number" min={1} value={form.emailIntervalMinutes} onChange={(e) => setForm({ ...form, emailIntervalMinutes: e.target.value })} />
            </Field>
            <Field label={t("Connecteur e-mail (identifiant, optionnel)")} htmlFor="wf-email-conn">
              <TextInput id="wf-email-conn" value={form.rssConnector} onChange={(e) => setForm({ ...form, rssConnector: e.target.value })} placeholder="con_…" />
            </Field>
          </>
        )}
        {form.triggerKind === "calendar" && (
          <>
            <Field label={t("Prévenir X minutes avant l'événement")} htmlFor="wf-cal-lead">
              <TextInput id="wf-cal-lead" type="number" min={1} max={1440} value={form.calLeadMinutes} onChange={(e) => setForm({ ...form, calLeadMinutes: e.target.value })} />
            </Field>
            <Field label={t("Fenêtre de recherche (jours)")} htmlFor="wf-cal-days">
              <TextInput id="wf-cal-days" type="number" min={1} max={30} value={form.calDays} onChange={(e) => setForm({ ...form, calDays: e.target.value })} />
            </Field>
            <Field label={t("Connecteur calendrier (identifiant, optionnel)")} htmlFor="wf-cal-conn">
              <TextInput id="wf-cal-conn" value={form.rssConnector} onChange={(e) => setForm({ ...form, rssConnector: e.target.value })} placeholder="con_…" />
            </Field>
          </>
        )}
        {form.triggerKind === "webhook" && (
          <div className="rounded-[12px] bg-ink/5 p-3 text-sm text-ink-2">
            <p>{t("Envoyez un POST JSON pour lancer cette automatisation :")}</p>
            <code className="mt-1 block break-all rounded bg-surface px-2 py-1.5 font-mono text-xs text-ink">{webhookUrl || "(activez l'API dans Réglages › API & agent)"}</code>
            <code className="mt-1 block break-all rounded bg-surface px-2 py-1.5 font-mono text-xs text-ink">{`{"workflow_id": "${form.id ?? "…"}"}`}</code>
          </div>
        )}
        <label className="flex items-center gap-2 text-sm text-ink-2">
          <Switch label={t("Activée")} checked={form.enabled} onChange={(v) => setForm({ ...form, enabled: v })} />
          {t("Automatisation activée")}
        </label>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

export function Automations() {
  const api = useUi((s) => s.snap?.api);
  const [workflows, setWorkflows] = useState<Workflow[]>([]);
  const [settings, setSettings] = useState<AgentSettings | null>(null);
  const [loading, setLoading] = useState(true);
  const [dialog, setDialog] = useState<FormState | null>(null);
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [dryResult, setDryResult] = useState<Record<string, unknown> | null>(null);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [history, setHistory] = useState<{ id: number; ts: number; status: string; result?: string; runId?: string }[]>([]);
  const [running, setRunning] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const r = await call<{ items: Workflow[] }>("workflow.list", {}, { quiet: true });
      setWorkflows(r.items ?? []);
    } catch {
      setWorkflows([]);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
    call<AgentSettings>("agent.settings", {}, { quiet: true }).then(setSettings, () => undefined);
    const timer = setInterval(() => void refresh(), 15000);
    return () => clearInterval(timer);
  }, [refresh]);

  const webhookUrl = settings && api ? `${api.access === "lan" ? location.hostname : "127.0.0.1"}:${api.port}/v1/hooks/${settings.inboundWebhookSecret}` : "";
  const webhookFull = webhookUrl ? `http://${webhookUrl}` : "";

  const toggle = async (w: Workflow) => {
    await call("workflow.toggle", { id: w.id, enabled: !w.enabled }, { quiet: true }).catch(() => undefined);
    void refresh();
  };

  const dryRun = async (w: Workflow) => {
    try {
      const r = await call<Record<string, unknown>>("workflow.dryRun", { id: w.id });
      setDryResult({ ...r, workflow: w.name });
    } catch {
      /* toast */
    }
  };
  const openHistory = async () => {
    setHistoryOpen(true);
    const r = await call<{ items: { id: number; ts: number; status: string; result?: string; runId?: string }[] }>("workflow.history", {}, { quiet: true }).catch(() => null);
    setHistory(r?.items ?? []);
  };
  const runNow = async (w: Workflow) => {
    setRunning(w.id);
    try {
      await call("workflow.run", { id: w.id });
      pushToast({ tone: "ok", title: t("Automatisation lancée"), body: t("Suivez l'exécution dans l'écran Agent.") }, 4000);
    } catch {
      // toast shown
    } finally {
      setRunning(null);
      void refresh();
    }
  };

  const remove = async (id: string) => {
    await call("workflow.remove", { id }, { quiet: true }).catch(() => undefined);
    setDeleteId(null);
    void refresh();
  };

  return (
    <div className="flex h-full min-h-0 flex-col px-8 pt-6">
      <SectionTitle
        actions={
          <>
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
            <Button size="sm" variant="ghost" onClick={() => void openHistory()}>{t("Historique")}</Button>
            <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setDialog(EMPTY_FORM)}>{t("Nouvelle automatisation")}</Button>
          </>
        }
      >
        {t("Automatisations")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Lancez l'agent automatiquement selon un intervalle, une heure quotidienne, une expression cron, un nouveau flux RSS ou un webhook entrant.")}</p>

      <div className="scroll-area mt-4 min-h-0 flex-1 overflow-y-auto pb-5">
        {loading ? (
          <div className="flex justify-center py-12"><Spinner label={t("Chargement…")} /></div>
        ) : workflows.length === 0 ? (
          <div className="glass-card flex flex-col items-center rounded-lg px-6 py-12 text-center">
            <div className="flex size-14 items-center justify-center rounded-2xl bg-ink/5"><WorkflowIcon className="size-7 text-ink-2" aria-hidden /></div>
            <h2 className="mt-3 text-lg font-semibold text-ink">{t("Aucune automatisation")}</h2>
            <p className="mt-1 max-w-md text-sm text-ink-2">{t("Exemple : chaque matin à 8 h, résumer les nouveaux e-mails et les actualités de vos flux RSS.")}</p>
            <Button className="mt-4" icon={<Plus className="size-4" />} onClick={() => setDialog(EMPTY_FORM)}>{t("Créer une automatisation")}</Button>
          </div>
        ) : (
          <div className="flex flex-col gap-3">
            {workflows.map((w) => (
              <article key={w.id} className="glass-card flex flex-wrap items-center gap-4 rounded-lg p-4">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="text-md font-semibold text-ink">{w.name}</h2>
                    <Pill tone="neutral" icon={<Clock3 className="size-3.5" aria-hidden />}>{triggerSummary(w)}</Pill>
                    {w.lastStatus && <Pill tone={w.lastStatus === "completed" ? "ok" : w.lastStatus === "error" || w.lastStatus === "failed" ? "danger" : "attention"}>{w.lastStatus}</Pill>}
                  </div>
                  <p className="mt-1 line-clamp-2 max-w-3xl whitespace-pre-wrap text-sm text-ink-2">{w.prompt}</p>
                  <p className="mt-1 text-xs text-ink-3">
                    {w.lastRunAt ? `${t("Dernière exécution :")} ${formatDateTime(w.lastRunAt)}` : t("Jamais exécutée")}
                    {w.lastError ? ` · ${w.lastError}` : ""}
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  <Switch label={t("Activée")} checked={w.enabled} onChange={() => void toggle(w)} />
                  <Button size="sm" variant="ghost" onClick={() => void dryRun(w)}>{t("Tester à blanc")}</Button>
                  <Button size="sm" icon={<Play className="size-3.5" />} loading={running === w.id} onClick={() => void runNow(w)}>{t("Exécuter")}</Button>
                  <IconButton label={t("Modifier")} size="sm" onClick={() => setDialog(toForm(w))}><Pencil className="size-4" /></IconButton>
                  <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteId(w.id)}><Trash2 className="size-4" /></IconButton>
                </div>
              </article>
            ))}
          </div>
        )}
        {workflows.some((w) => w.triggerKind === "webhook") && (
          <div className="glass-card mt-4 rounded-lg p-4 text-sm text-ink-2">
            <div className="font-medium text-ink">{t("Webhook entrant")}</div>
            <p className="mt-1">{t("Activez l'API dans Réglages › API & agent, puis envoyez un POST JSON avec l'identifiant du workflow.")}</p>
            <code className="mt-2 block break-all rounded-[10px] bg-ink/5 px-3 py-2 font-mono text-xs text-ink">{webhookFull || "(API désactivée)"}</code>
          </div>
        )}
      </div>

      {dryResult && (
        <Dialog open onClose={() => setDryResult(null)} title={t("Test à blanc — {name}", { name: String(dryResult.workflow ?? "") })} width={520} footer={<Button onClick={() => setDryResult(null)}>{t("Fermer")}</Button>}>
          <div className="flex flex-col gap-2 text-sm">
            <Pill tone="ok">{t("Validation réussie")}</Pill>
            <p className="text-ink-2">{String(dryResult.summary ?? "")}</p>
            <dl className="grid grid-cols-[160px_1fr] gap-1.5 text-xs">
              <dt className="text-ink-3">{t("Déclencheur")}</dt><dd className="text-ink-2">{String(dryResult.triggerKind ?? "")}</dd>
              <dt className="text-ink-3">{t("Tokens estimés")}</dt><dd className="text-ink-2">{String(dryResult.estimatedTokens ?? "")}</dd>
              <dt className="text-ink-3">{t("Prochaine exécution")}</dt><dd className="text-ink-2">{dryResult.nextRunAt ? formatDateTime(Number(dryResult.nextRunAt)) : t("À la demande / webhook")}</dd>
              <dt className="text-ink-3">{t("Lancerait l'agent")}</dt><dd className="text-ink-2">{dryResult.wouldRun ? t("Oui") : t("Non")}</dd>
            </dl>
            <pre className="max-h-52 overflow-auto whitespace-pre-wrap rounded-[10px] bg-ink/5 p-3 text-xs text-ink-2">{String(dryResult.prompt ?? "")}</pre>
          </div>
        </Dialog>
      )}
      {historyOpen && (
        <Dialog open onClose={() => setHistoryOpen(false)} title={t("Historique des automatisations")} width={620} footer={<Button onClick={() => setHistoryOpen(false)}>{t("Fermer")}</Button>}>
          {history.length === 0 ? <p className="text-sm text-ink-3">{t("Aucune exécution enregistrée.")}</p> : (
            <div className="flex max-h-[420px] flex-col gap-2 overflow-y-auto text-sm">
              {history.map((h) => (
                <div key={h.id} className="rounded-[10px] border border-line/60 px-3 py-2">
                  <div className="flex items-center gap-2"><Pill tone={h.status === "ok" ? "ok" : "danger"}>{h.status}</Pill><span className="text-xs text-ink-3">{formatDateTime(h.ts)}</span></div>
                  <p className="mt-1 break-words text-xs text-ink-2">{h.result ?? ""}</p>
                </div>
              ))}
            </div>
          )}
        </Dialog>
      )}
      {dialog && <WorkflowDialog open initial={dialog} webhookUrl={webhookFull} onClose={() => setDialog(null)} onSaved={() => void refresh()} />}
      <Confirm open={!!deleteId} title={t("Supprimer cette automatisation ?")} confirmLabel={t("Supprimer")} danger onCancel={() => setDeleteId(null)} onConfirm={() => deleteId && void remove(deleteId)} />
    </div>
  );
}
