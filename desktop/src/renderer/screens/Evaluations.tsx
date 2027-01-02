import { useCallback, useEffect, useState } from "react";
import { CheckCircle2, FlaskConical, Pencil, Play, Plus, RefreshCw, RotateCcw, Trash2, XCircle } from "lucide-react";
import type { AgentProfile } from "@shared/agent";
import type { ProviderView } from "@shared/types";
import { formatDateTime, formatElapsed, formatNumber } from "@shared/format";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { rememberAgentSession } from "../lib/agentBridge";
import { navigate } from "../lib/router";
import { onEntity, pushToast, useUi } from "../lib/store";
import { Confirm, Dialog } from "../components/Overlay";
import { Button, Field, IconButton, Pill, Switch, TextInput } from "../components/ui";

export interface EvalCaseView {
  id: string;
  name: string;
  prompt: string;
  expectTools: string[];
  forbidTools: string[];
  expectText: string;
  profileId?: string | null;
  providerId?: string | null;
  model?: string | null;
  enabled: boolean;
  createdAt?: number;
  updatedAt?: number;
}

export interface EvalCheck {
  name: string;
  ok: boolean;
  detail?: string;
}

export interface EvalResultView {
  id: string;
  caseId?: string | null;
  caseName: string;
  runId?: string | null;
  sessionId?: string | null;
  profileId?: string | null;
  providerId?: string | null;
  model?: string | null;
  status: string;
  passed: boolean;
  checks: EvalCheck[];
  error?: string | null;
  tokens: number;
  costUsd: number;
  durationMs: number;
  createdAt: number;
  endedAt?: number | null;
}

export interface EvalSummary {
  cases: number;
  enabledCases: number;
  results: number;
  passed: number;
  failed: number;
  running: number;
  passRate: number;
  totalCostUsd: number;
  avgDurationMs: number;
}

interface EvalPayload {
  cases: EvalCaseView[];
  results: EvalResultView[];
  summary: EvalSummary;
}

interface EvalFormState {
  id?: string;
  name: string;
  prompt: string;
  expectTools: string;
  forbidTools: string;
  expectText: string;
  profileId: string;
  providerId: string;
  model: string;
  enabled: boolean;
}

const EMPTY_FORM: EvalFormState = {
  name: "",
  prompt: "",
  expectTools: "",
  forbidTools: "",
  expectText: "",
  profileId: "",
  providerId: "",
  model: "",
  enabled: true,
};

function splitList(raw: string): string[] {
  return raw.split(/[,\n]/).map((s) => s.trim()).filter(Boolean);
}

function EvalCaseDialog({ open, initial, profiles, providers, onClose, onSaved }: { open: boolean; initial: EvalCaseView | null; profiles: AgentProfile[]; providers: ProviderView[]; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState<EvalFormState>(EMPTY_FORM);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setForm(initial ? {
      id: initial.id,
      name: initial.name,
      prompt: initial.prompt,
      expectTools: (initial.expectTools ?? []).join(", "),
      forbidTools: (initial.forbidTools ?? []).join(", "),
      expectText: initial.expectText ?? "",
      profileId: initial.profileId ?? "",
      providerId: initial.providerId ?? "",
      model: initial.model ?? "",
      enabled: initial.enabled !== false,
    } : EMPTY_FORM);
    setError(null);
  }, [open, initial]);

  const selectedProvider = providers.find((p) => p.id === form.providerId);

  const save = async () => {
    if (!form.name.trim()) { setError(t("Le nom du scénario est requis.")); return; }
    if (!form.prompt.trim()) { setError(t("Le prompt du scénario est requis.")); return; }
    setBusy(true);
    setError(null);
    try {
      await call("eval.caseSave", {
        id: form.id,
        name: form.name.trim(),
        prompt: form.prompt.trim(),
        expectTools: splitList(form.expectTools),
        forbidTools: splitList(form.forbidTools),
        expectText: form.expectText.trim(),
        profileId: form.profileId || null,
        providerId: form.providerId || null,
        model: form.model.trim() || null,
        enabled: form.enabled,
      });
      pushToast({ tone: "ok", title: t("Scénario enregistré") }, 2500);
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
      title={initial ? t("Modifier le scénario") : t("Nouveau scénario d'évaluation")}
      width={680}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{initial ? t("Enregistrer") : t("Créer le scénario")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-sm text-ink-2">{t("Un scénario lance une mission réelle avec le prompt et le profil choisis, puis vérifie les outils appelés et le texte attendu.")}</p>
        <Field label={t("Nom du scénario")} htmlFor="eval-name">
          <TextInput id="eval-name" data-autofocus value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} placeholder={t("Ex. Recherche Aube avec outils web")} maxLength={120} />
        </Field>
        <Field label={t("Prompt exécuté par l'agent")} htmlFor="eval-prompt">
          <textarea id="eval-prompt" rows={4} value={form.prompt} onChange={(e) => setForm({ ...form, prompt: e.target.value })} placeholder={t("Décrivez la mission à évaluer…")} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-base text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t("Outils attendus (séparés par des virgules)")} htmlFor="eval-expect-tools" hint={t("Tous doivent apparaître dans les appels d'outils.")}>
            <TextInput id="eval-expect-tools" value={form.expectTools} onChange={(e) => setForm({ ...form, expectTools: e.target.value })} placeholder="web_search, read_file" className="font-mono text-sm" />
          </Field>
          <Field label={t("Outils interdits (optionnel)")} htmlFor="eval-forbid-tools" hint={t("Aucun ne doit être appelé.")}>
            <TextInput id="eval-forbid-tools" value={form.forbidTools} onChange={(e) => setForm({ ...form, forbidTools: e.target.value })} placeholder="run_shell" className="font-mono text-sm" />
          </Field>
        </div>
        <Field label={t("Texte attendu dans la réponse (optionnel)")} htmlFor="eval-expect-text" hint={t("Recherche insensible à la casse.")}>
          <TextInput id="eval-expect-text" value={form.expectText} onChange={(e) => setForm({ ...form, expectText: e.target.value })} placeholder={t("Ex. packshot Aube")} />
        </Field>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t("Profil d'agent (optionnel)")} htmlFor="eval-profile">
            <select id="eval-profile" value={form.profileId} onChange={(e) => setForm({ ...form, profileId: e.target.value })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
              <option value="">{t("Agent principal")}</option>
              {profiles.filter((p) => p.enabled || p.id === form.profileId).map((p) => (
                <option key={p.id} value={p.id}>{p.name}{p.enabled ? "" : ` ${t("(désactivé)")}`}</option>
              ))}
            </select>
          </Field>
          <Field label={t("Fournisseur (optionnel)")} htmlFor="eval-provider">
            <select id="eval-provider" value={form.providerId} onChange={(e) => setForm({ ...form, providerId: e.target.value, model: "" })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
              <option value="">{t("Hérité du profil / agent")}</option>
              {providers.filter((p) => p.enabled).map((p) => <option key={p.id} value={p.id}>{p.label}</option>)}
            </select>
          </Field>
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t("Modèle (optionnel)")} htmlFor="eval-model">
            <TextInput id="eval-model" list="eval-model-options" value={form.model} onChange={(e) => setForm({ ...form, model: e.target.value })} placeholder={t("Hérité")} />
            <datalist id="eval-model-options">
              {(selectedProvider?.availableModels ?? []).map((m) => <option key={m} value={m} />)}
            </datalist>
          </Field>
          <Field label={t("Actif")} htmlFor="eval-enabled">
            <div className="flex h-10 items-center"><Switch label={t("Scénario actif")} checked={form.enabled} onChange={(v) => setForm({ ...form, enabled: v })} /></div>
          </Field>
        </div>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

export function Evaluations() {
  const [data, setData] = useState<EvalPayload | null>(null);
  const [profiles, setProfiles] = useState<AgentProfile[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [dialog, setDialog] = useState<{ item: EvalCaseView | null } | null>(null);
  const [deleteCase, setDeleteCase] = useState<EvalCaseView | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const providers = useUi((s) => s.snap?.providers) ?? [];

  const load = useCallback(async (silent = false) => {
    if (!silent) setRefreshing(true);
    try {
      const payload = await call<EvalPayload>("eval.list", {}, { quiet: silent });
      setData(payload);
    } catch {
      if (!silent) setData(null);
    } finally {
      setLoading(false);
      if (!silent) setRefreshing(false);
    }
  }, []);

  const loadProfiles = useCallback(async () => {
    try {
      const r = await call<{ items: AgentProfile[] }>("agentProfile.list", {}, { quiet: true });
      setProfiles(r.items ?? []);
    } catch {
      setProfiles([]);
    }
  }, []);

  useEffect(() => {
    void load(false);
    void loadProfiles();
    const timer = setInterval(() => void load(true), 3000);
    let debounce: ReturnType<typeof setTimeout> | null = null;
    const off = onEntity((type) => {
      if (type !== "eval") return;
      if (debounce) clearTimeout(debounce);
      debounce = setTimeout(() => void load(true), 250);
    });
    return () => {
      clearInterval(timer);
      if (debounce) clearTimeout(debounce);
      off();
    };
  }, [load, loadProfiles]);

  const summary = data?.summary;
  const cases = data?.cases ?? [];
  const results = data?.results ?? [];
  const profileName = (id?: string | null) => {
    if (!id) return null;
    return profiles.find((p) => p.id === id)?.name ?? id;
  };

  const runCase = async (c: EvalCaseView) => {
    setBusy(`run:${c.id}`);
    try {
      await call("eval.runCase", { id: c.id });
      pushToast({ tone: "ok", title: t("Évaluation lancée") }, 2500);
      await load(true);
    } catch {
      /* toast */
    } finally {
      setBusy(null);
    }
  };

  const runAll = async () => {
    setBusy("run-all");
    try {
      const r = await call<{ count: number }>("eval.runAll", {});
      pushToast({ tone: "ok", title: t("Évaluations lancées ({count})", { count: r.count }) }, 3000);
      await load(true);
    } catch {
      /* toast */
    } finally {
      setBusy(null);
    }
  };

  const removeCase = async () => {
    if (!deleteCase) return;
    setBusy(`delete:${deleteCase.id}`);
    try {
      await call("eval.caseDelete", { id: deleteCase.id });
      pushToast({ tone: "ok", title: t("Scénario supprimé") }, 2500);
      setDeleteCase(null);
      await load(true);
    } catch {
      /* toast */
    } finally {
      setBusy(null);
    }
  };

  const viewRun = (r: EvalResultView) => {
    if (!r.sessionId) return;
    rememberAgentSession(r.sessionId);
    navigate("/agent");
  };

  const replay = async (r: EvalResultView) => {
    if (!r.runId) return;
    setBusy(`replay:${r.id}`);
    try {
      const res = await call<{ runId: string; sessionId: string }>("eval.replayRun", { runId: r.runId });
      pushToast({ tone: "ok", title: t("Exécution rejouée") }, 3000);
      rememberAgentSession(res.sessionId);
      navigate("/agent");
    } catch {
      /* toast */
    } finally {
      setBusy(null);
    }
  };

  if (loading && !data) {
    return <div className="flex justify-center py-12"><SpinnerInline /></div>;
  }

  return (
    <div data-testid="evaluations">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="flex items-center gap-2 text-md font-semibold text-ink"><FlaskConical className="size-4 text-accent-ink" aria-hidden />{t("Scénarios d'évaluation")}</h2>
          <p className="mt-1 text-sm text-ink-2">{t("Lancez des missions réelles et vérifiez automatiquement les outils appelés et le texte attendu. Les exécutions sont facturées comme des missions normales.")}</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} loading={refreshing} onClick={() => void load(false)}>{t("Actualiser")}</Button>
          <Button size="sm" icon={<Play className="size-4" />} loading={busy === "run-all"} disabled={!summary || summary.running > 0 || summary.enabledCases === 0} onClick={() => void runAll()}>{t("Tout évaluer")}</Button>
          <Button size="sm" variant="primary" icon={<Plus className="size-4" />} onClick={() => setDialog({ item: null })}>{t("Nouveau scénario")}</Button>
        </div>
      </div>

      {summary && (
        <div className="mt-4 grid grid-cols-2 gap-3 lg:grid-cols-4">
          {[
            { label: t("Scénarios actifs"), value: `${summary.enabledCases}/${summary.cases}`, sub: summary.running > 0 ? t("{count} en cours", { count: summary.running }) : t("prêts à évaluer") },
            { label: t("Taux de réussite"), value: `${summary.passRate}%`, sub: `${summary.passed} ${t("réussis")} · ${summary.failed} ${t("échoués")}` },
            { label: t("Coût cumulé"), value: `$${Number(summary.totalCostUsd || 0).toFixed(4)}`, sub: t("{count} résultat(s)", { count: summary.results }) },
            { label: t("Durée moyenne"), value: summary.avgDurationMs > 0 ? formatElapsed(summary.avgDurationMs) : "—", sub: t("par scénario terminé") },
          ].map((kpi) => (
            <div key={kpi.label} className="glass-card rounded-lg p-4" data-testid={`eval-kpi-${kpi.label}`}>
              <div className="text-xs font-medium uppercase tracking-wide text-ink-3">{kpi.label}</div>
              <div className="mt-1 text-2xl font-semibold leading-none tracking-tight text-ink">{kpi.value}</div>
              <div className="mt-1.5 truncate text-xs text-ink-2">{kpi.sub}</div>
            </div>
          ))}
        </div>
      )}

      <section className="mt-5" aria-label={t("Scénarios")}>
        {cases.length === 0 ? (
          <div className="glass-card flex flex-col items-center rounded-lg px-6 py-10 text-center">
            <FlaskConical className="size-8 text-ink-3" aria-hidden />
            <h3 className="mt-2 text-base font-semibold text-ink">{t("Aucun scénario d'évaluation")}</h3>
            <p className="mt-1 max-w-lg text-sm text-ink-2">{t("Créez un scénario (prompt, outils attendus, texte attendu, profil) pour mesurer la fiabilité de vos modèles et profils d'agents.")}</p>
            <Button className="mt-3" size="sm" icon={<Plus className="size-4" />} onClick={() => setDialog({ item: null })}>{t("Créer un scénario")}</Button>
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            {cases.map((c) => (
              <article key={c.id} data-testid={`eval-case-${c.id}`} className={`glass-card rounded-lg p-4 ${c.enabled ? "" : "opacity-65"}`}>
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className="text-sm font-semibold text-ink">{c.name}</h3>
                      <Pill tone={c.enabled ? "ok" : "attention"}>{c.enabled ? t("Actif") : t("En pause")}</Pill>
                      {c.profileId && <Pill tone="accent">{profileName(c.profileId)}</Pill>}
                    </div>
                    <p className="mt-1 line-clamp-2 whitespace-pre-wrap text-xs text-ink-2">{c.prompt}</p>
                    <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-[11px]">
                      {c.expectTools?.map((tool) => <span key={tool} className="rounded-full bg-ok-soft px-2 py-0.5 font-mono text-ok-ink">+ {tool}</span>)}
                      {c.forbidTools?.map((tool) => <span key={tool} className="rounded-full bg-danger/10 px-2 py-0.5 font-mono text-danger-ink">− {tool}</span>)}
                      {c.expectText && <span className="rounded-full bg-ink/5 px-2 py-0.5 text-ink-2">{t("Texte :")} “{c.expectText}”</span>}
                      {(c.providerId || c.model) && <span className="font-mono text-ink-3">{[c.providerId, c.model].filter(Boolean).join(" · ")}</span>}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    <Button size="sm" variant="secondary" icon={<Play className="size-3.5" />} loading={busy === `run:${c.id}`} disabled={!!summary?.running} onClick={() => void runCase(c)}>{t("Lancer")}</Button>
                    <IconButton label={t("Modifier")} size="sm" onClick={() => setDialog({ item: c })}><Pencil className="size-4" /></IconButton>
                    <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteCase(c)}><Trash2 className="size-4" /></IconButton>
                  </div>
                </div>
              </article>
            ))}
          </div>
        )}
      </section>

      <section className="mt-6" aria-label={t("Résultats d'évaluation")}>
        <h2 className="text-md font-semibold text-ink">{t("Résultats & rejeu")}</h2>
        {results.length === 0 ? (
          <p className="mt-2 text-sm text-ink-3">{t("Aucun résultat pour l'instant. Lancez un scénario pour vérifier un modèle ou un profil.")}</p>
        ) : (
          <div className="mt-2 flex flex-col gap-2">
            {results.map((r) => (
              <article key={r.id} data-testid={`eval-result-${r.id}`} className="glass-card rounded-lg px-4 py-3">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      {r.status === "running" ? (
                        <Pill tone="attention">{t("En cours")}</Pill>
                      ) : r.passed ? (
                        <Pill tone="ok" icon={<CheckCircle2 className="size-3.5" aria-hidden />}>{t("Réussi")}</Pill>
                      ) : (
                        <Pill tone="danger" icon={<XCircle className="size-3.5" aria-hidden />}>{t("Échoué")}</Pill>
                      )}
                      <span className="text-sm font-semibold text-ink">{r.caseName}</span>
                      <span className="font-mono text-[10px] text-ink-3">{formatDateTime(r.createdAt)}</span>
                    </div>
                    {r.checks?.length > 0 && (
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        {r.checks.map((check, i) => (
                          <span
                            key={`${check.name}-${i}`}
                            title={check.detail}
                            className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-mono text-[10px] ${check.ok ? "bg-ok-soft text-ok-ink" : "bg-danger/10 text-danger-ink"}`}
                          >
                            {check.ok ? <CheckCircle2 className="size-3" aria-hidden /> : <XCircle className="size-3" aria-hidden />}
                            {check.name}
                          </span>
                        ))}
                      </div>
                    )}
                    {r.error && <p className="mt-1 text-xs text-danger-ink">{r.error}</p>}
                    <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-[11px] text-ink-3">
                      <span>{r.status === "running" ? t("En cours") : formatElapsed(r.durationMs)}</span>
                      <span>{formatNumber(r.tokens)} {t("tokens")}</span>
                      <span>${Number(r.costUsd || 0).toFixed(4)}</span>
                      {r.model && <span>{r.model}</span>}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    {r.sessionId && <Button size="sm" variant="ghost" onClick={() => viewRun(r)}>{t("Voir l'exécution")}</Button>}
                    {r.runId && <Button size="sm" variant="ghost" icon={<RotateCcw className="size-3.5" />} loading={busy === `replay:${r.id}`} onClick={() => void replay(r)}>{t("Rejouer")}</Button>}
                  </div>
                </div>
              </article>
            ))}
          </div>
        )}
      </section>

      <EvalCaseDialog open={!!dialog} initial={dialog?.item ?? null} profiles={profiles} providers={providers} onClose={() => setDialog(null)} onSaved={() => void load(true)} />
      <Confirm
        open={!!deleteCase}
        title={t("Supprimer ce scénario ?")}
        body={deleteCase ? t("Le scénario « {name} » sera supprimé ; ses résultats passés restent dans l'historique.", { name: deleteCase.name }) : undefined}
        confirmLabel={t("Supprimer")}
        danger
        busy={!!busy && busy.startsWith("delete:")}
        onCancel={() => setDeleteCase(null)}
        onConfirm={() => void removeCase()}
      />
    </div>
  );
}

function SpinnerInline() {
  return (
    <div className="flex items-center gap-2 text-sm text-ink-2" role="status">
      <RefreshCw className="size-4 animate-spin" aria-hidden />
      {t("Chargement…")}
    </div>
  );
}
