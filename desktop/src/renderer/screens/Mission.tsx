import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Activity, ArrowRight, BookOpen, Bot, CheckCircle2, CircleStop, Clock3, ExternalLink, Film, Headphones, Image as ImageIcon, LayoutDashboard, ListChecks, Play, RefreshCw, ShieldAlert, Sparkles, Timer, Wrench, XCircle } from "lucide-react";
import { t } from "@shared/i18n";
import { formatDateTime, formatElapsed, formatNumber, formatTime } from "@shared/format";
import { call } from "../lib/api";
import { focusComposer, setDraft } from "../lib/composer";
import { rememberAgentSession, setPendingAgentSession } from "../lib/agentBridge";
import { useNow } from "../lib/hooks";
import { navigate } from "../lib/router";
import { onEntity, pushToast, setState, useUi } from "../lib/store";
import { thumbUrl } from "../lib/ui";
import { Button, Pill, SectionTitle, Spinner } from "../components/ui";
import { Dialog } from "../components/Overlay";

export interface MissionStep {
  ts: number;
  kind: string;
  tool?: string | null;
  decision?: string | null;
  status: string;
  durationMs?: number | null;
  result?: string | null;
}

export interface MissionRun {
  id: string;
  sessionId: string;
  goal: string;
  status: string;
  source?: string;
  providerId?: string | null;
  model?: string | null;
  origin?: string | null;
  agentId?: string | null;
  agentName?: string | null;
  agentColor?: string | null;
  plan?: { steps?: string[]; current?: number; note?: string } | null;
  result?: string | null;
  error?: string | null;
  steps: number;
  tokens: number;
  createdAt: number;
  endedAt?: number | null;
  reasoningEffort?: string | null;
  sessionTitle?: string | null;
  project?: string;
  tags?: string;
  costUsd?: number;
  stepsPreview?: MissionStep[];
  auditCount?: number;
  lastActivityAt?: number | null;
  lastTool?: string | null;
  lastKind?: string | null;
  lastStatus?: string | null;
}

export interface MissionApproval {
  id: string;
  tool: string;
  arguments: Record<string, unknown>;
  taskId?: string;
  site?: string | null;
  createdAt: number;
  runId?: string;
  goal?: string | null;
  sessionId?: string;
  sessionTitle?: string | null;
  project?: string;
}

export interface MissionInboxItem {
  id: string;
  kind: "approval" | "result" | "alert" | "suggestion" | string;
  ts: number;
  approvalId?: string;
  tool?: string;
  arguments?: Record<string, unknown>;
  site?: string | null;
  runId?: string;
  sessionId?: string;
  goal?: string | null;
  sessionTitle?: string | null;
  project?: string;
  status?: string;
  result?: string | null;
  error?: string | null;
  steps?: number;
  tokens?: number;
  costUsd?: number;
  ideaId?: string;
  skillId?: string;
  version?: number;
  title?: string;
  body?: string;
  source?: string;
}

export interface MissionAsset {
  id: string;
  kind: string;
  prompt: string;
  width?: number;
  height?: number;
  durationMs?: number | null;
  createdAt?: number;
  favorite?: boolean;
}

export interface MissionSnapshot {
  now: number;
  metrics: {
    active: number;
    approvals: number;
    completedToday: number;
    failedToday: number;
    usage24h: { count?: number; totalTokens?: number; costUsd?: number };
    ideas: number;
  };
  activeRuns: MissionRun[];
  recentRuns: MissionRun[];
  approvals: MissionApproval[];
  inbox: MissionInboxItem[];
  recentAssets: MissionAsset[];
  browser?: { running?: boolean; paused?: boolean; url?: string | null; title?: string | null };
  computerEnabled?: boolean;
}

const TOOL_KEYS: Record<string, string> = {
  generate_image: "Générer une image",
  generate_video: "Générer une vidéo",
  edit_image: "Retoucher une image",
  library_search: "Rechercher dans la Bibliothèque",
  library_publish: "Publier un média",
  media_job_status: "Suivre une génération",
  browser_screenshot: "Capture de page",
  browser_click: "Cliquer dans la page",
  browser_type: "Saisir dans la page",
  browser_open: "Ouvrir une page",
  library_publish_meta: "Publier sur Meta",
  run_shell: "Exécuter une commande",
  run_python: "Exécuter du Python",
  write_file: "Écrire un fichier",
  web_search: "Recherche web",
  web_fetch: "Lire une page web",
};

function toolLabel(tool: string | null | undefined): string {
  if (!tool) return "";
  const k = TOOL_KEYS[tool];
  return k ? t(k) : tool;
}

function formatUsd(v: number | null | undefined): string {
  const n = Number(v || 0);
  return `$${n.toFixed(n > 0 && n < 0.01 ? 4 : 2)}`;
}

function statusLabel(status: string): string {
  switch (status) {
    case "running":
      return t("En cours");
    case "completed":
      return t("Terminée");
    case "failed":
      return t("Échouée");
    case "cancelled":
      return t("Annulée");
    case "queued":
      return t("En attente");
    default:
      return status;
  }
}

function statusTone(status: string): "ok" | "accent" | "attention" | "danger" | "neutral" {
  if (status === "completed") return "ok";
  if (status === "failed") return "danger";
  if (status === "cancelled") return "neutral";
  if (status === "queued") return "attention";
  return "accent";
}

function StepIcon({ status }: { status: string }) {
  if (status === "ok") return <CheckCircle2 className="size-3.5 shrink-0 text-ok" aria-hidden />;
  if (status === "denied" || status === "error") return <XCircle className="size-3.5 shrink-0 text-danger-ink" aria-hidden />;
  return <Clock3 className="size-3.5 shrink-0 text-attention-ink" aria-hidden />;
}

/** Formate les arguments d'une approbation en un aperçu lisible et borné. */
function argsPreview(args: unknown): string {
  if (!args || typeof args !== "object" || Object.keys(args as Record<string, unknown>).length === 0) return t("Aucun argument");
  try {
    const raw = JSON.stringify(args, null, 2);
    return raw.length > 700 ? `${raw.slice(0, 700)}…` : raw;
  } catch {
    return String(args);
  }
}

function Kpi({ icon, label, value, sub, tone = "neutral" }: { icon: React.ReactNode; label: string; value: string; sub?: string; tone?: "neutral" | "accent" | "attention" | "ok" }) {
  const toneClass = tone === "accent" ? "bg-accent-soft text-accent-ink" : tone === "attention" ? "bg-attention-soft text-attention-ink" : tone === "ok" ? "bg-ok-soft text-ok-ink" : "bg-ink/5 text-ink-2";
  return (
    <div className="glass-card flex items-center gap-3.5 rounded-lg p-4" data-testid={`mission-kpi-${label}`}>
      <span className={`flex size-11 shrink-0 items-center justify-center rounded-[14px] ${toneClass}`}>{icon}</span>
      <div className="min-w-0">
        <div className="truncate text-xs font-medium uppercase tracking-wide text-ink-3">{label}</div>
        <div className="mt-0.5 text-2xl font-semibold leading-none tracking-tight text-ink">{value}</div>
        {sub && <div className="mt-1 truncate text-xs text-ink-2">{sub}</div>}
      </div>
    </div>
  );
}

export function Mission() {
  const [snap, setSnap] = useState<MissionSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [audioOpen, setAudioOpen] = useState(false);
  const [audioBusy, setAudioBusy] = useState(false);
  const [audioError, setAudioError] = useState<string | null>(null);
  const [audioResult, setAudioResult] = useState<{ title: string; script: string; path: string; audioBase64: string; mime: string; durationMs?: number; engine?: string; usedModel?: boolean } | null>(null);
  const liveApproval = useUi((s) => s.approval);
  const now = useNow(1000);
  const alive = useRef(true);

  const load = useCallback(async (silent = false) => {
    if (!silent) setRefreshing(true);
    try {
      const data = await call<MissionSnapshot>("agent.mission", {}, { quiet: silent });
      if (!alive.current) return;
      setSnap(data);
      setError(null);
    } catch (e) {
      if (!alive.current) return;
      if (!silent) setError((e as Error).message);
    } finally {
      if (!alive.current) return;
      setLoading(false);
      if (!silent) setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    alive.current = true;
    void load(false);
    return () => {
      alive.current = false;
    };
  }, [load]);

  // Rafraîchissement événementiel (runs, outils, plans, médias) avec un léger debounce.
  useEffect(() => {
    const interesting = new Set(["agent.run", "agent.message", "agent.tool", "agent.tool_result", "agent.plan", "agent.status", "agent.security", "goal.task", "skill", "job", "asset"]);
    let timer: ReturnType<typeof setTimeout> | null = null;
    const off = onEntity((type) => {
      if (!interesting.has(type)) return;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => void load(true), 280);
    });
    return () => {
      off();
      if (timer) clearTimeout(timer);
    };
  }, [load]);

  // Les approbations arrivent par le bus d'événements global (store.approval).
  useEffect(() => {
    void load(true);
  }, [liveApproval?.id, load]);

  // Filet de sécurité : le temps écoulé et les runs repris dans un autre onglet restent à jour.
  useEffect(() => {
    const timer = setInterval(() => void load(true), 10_000);
    return () => clearInterval(timer);
  }, [load]);

  const active = snap?.activeRuns ?? [];
  const recent = snap?.recentRuns ?? [];
  const inbox = snap?.inbox ?? [];
  const approvals = snap?.approvals ?? [];
  const usage = snap?.metrics.usage24h ?? {};

  const quickActions = useMemo(
    () => [
      { title: t("Créer une campagne visuelle"), prompt: t("Crée un visuel de campagne pour ma marque : packshot produit sur fond clair, lumière dorée. Inspecte le rendu, retouche-le au format Instagram, prépare une légende et un post Facebook, puis demande mon accord avant de publier."), audio: false },
      { title: t("Analyser mes performances Meta Ads"), prompt: t("Analyse mes performances Meta Ads des 7 derniers jours et propose un plan d'action concret pour la semaine prochaine."), audio: false },
      { title: t("Trier ma Bibliothèque"), prompt: t("Recherche mes médias récents dans la Bibliothèque et propose les trois meilleurs candidats pour une publication Instagram, avec un format adapté pour chacun."), audio: false },
      { title: t("Brief du matin"), prompt: t("Fais le point sur mes objectifs actifs, mes rappels et mes derniers e-mails non lus, puis propose la prochaine action utile."), audio: false },
      { title: t("Briefing audio"), prompt: "", audio: true },
    ],
    [],
  );

  const openSession = (sessionId: string | null | undefined) => {
    if (!sessionId) return;
    rememberAgentSession(sessionId);
    navigate("/agent");
  };

  const startMission = (prompt = "") => {
    rememberAgentSession(null);
    setPendingAgentSession(null);
    setDraft({ kind: "agent", prompt, autoMode: false, mode: "text", references: [], chatFiles: [], conversation: null, character: "", style: "", negative: "", characterId: "", socialPreset: "" });
    navigate("/agent");
    focusComposer();
  };

  const cancelRun = async (runId: string) => {
    setBusy(`cancel:${runId}`);
    try {
      await call("agent.cancel", { runId }, { quiet: true });
      pushToast({ tone: "info", title: t("Arrêt demandé") }, 2500);
      await load(true);
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 5000);
    } finally {
      setBusy(null);
    }
  };

  const resolveApproval = async (approvalId: string, allow: boolean, scope?: "once" | "task" | "site" | "always") => {
    const key = `${approvalId}:${scope ?? "deny"}`;
    setBusy(key);
    try {
      const payload = allow ? { id: approvalId, allow: true, scope: scope ?? "once" } : { id: approvalId, allow: false };
      await call("computer.resolveApproval", payload, { quiet: true });
      pushToast({ tone: allow ? "ok" : "info", title: allow ? t("Action autorisée") : t("Action refusée") }, 2500);
      setSnap((prev) =>
        prev
          ? {
              ...prev,
              approvals: prev.approvals.filter((a) => a.id !== approvalId),
              inbox: prev.inbox.filter((i) => !(i.kind === "approval" && i.approvalId === approvalId)),
              metrics: { ...prev.metrics, approvals: Math.max(0, prev.metrics.approvals - 1) },
            }
          : prev,
      );
      await load(true);
    } catch (e) {
      pushToast({ tone: "danger", title: (e as Error).message }, 6000);
    } finally {
      setBusy(null);
    }
  };

  const openAsset = (asset: MissionAsset) => {
    const ids = (snap?.recentAssets ?? []).map((a) => a.id);
    setState({ lightbox: { assetId: asset.id, ids } });
    navigate("/library");
  };

  const generateBriefing = async () => {
    setAudioBusy(true);
    setAudioError(null);
    try {
      const r = await call<{ title: string; script: string; path: string; audioBase64: string; mime: string; durationMs?: number; engine?: string; usedModel?: boolean }>("audio.briefing", { topic: "" });
      setAudioResult(r);
    } catch (e) {
      setAudioError((e as Error).message);
    } finally {
      setAudioBusy(false);
    }
  };

  const openBriefing = () => {
    setAudioOpen(true);
    setAudioResult(null);
    setAudioError(null);
    void generateBriefing();
  };

  const browserRunning = snap?.browser?.running === true;

  return (
    <div className="scroll-area h-full overflow-y-auto px-8 pb-10 pt-6" data-testid="mission-screen">
      <SectionTitle
        help={false}
        sub={t("Vos agents, tâches en cours, approbations et résultats en un coup d'œil.")}
        actions={
          <>
            {browserRunning && (
              <Pill tone={snap?.browser?.paused ? "attention" : "ok"} icon={<ExternalLink className="size-3" aria-hidden />}>
                {snap?.browser?.paused ? t("Navigateur en pause") : t("Navigateur piloté actif")}
              </Pill>
            )}
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} loading={refreshing} onClick={() => void load(false)}>
              {t("Actualiser")}
            </Button>
            <Button size="sm" variant="primary" icon={<Sparkles className="size-4" />} onClick={() => startMission()}>
              {t("Nouvelle mission")}
            </Button>
          </>
        }
      >
        {t("Mission Control")}
      </SectionTitle>

      {loading && !snap ? (
        <div className="flex justify-center py-16"><Spinner label={t("Chargement…")} /></div>
      ) : !snap ? (
        <div className="glass-card mt-5 rounded-lg p-6 text-sm text-ink-2">
          <p>{error ?? t("Impossible de charger Mission Control pour l'instant.")}</p>
          <Button className="mt-3" size="sm" onClick={() => void load(false)}>{t("Réessayer")}</Button>
        </div>
      ) : (
        <>
          {error && (
            <div className="mt-4 rounded-[12px] border border-danger/30 bg-danger/10 px-3 py-2 text-sm text-danger-ink" role="alert">{error}</div>
          )}

          <div className="mt-5 grid grid-cols-2 gap-3 xl:grid-cols-4">
            <Kpi icon={<Activity className="size-5" aria-hidden />} label={t("Missions actives")} value={String(snap.metrics.active)} sub={t("en cours d'exécution")} tone={snap.metrics.active > 0 ? "accent" : "neutral"} />
            <Kpi icon={<ShieldAlert className="size-5" aria-hidden />} label={t("Approbations")} value={String(snap.metrics.approvals)} sub={snap.metrics.approvals > 0 ? t("en attente de votre décision") : t("rien à valider")} tone={snap.metrics.approvals > 0 ? "attention" : "neutral"} />
            <Kpi icon={<CheckCircle2 className="size-5" aria-hidden />} label={t("Terminées aujourd'hui")} value={String(snap.metrics.completedToday)} sub={snap.metrics.failedToday > 0 ? t("{count} échec(s) aujourd'hui", { count: snap.metrics.failedToday }) : t("Aucun échec aujourd'hui")} tone={snap.metrics.completedToday > 0 ? "ok" : "neutral"} />
            <Kpi icon={<Timer className="size-5" aria-hidden />} label={t("Usage 24 h")} value={String(usage.count ?? 0)} sub={`${formatNumber(Number(usage.totalTokens ?? 0))} ${t("tokens")} · ${formatUsd(usage.costUsd)}`} />
          </div>

          <div className="mt-4 grid grid-cols-1 items-start gap-4 lg:grid-cols-[minmax(0,1.55fr)_minmax(360px,1fr)]">
            {/* Colonne principale : activité en direct + historique */}
            <div className="flex min-w-0 flex-col gap-4">
              <section aria-label={t("Activité en direct")}>
                <div className="mb-2 flex items-center justify-between gap-2">
                  <h2 className="flex items-center gap-2 text-md font-semibold text-ink">
                    <Activity className="size-4 text-accent-ink" aria-hidden />{t("Activité en direct")}
                  </h2>
                  <span className="font-mono text-xs text-ink-3">{active.length} {t("en cours")}</span>
                </div>
                {active.length === 0 ? (
                  <div className="glass-card flex flex-col items-center rounded-lg px-6 py-8 text-center">
                    <span className="premium-icon-tile size-11"><Bot className="size-5" aria-hidden /></span>
                    <h3 className="mt-3 text-base font-semibold text-ink">{t("Aucune mission en cours")}</h3>
                    <p className="mt-1 max-w-md text-sm text-ink-2">{t("Lancez une mission depuis le Studio Agent ou utilisez une suggestion de l'Inbox : elle apparaîtra ici avec son plan, ses outils et sa progression.")}</p>
                    <Button className="mt-4" size="sm" icon={<Sparkles className="size-4" />} onClick={() => startMission()}>{t("Ouvrir l'Agent")}</Button>
                  </div>
                ) : (
                  <div className="flex flex-col gap-3">
                    {active.map((run) => {
                      const planSteps = run.plan?.steps ?? [];
                      const current = run.plan?.current ?? 0;
                      const elapsed = now - (run.createdAt || now);
                      const preview = run.stepsPreview ?? [];
                      return (
                        <article key={run.id} className="glass-card rounded-lg p-4" data-testid={`mission-run-${run.id}`}>
                          <div className="flex flex-wrap items-start justify-between gap-2">
                            <div className="min-w-0 flex-1">
                              <div className="flex flex-wrap items-center gap-2">
                                <Pill tone={statusTone(run.status)}>{statusLabel(run.status)}</Pill>
                                <h3 className="min-w-0 truncate text-base font-semibold text-ink">{run.sessionTitle || t("Mission")}</h3>
                                {run.project && <Pill tone="neutral">{run.project}</Pill>}
                              </div>
                              <p className="mt-1.5 line-clamp-2 text-sm text-ink-2" title={run.goal}>{run.goal}</p>
                              <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-ink-3">
                                <span className="inline-flex items-center gap-1"><Clock3 className="size-3.5" aria-hidden />{formatElapsed(elapsed)}</span>
                                <span className="inline-flex items-center gap-1"><ListChecks className="size-3.5" aria-hidden />{run.steps} {t("étape(s)")}</span>
                                <span className="font-mono">{formatNumber(run.tokens || 0)} {t("tokens")}</span>
                                <span className="font-mono">{formatUsd(run.costUsd)}</span>
                                {run.model && <span className="truncate font-mono text-[11px]">{run.model}</span>}
                                {run.agentName && (
                                  <span className="inline-flex items-center gap-1.5 rounded-full bg-ink/5 px-2 py-0.5 text-[11px] font-medium text-ink-2">
                                    <span className="size-2 rounded-full" style={{ backgroundColor: run.agentColor || "#7c6cff" }} aria-hidden />
                                    {run.agentName}
                                  </span>
                                )}
                              </div>
                            </div>
                            <div className="flex shrink-0 items-center gap-1.5">
                              <Button size="sm" variant="secondary" icon={<ExternalLink className="size-4" />} onClick={() => openSession(run.sessionId)}>{t("Ouvrir")}</Button>
                              <Button size="sm" variant="ghost" icon={<CircleStop className="size-4" />} loading={busy === `cancel:${run.id}`} onClick={() => void cancelRun(run.id)}>{t("Arrêter")}</Button>
                            </div>
                          </div>

                          {planSteps.length > 0 && (
                            <div className="mt-3 rounded-[12px] border border-line/70 bg-ink/[0.025] px-3 py-2.5">
                              <div className="flex items-center gap-1.5 text-xs font-medium text-ink-2"><ListChecks className="size-3.5 text-accent-ink" aria-hidden />{t("Plan")}</div>
                              <ol className="mt-2 flex flex-col gap-1.5">
                                {planSteps.map((step, i) => {
                                  const done = i < current;
                                  const isCurrent = i === current;
                                  return (
                                    <li key={i} className={`flex items-start gap-2 text-sm ${done ? "text-ink-3 line-through" : isCurrent ? "font-medium text-ink" : "text-ink-2"}`}>
                                      <span className={`mt-0.5 inline-flex size-4 shrink-0 items-center justify-center rounded-full border text-[10px] ${done ? "border-ok bg-ok text-white" : isCurrent ? "border-accent text-accent-ink" : "border-line-strong"}`}>{done ? "✓" : i + 1}</span>
                                      <span>{step}</span>
                                    </li>
                                  );
                                })}
                              </ol>
                            </div>
                          )}

                          {preview.length > 0 && (
                            <div className="mt-3">
                              <div className="text-[11px] font-medium uppercase tracking-wide text-ink-3">{t("Derniers appels d'outils")}</div>
                              <ul className="mt-1.5 flex flex-col gap-1">
                                {preview.slice(-3).map((s, i) => (
                                  <li key={`${s.ts}-${i}`} className="flex items-center gap-2 text-xs text-ink-2">
                                    <StepIcon status={s.status} />
                                    <span className="font-mono text-ink">{s.tool || s.kind}</span>
                                    {s.durationMs != null && <span className="font-mono text-ink-3">{s.durationMs} ms</span>}
                                    <span className="ml-auto font-mono text-[10px] text-ink-3">{formatTime(s.ts)}</span>
                                  </li>
                                ))}
                              </ul>
                            </div>
                          )}
                        </article>
                      );
                    })}
                  </div>
                )}
              </section>

              <section aria-label={t("Historique récent")}>
                <div className="mb-2 flex items-center justify-between gap-2">
                  <h2 className="flex items-center gap-2 text-md font-semibold text-ink">
                    <ListChecks className="size-4 text-accent-ink" aria-hidden />{t("Historique récent")}
                  </h2>
                  <span className="font-mono text-xs text-ink-3">{recent.length}</span>
                </div>
                {recent.length === 0 ? (
                  <div className="glass-card rounded-lg px-5 py-6 text-center text-sm text-ink-2">{t("Aucune exécution récente.")}</div>
                ) : (
                  <div className="glass-card overflow-hidden rounded-lg">
                    <ul className="divide-y divide-line/60">
                      {recent.slice(0, 6).map((run) => (
                        <li key={run.id} className="flex flex-wrap items-center gap-3 px-4 py-3">
                          <Pill tone={statusTone(run.status)}>{statusLabel(run.status)}</Pill>
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-sm font-medium text-ink" title={run.goal}>{run.goal}</div>
                            <div className="mt-0.5 flex flex-wrap items-center gap-x-2.5 gap-y-0.5 text-xs text-ink-3">
                              <span>{formatDateTime(run.endedAt ?? run.createdAt)}</span>
                              {run.sessionTitle && <span>· {run.sessionTitle}</span>}
                              <span>· {run.steps} {t("étape(s)")}</span>
                              <span className="font-mono">· {formatNumber(run.tokens || 0)} {t("tokens")}</span>
                              {run.model && <span className="truncate font-mono text-[11px]">· {run.model}</span>}
                            </div>
                          </div>
                          <Button size="sm" variant="ghost" icon={<ArrowRight className="size-4" />} onClick={() => openSession(run.sessionId)}>{t("Ouvrir")}</Button>
                        </li>
                      ))}
                    </ul>
                  </div>
                )}
              </section>
            </div>

            {/* Colonne latérale : Inbox actionnable, lancement rapide, médias récents */}
            <div className="flex min-w-0 flex-col gap-4">
              <section aria-label={t("Inbox")} data-testid="mission-inbox">
                <div className="mb-2 flex items-center justify-between gap-2">
                  <h2 className="flex items-center gap-2 text-md font-semibold text-ink">
                    <LayoutDashboard className="size-4 text-accent-ink" aria-hidden />{t("Inbox")}
                  </h2>
                  {snap.metrics.approvals > 0 && <Pill tone="attention">{t("{count} à valider", { count: snap.metrics.approvals })}</Pill>}
                </div>
                {inbox.length === 0 ? (
                  <div className="glass-card rounded-lg px-5 py-6 text-center">
                    <CheckCircle2 className="mx-auto size-6 text-ok" aria-hidden />
                    <div className="mt-2 text-sm font-medium text-ink">{t("Inbox vide")}</div>
                    <p className="mt-1 text-xs text-ink-2">{t("Les approbations, résultats et suggestions apparaîtront ici.")}</p>
                  </div>
                ) : (
                  <div className="flex flex-col gap-2.5">
                    {inbox.map((item) => {
                      if (item.kind === "approval" && item.approvalId) {
                        const id = item.approvalId;
                        const pending = approvals.find((a) => a.id === id);
                        const site = pending?.site ?? item.site;
                        const runId = pending?.runId ?? item.runId;
                        return (
                          <article key={item.id} className="rounded-[16px] border border-attention/35 bg-attention/[0.055] p-3.5" data-testid={`mission-approval-${id}`}>
                            <div className="flex items-start gap-2.5">
                              <span className="flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-attention-soft text-attention-ink"><ShieldAlert className="size-4" aria-hidden /></span>
                              <div className="min-w-0 flex-1">
                                <div className="text-sm font-semibold text-ink">{t("Approbation requise")}</div>
                                <div className="mt-0.5 text-sm text-ink-2">
                                  <span className="font-medium text-ink">{toolLabel(item.tool)}</span>
                                  <code className="ml-1.5 rounded bg-ink/6 px-1.5 py-0.5 font-mono text-[11px] text-ink-2">{item.tool}</code>
                                </div>
                                {site && <div className="mt-0.5 text-xs text-ink-3">{t("Site")} : <span className="font-mono">{site}</span></div>}
                                {(item.goal || item.sessionTitle) && (
                                  <div className="mt-1 truncate text-xs text-ink-2" title={item.goal ?? item.sessionTitle ?? ""}>{item.sessionTitle ? `${item.sessionTitle} — ` : ""}{item.goal}</div>
                                )}
                              </div>
                              <span className="shrink-0 font-mono text-[10px] text-ink-3">{formatTime(Number(item.ts))}</span>
                            </div>
                            <pre className="mt-2.5 max-h-40 overflow-auto whitespace-pre-wrap break-words rounded-[10px] bg-ink/[0.05] p-2.5 font-mono text-[11px] leading-relaxed text-ink-2">{argsPreview(item.arguments)}</pre>
                            <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
                              <Button size="sm" variant="primary" loading={busy === `${id}:once`} disabled={!!busy} onClick={() => void resolveApproval(id, true, "once")}>{t("Une fois")}</Button>
                              {runId && (
                                <Button size="sm" variant="secondary" loading={busy === `${id}:task`} disabled={!!busy} onClick={() => void resolveApproval(id, true, "task")}>{t("Pour cette tâche")}</Button>
                              )}
                              {site && (
                                <Button size="sm" variant="secondary" loading={busy === `${id}:site`} disabled={!!busy} onClick={() => void resolveApproval(id, true, "site")}>{t("Pour ce site")}</Button>
                              )}
                              <Button size="sm" variant="ghost" loading={busy === `${id}:always`} disabled={!!busy} onClick={() => void resolveApproval(id, true, "always")}>{t("Toujours autoriser")}</Button>
                              <Button size="sm" variant="ghost" loading={busy === `${id}:deny`} disabled={!!busy} onClick={() => void resolveApproval(id, false)}>{t("Refuser")}</Button>
                              {item.sessionId && (
                                <Button size="sm" variant="ghost" icon={<ExternalLink className="size-3.5" />} onClick={() => openSession(item.sessionId)} className="ml-auto">{t("Voir")}</Button>
                              )}
                            </div>
                          </article>
                        );
                      }
                      if (item.kind === "skill") {
                        return (
                          <article key={item.id} className="glass-card rounded-[16px] p-3.5" data-testid={`mission-skill-${item.skillId ?? ""}`}>
                            <div className="flex items-start gap-2.5">
                              <span className="flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-accent-soft text-accent-ink"><BookOpen className="size-4" aria-hidden /></span>
                              <div className="min-w-0 flex-1">
                                <div className="flex items-center gap-2">
                                  <span className="text-[11px] font-medium uppercase tracking-wide text-ink-3">{t("Compétence apprise")}</span>
                                  <span className="ml-auto font-mono text-[10px] text-ink-3">{formatTime(Number(item.ts))}</span>
                                </div>
                                <h3 className="mt-0.5 text-sm font-semibold text-ink">{item.title}</h3>
                                {item.body && <p className="mt-1 line-clamp-3 text-xs leading-relaxed text-ink-2">{item.body}</p>}
                                <div className="mt-2 flex flex-wrap items-center gap-1.5">
                                  <Button size="sm" variant="secondary" icon={<BookOpen className="size-3.5" />} onClick={() => navigate("/connectors/tools")}>{t("Voir les compétences")}</Button>
                                  <span className="ml-auto font-mono text-[10px] text-ink-3">{t("v{version}", { version: item.version ?? 1 })} · {item.source === "auto" ? t("Auto") : t("Apprise")}</span>
                                </div>
                              </div>
                            </div>
                          </article>
                        );
                      }
                      if (item.kind === "suggestion") {
                        return (
                          <article key={item.id} className="glass-card rounded-[16px] p-3.5" data-testid={`mission-suggestion-${item.ideaId ?? ""}`}>
                            <div className="flex items-start gap-2.5">
                              <span className="flex size-9 shrink-0 items-center justify-center rounded-[11px] bg-accent-soft text-accent-ink"><Sparkles className="size-4" aria-hidden /></span>
                              <div className="min-w-0 flex-1">
                                <div className="flex items-center gap-2">
                                  <span className="text-[11px] font-medium uppercase tracking-wide text-ink-3">{t("Suggestion")}</span>
                                  <span className="ml-auto font-mono text-[10px] text-ink-3">{formatTime(Number(item.ts))}</span>
                                </div>
                                <h3 className="mt-0.5 text-sm font-semibold text-ink">{item.title}</h3>
                                {item.body && <p className="mt-1 line-clamp-3 text-xs leading-relaxed text-ink-2">{item.body}</p>}
                                <div className="mt-2">
                                  <Button size="sm" variant="secondary" icon={<Bot className="size-3.5" />} onClick={() => startMission(`${item.title ?? ""}\n\n${item.body ?? ""}`.trim())}>{t("Confier à l'agent")}</Button>
                                </div>
                              </div>
                            </div>
                          </article>
                        );
                      }
                      const failed = item.kind === "alert" || item.status === "failed" || item.status === "cancelled";
                      return (
                        <article key={item.id} className="glass-card rounded-[16px] p-3.5" data-testid={`mission-inbox-${item.id}`}>
                          <div className="flex items-start gap-2.5">
                            <span className={`flex size-9 shrink-0 items-center justify-center rounded-[11px] ${failed ? "bg-danger/10 text-danger-ink" : "bg-ok-soft text-ok-ink"}`}>
                              {failed ? <XCircle className="size-4" aria-hidden /> : <CheckCircle2 className="size-4" aria-hidden />}
                            </span>
                            <div className="min-w-0 flex-1">
                              <div className="flex items-center gap-2">
                                <span className="text-[11px] font-medium uppercase tracking-wide text-ink-3">{failed ? t("Échec") : t("Résultat")}</span>
                                <span className="ml-auto font-mono text-[10px] text-ink-3">{formatTime(Number(item.ts))}</span>
                              </div>
                              <h3 className="mt-0.5 line-clamp-2 text-sm font-semibold text-ink" title={item.goal ?? ""}>{item.goal || item.sessionTitle || t("Exécution terminée")}</h3>
                              {item.sessionTitle && item.goal && <div className="mt-0.5 truncate text-xs text-ink-3">{item.sessionTitle}</div>}
                              {(item.error || item.result) && (
                                <p className={`mt-1 whitespace-pre-wrap break-words text-xs leading-relaxed ${failed ? "text-danger-ink" : "text-ink-2"}`}>
                                  {String(item.error || item.result).slice(0, 240)}{String(item.error || item.result).length > 240 ? "…" : ""}
                                </p>
                              )}
                              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                                {item.sessionId && (
                                  <Button size="sm" variant="secondary" icon={<ArrowRight className="size-3.5" />} onClick={() => openSession(item.sessionId)}>{t("Voir le résultat")}</Button>
                                )}
                                <span className="ml-auto font-mono text-[10px] text-ink-3">{item.steps ?? 0} {t("étape(s)")} · {formatNumber(Number(item.tokens ?? 0))} {t("tokens")}</span>
                              </div>
                            </div>
                          </div>
                        </article>
                      );
                    })}
                  </div>
                )}
              </section>

              <section className="glass-card rounded-lg p-4" aria-label={t("Lancer une mission")}>
                <h2 className="flex items-center gap-2 text-sm font-semibold text-ink"><Play className="size-4 text-accent-ink" aria-hidden />{t("Lancer une mission")}</h2>
                <div className="mt-2.5 grid grid-cols-1 gap-1.5">
                  {quickActions.map((q) => (
                    <button
                      key={q.title}
                      type="button"
                      onClick={() => (q.audio ? openBriefing() : startMission(q.prompt))}
                      className="group flex items-center gap-2 rounded-[11px] border border-line/70 bg-ink/[0.025] px-3 py-2 text-left text-xs font-medium text-ink-2 transition-colors hover:border-accent/40 hover:bg-accent/[0.06] hover:text-ink"
                    >
                      <Wrench className="size-3.5 shrink-0 text-ink-3 transition-colors group-hover:text-accent-ink" aria-hidden />
                      <span className="min-w-0 flex-1 truncate">{q.title}</span>
                      <ArrowRight className="size-3.5 shrink-0 text-ink-3 transition-transform group-hover:translate-x-0.5" aria-hidden />
                    </button>
                  ))}
                </div>
                <p className="mt-2 text-[11px] leading-relaxed text-ink-3">{t("La mission s'ouvre préremplie dans le Studio Agent : vous gardez la main avant l'envoi.")}</p>
              </section>

              <section className="glass-card rounded-lg p-4" aria-label={t("Derniers médias")}>
                <div className="flex items-center justify-between gap-2">
                  <h2 className="flex items-center gap-2 text-sm font-semibold text-ink"><ImageIcon className="size-4 text-accent-ink" aria-hidden />{t("Derniers médias")}</h2>
                  <Button size="sm" variant="ghost" icon={<ArrowRight className="size-3.5" />} onClick={() => navigate("/library")}>{t("Bibliothèque")}</Button>
                </div>
                {(snap.recentAssets ?? []).length === 0 ? (
                  <p className="mt-2 text-xs text-ink-3">{t("Aucun média dans la Bibliothèque.")}</p>
                ) : (
                  <div className="mt-2.5 grid grid-cols-4 gap-2">
                    {(snap.recentAssets ?? []).slice(0, 8).map((a) => (
                      <button
                        key={a.id}
                        type="button"
                        onClick={() => openAsset(a)}
                        className="group relative aspect-square overflow-hidden rounded-[12px] bg-canvas-deep ring-1 ring-line transition-shadow hover:ring-accent/50 focus-visible:ring-2 focus-visible:ring-accent"
                        aria-label={`${a.kind === "video" ? t("Vidéo") : t("Image")} : ${a.prompt}`}
                        title={a.prompt}
                      >
                        <img src={thumbUrl(a.id)} alt="" loading="lazy" decoding="async" className="size-full object-cover transition-transform duration-300 group-hover:scale-[1.04]" />
                        {a.kind === "video" && (
                          <span className="pointer-events-none absolute bottom-1.5 left-1.5 flex items-center gap-1 rounded-md bg-ink/70 px-1.5 py-0.5 text-[10px] text-on-ink">
                            <Film className="size-3" aria-hidden />{a.durationMs ? formatElapsed(a.durationMs).replace(" s", "s") : ""}
                          </span>
                        )}
                        <span className="pointer-events-none absolute inset-x-0 bottom-0 hidden bg-gradient-to-t from-black/75 to-transparent p-1.5 text-left text-[10px] leading-tight text-white group-hover:block">
                          <span className="line-clamp-2">{a.prompt}</span>
                        </span>
                      </button>
                    ))}
                  </div>
                )}
              </section>
            </div>
          </div>
        </>
      )}
      <Dialog
        open={audioOpen}
        onClose={() => { if (!audioBusy) setAudioOpen(false); }}
        dismissable={!audioBusy}
        title={t("Briefing audio")}
        width={620}
        footer={
          <>
            <Button variant="ghost" onClick={() => setAudioOpen(false)} disabled={audioBusy}>{t("Fermer")}</Button>
            <Button variant="secondary" icon={<RefreshCw className="size-4" />} loading={audioBusy} onClick={() => void generateBriefing()}>{t("Régénérer")}</Button>
          </>
        }
      >
        <div className="flex flex-col gap-3" data-testid="audio-briefing-dialog">
          <p className="text-sm text-ink-2">{t("Wroom résume vos objectifs actifs, vos dernières activités et vos suggestions, puis synthétise un briefing parlé avec la voix locale (Piper ou espeak-ng).")}</p>
          {audioBusy && (
            <div className="flex items-center gap-2 rounded-[12px] border border-line/70 bg-ink/[0.02] px-3 py-3 text-sm text-ink-2" role="status">
              <Spinner className="size-4" label={t("Génération du briefing audio…")} />
              {t("Génération du briefing audio…")}
            </div>
          )}
          {audioError && <p className="rounded-[10px] bg-danger/10 px-3 py-2 text-sm text-danger-ink" role="alert">{audioError}</p>}
          {audioResult && (
            <>
              <div className="rounded-[12px] border border-line/70 bg-ink/[0.02] p-3">
                <div className="flex flex-wrap items-center gap-2">
                  <Headphones className="size-4 text-accent-ink" aria-hidden />
                  <h3 className="text-sm font-semibold text-ink">{audioResult.title}</h3>
                  {audioResult.engine && <Pill tone="neutral">{audioResult.engine}</Pill>}
                  {audioResult.durationMs ? <span className="font-mono text-[11px] text-ink-3">{formatElapsed(audioResult.durationMs)}</span> : null}
                </div>
                <audio controls autoPlay src={`data:${audioResult.mime || "audio/wav"};base64,${audioResult.audioBase64}`} className="mt-3 w-full" aria-label={t("Lecture du briefing audio")} />
                <p className="mt-2 break-all font-mono text-[10px] text-ink-3">{audioResult.path}</p>
              </div>
              <div>
                <div className="text-sm font-medium text-ink">{t("Transcription du briefing")}</div>
                <p className="scroll-area mt-1.5 max-h-56 overflow-y-auto whitespace-pre-wrap rounded-[12px] bg-ink/5 p-3 text-sm leading-relaxed text-ink-2">{audioResult.script}</p>
              </div>
            </>
          )}
        </div>
      </Dialog>
    </div>
  );
}
