import { useCallback, useEffect, useState } from "react";
import {
  Bot,
  CheckCircle2,
  Circle,
  Clock3,
  ListChecks,
  Pause,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Sparkles,
  Target,
  Trash2,
  Users,
  XCircle,
} from "lucide-react";
import type { AgentProfile, Goal, GoalTask, SentinelCapability } from "@shared/agent";
import { formatDateTime } from "@shared/format";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { rememberAgentSession } from "../lib/agentBridge";
import { navigate } from "../lib/router";
import { onEntity, pushToast, useUi } from "../lib/store";
import { Confirm, Dialog } from "../components/Overlay";
import { ProgressBar } from "../components/EmployeeBits";
import { Button, Field, IconButton, Pill, SectionTitle, Segmented, Spinner, Switch, TextInput } from "../components/ui";

const STATUS_TONE: Record<string, "ok" | "neutral" | "attention"> = { active: "ok", paused: "attention", done: "neutral", archived: "neutral" };
const STATUS_LABEL: Record<string, string> = { active: "Actif", paused: "En pause", done: "Terminé", archived: "Archivé" };
const TASK_STATUS_TONE: Record<string, "ok" | "neutral" | "attention" | "danger" | "accent"> = {
  todo: "neutral",
  running: "accent",
  done: "ok",
  failed: "danger",
  cancelled: "neutral",
};
const TASK_STATUS_LABEL: Record<string, string> = {
  todo: "À faire",
  running: "En cours",
  done: "Terminée",
  failed: "Échouée",
  cancelled: "Annulée",
};
const RISK_LABEL: Record<string, string> = { read: "Lecture", write: "Écriture", system: "Système", external: "Externe" };
const RISK_TONE: Record<string, "neutral" | "attention" | "danger"> = { read: "neutral", write: "attention", system: "danger", external: "attention" };
const RISK_HINT: Record<string, string> = {
  read: "Lecture seule : peu risqué.",
  write: "Écriture locale ou génération : des fichiers ou des crédits peuvent être modifiés.",
  system: "Exécution système (shell, Python, Computer Use) : capacité sensible.",
  external: "Action externe (publication, e-mail, web) : capacité sensible.",
  "*": "Tous les outils : les achats et paiements demandent toujours votre accord.",
};
const DEFAULT_TOOLS = [
  "*",
  "library_publish",
  "generate_image",
  "generate_video",
  "browser_open",
  "browser_click",
  "browser_type",
  "email_send",
  "run_shell",
  "run_python",
  "write_file",
  "web_fetch",
];

const PROFILE_TEMPLATES: { label: string; role: string; instructions: string; tools: string[]; maxSteps: number; color: string }[] = [
  {
    label: "Chercheur",
    role: "Recherche & synthèse",
    instructions: "Tu es un chercheur méthodique. Croise les sources, cite les URLs et distingue faits vérifiés et hypothèses. Rends une synthèse concise avec les points clés et les incertitudes.",
    tools: ["web_search", "web_fetch", "browser_open", "browser_read", "browser_snapshot", "read_file", "local_search", "memory_search", "update_plan"],
    maxSteps: 16,
    color: "#3b82f6",
  },
  {
    label: "Rédacteur",
    role: "Rédaction & contenus",
    instructions: "Tu es un rédacteur clair et précis. Structure tes textes, adapte le ton au public et relis avant de rendre. Appuie-toi sur les documents et médias fournis.",
    tools: ["read_file", "write_file", "create_document", "web_search", "memory_search", "update_plan"],
    maxSteps: 12,
    color: "#8b5cf6",
  },
  {
    label: "Créatif",
    role: "Direction artistique & médias",
    instructions: "Tu es directeur artistique. Recherche les médias existants, génère ou retouche les visuels, inspecte les images jointes et prépare les formats sociaux. Demande l'accord avant toute publication.",
    tools: ["library_search", "generate_image", "generate_video", "edit_image", "media_job_status", "library_publish", "read_file", "update_plan"],
    maxSteps: 16,
    color: "#e2557b",
  },
  {
    label: "Analyste",
    role: "Analyse & chiffres",
    instructions: "Tu es analyste. Appuie chaque conclusion sur des données, calcule ce qui peut l'être, présente les résultats en tableaux ou listes claires et signale les limites.",
    tools: ["read_file", "write_file", "run_python", "web_search", "meta_ads_insights", "meta_ads_campaigns", "memory_search", "update_plan"],
    maxSteps: 12,
    color: "#2bb673",
  },
  {
    label: "Développeur",
    role: "Code & automatisation",
    instructions: "Tu es développeur. Lis le code existant, propose des changements minimaux et vérifiés, exécute les tests ou scripts dans la sandbox et rends un compte rendu précis.",
    tools: ["read_file", "list_files", "write_file", "run_shell", "run_python", "update_plan"],
    maxSteps: 20,
    color: "#e0a526",
  },
];

const PROFILE_COLORS = ["#7c6cff", "#3b82f6", "#2bb673", "#e0a526", "#e2557b", "#8b5cf6"];

function riskForTool(tool: string): string {
  if (tool === "*") return "*";
  if (["web_fetch", "web_search", "read_file", "list_files", "memory_search", "local_search", "places_search", "browser_read", "browser_snapshot", "browser_screenshot", "browser_tabs", "library_search", "media_job_status", "ocr_image", "voice_transcribe"].includes(tool)) return "read";
  if (["run_shell", "run_python", "skill_create", "computer_screenshot", "computer_click", "computer_type_text", "computer_press_key", "computer_cursor_move"].includes(tool) || tool.startsWith("computer_") || tool.startsWith("skill_")) return "system";
  if (["write_file", "delete_file", "create_document", "edit_image", "generate_image", "generate_video"].includes(tool) || tool.startsWith("browser_")) return "write";
  return "external";
}

interface FormState {
  id?: string;
  title: string;
  description: string;
  status: string;
  progress: number;
  milestones: string;
}

const EMPTY_FORM: FormState = { title: "", description: "", status: "active", progress: 0, milestones: "" };

function GoalDialog({ open, initial, onClose, onSaved }: { open: boolean; initial: FormState; onClose: () => void; onSaved: () => void }) {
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
    if (!form.title.trim()) {
      setError(t("Le titre est requis."));
      return;
    }
    setBusy(true);
    try {
      await call("goal.save", {
        id: form.id,
        title: form.title.trim(),
        description: form.description.trim(),
        status: form.status,
        progress: Number(form.progress) || 0,
        milestones: form.milestones.split("\n").map((s) => s.trim()).filter(Boolean),
      });
      pushToast({ tone: "ok", title: t("Objectif enregistré") }, 2500);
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
      title={form.id ? t("Modifier l'objectif") : t("Nouvel objectif")}
      width={540}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{t("Enregistrer")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Field label={t("Titre")} htmlFor="goal-title">
          <TextInput id="goal-title" value={form.title} onChange={(e) => setForm({ ...form, title: e.target.value })} placeholder={t("Ex. Apprendre le rust")} />
        </Field>
        <Field label={t("Description")} htmlFor="goal-desc">
          <textarea id="goal-desc" rows={3} value={form.description} onChange={(e) => setForm({ ...form, description: e.target.value })} placeholder={t("Contexte, résultat attendu, contraintes…")} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-base text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        <div className="grid grid-cols-2 gap-3">
          <Field label={t("Statut")} htmlFor="goal-status">
            <select id="goal-status" value={form.status} onChange={(e) => setForm({ ...form, status: e.target.value })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
              <option value="active">{t("Actif")}</option>
              <option value="paused">{t("En pause")}</option>
              <option value="done">{t("Terminé")}</option>
              <option value="archived">{t("Archivé")}</option>
            </select>
          </Field>
          <Field label={t("Progression (%)")} htmlFor="goal-progress">
            <TextInput id="goal-progress" type="number" min={0} max={100} value={form.progress} onChange={(e) => setForm({ ...form, progress: Number(e.target.value) })} />
          </Field>
        </div>
        <Field label={t("Jalons (un par ligne)")} htmlFor="goal-milestones" hint={t("Chaque ligne devient un jalon suivi par l'agent.")}>
          <textarea id="goal-milestones" rows={3} value={form.milestones} onChange={(e) => setForm({ ...form, milestones: e.target.value })} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-base text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

interface DraftTask {
  title: string;
  prompt: string;
  dependsOn: number[];
  agentId: string;
}

function PlanDialog({ open, goal, profiles, onClose, onSaved }: { open: boolean; goal: Goal | null; profiles: AgentProfile[]; onClose: () => void; onSaved: () => void }) {
  const [tasks, setTasks] = useState<DraftTask[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    const src = Array.isArray(goal?.tasks) ? goal.tasks : [];
    const index = new Map(src.map((task, i) => [task.id, i]));
    setTasks(src.map((task, i) => ({
      title: task.title,
      prompt: task.prompt || "",
      dependsOn: (task.dependsOn ?? []).map((id) => index.get(id)).filter((n): n is number => typeof n === "number" && n !== i),
      agentId: task.agentId || "",
    })));
    setError(null);
  }, [open, goal]);

  const addTask = () => setTasks((prev) => [...prev, { title: "", prompt: "", dependsOn: [], agentId: "" }]);
  const removeTask = (i: number) => setTasks((prev) => prev
    .filter((_, j) => j !== i)
    .map((task) => ({ ...task, dependsOn: task.dependsOn.filter((n) => n !== i).map((n) => (n > i ? n - 1 : n)) })));
  const updateTask = (i: number, patch: Partial<DraftTask>) => setTasks((prev) => prev.map((task, j) => (j === i ? { ...task, ...patch } : task)));
  const toggleDep = (i: number, dep: number) => setTasks((prev) => prev.map((task, j) => {
    if (j !== i) return task;
    const has = task.dependsOn.includes(dep);
    return { ...task, dependsOn: has ? task.dependsOn.filter((n) => n !== dep) : [...task.dependsOn, dep].sort((a, b) => a - b) };
  }));

  const save = async () => {
    if (tasks.length === 0) {
      setError(t("Ajoutez au moins une tâche."));
      return;
    }
    if (tasks.some((task) => !task.title.trim())) {
      setError(t("Chaque tâche doit avoir un titre."));
      return;
    }
    if (!goal) return;
    setBusy(true);
    setError(null);
    try {
      await call("goal.tasksSet", { id: goal.id, tasks: tasks.map((task) => ({ title: task.title.trim(), prompt: task.prompt.trim(), dependsOn: task.dependsOn, agentId: task.agentId || null })) });
      pushToast({ tone: "ok", title: t("Plan de tâches enregistré") }, 2500);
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
      title={t("Plan de tâches")}
      width={720}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy} data-autofocus>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{t("Enregistrer le plan")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-sm text-ink-2">{t("Chaque tâche s'exécute dans l'ordre de ses dépendances. Les tâches sans dépendance commune peuvent être lancées indépendamment.")}</p>
        {tasks.map((task, i) => (
          <div key={i} className="rounded-[14px] border border-line bg-surface/70 p-3" data-testid={`plan-task-${i}`}>
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-semibold uppercase tracking-wide text-ink-3">{t("Tâche {n}", { n: i + 1 })}</span>
              <IconButton label={t("Supprimer la tâche")} size="sm" onClick={() => removeTask(i)} disabled={busy}><Trash2 className="size-4" /></IconButton>
            </div>
            <div className="mt-2 flex flex-col gap-2.5">
              <Field label={t("Titre")} htmlFor={`plan-task-title-${i}`}>
                <TextInput id={`plan-task-title-${i}`} value={task.title} onChange={(e) => updateTask(i, { title: e.target.value })} placeholder={t("Ex. Analyser les visuels existants")} />
              </Field>
              <Field label={t("Instructions pour l'agent")} htmlFor={`plan-task-prompt-${i}`}>
                <textarea id={`plan-task-prompt-${i}`} rows={2} value={task.prompt} onChange={(e) => updateTask(i, { prompt: e.target.value })} placeholder={t("Décrivez précisément le résultat attendu pour cette tâche.")} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-base text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
              </Field>
              <Field label={t("Agent assigné")} htmlFor={`plan-task-agent-${i}`}>
                <select
                  id={`plan-task-agent-${i}`}
                  value={task.agentId}
                  onChange={(e) => updateTask(i, { agentId: e.target.value })}
                  disabled={busy}
                  className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink"
                >
                  <option value="">{t("Agent principal (par défaut)")}</option>
                  {profiles.filter((p) => p.enabled || p.id === task.agentId).map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}{p.role ? ` — ${p.role}` : ""}{p.enabled ? "" : ` ${t("(désactivé)")}`}
                    </option>
                  ))}
                </select>
              </Field>
              {tasks.length > 1 && (
                <div>
                  <div className="text-xs font-medium text-ink-2">{t("Dépend de")}</div>
                  <div className="mt-1.5 flex flex-wrap gap-1.5">
                    {tasks.map((other, j) => j === i ? null : (
                      <label key={j} className="inline-flex cursor-pointer items-center gap-1.5 rounded-full border border-line bg-ink/5 px-2.5 py-1 text-xs text-ink">
                        <input type="checkbox" checked={task.dependsOn.includes(j)} onChange={() => toggleDep(i, j)} disabled={busy} />
                        #{j + 1} {other.title.trim() || t("Sans titre")}
                      </label>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </div>
        ))}
        <div>
          <Button size="sm" icon={<Plus className="size-4" />} onClick={addTask} disabled={busy || tasks.length >= 50}>{t("Ajouter une tâche")}</Button>
        </div>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

interface ProfileFormState {
  name: string;
  role: string;
  instructions: string;
  providerId: string;
  model: string;
  tools: string[];
  maxSteps: string;
  color: string;
  enabled: boolean;
}

const EMPTY_PROFILE: ProfileFormState = {
  name: "",
  role: "",
  instructions: "",
  providerId: "",
  model: "",
  tools: [],
  maxSteps: "12",
  color: "#7c6cff",
  enabled: true,
};

function ProfileDialog({ open, initial, tools, onClose, onSaved }: { open: boolean; initial: AgentProfile | null; tools: string[]; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState<ProfileFormState>(EMPTY_PROFILE);
  const [toolFilter, setToolFilter] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const providers = useUi((s) => s.snap?.providers) ?? [];

  useEffect(() => {
    if (!open) return;
    setForm(initial ? {
      name: initial.name,
      role: initial.role || "",
      instructions: initial.instructions || "",
      providerId: initial.providerId || "",
      model: initial.model || "",
      tools: Array.isArray(initial.tools) ? initial.tools : [],
      maxSteps: String(initial.maxSteps || 12),
      color: initial.color || "#7c6cff",
      enabled: initial.enabled !== false,
    } : EMPTY_PROFILE);
    setToolFilter("");
    setError(null);
  }, [open, initial]);

  const toolOptions = Array.from(new Set([
    ...tools.filter((name) => name !== "*"),
    ...PROFILE_TEMPLATES.flatMap((tpl) => tpl.tools),
  ])).sort();
  const visibleTools = toolOptions.filter((name) => !toolFilter.trim() || name.toLowerCase().includes(toolFilter.trim().toLowerCase()));
  const selectedProvider = providers.find((p) => p.id === form.providerId);
  const modelOptions = selectedProvider?.availableModels ?? [];

  const toggleTool = (name: string) => setForm((f) => ({
    ...f,
    tools: f.tools.includes(name) ? f.tools.filter((x) => x !== name) : [...f.tools, name],
  }));

  const applyTemplate = (tpl: typeof PROFILE_TEMPLATES[number]) => setForm((f) => ({
    ...f,
    name: f.name.trim() ? f.name : t(tpl.label),
    role: tpl.role,
    instructions: tpl.instructions,
    tools: [...tpl.tools],
    maxSteps: String(tpl.maxSteps),
    color: tpl.color,
  }));

  const save = async () => {
    if (!form.name.trim()) {
      setError(t("Le nom du profil est requis."));
      return;
    }
    const maxSteps = Number(form.maxSteps);
    if (!Number.isInteger(maxSteps) || maxSteps < 1 || maxSteps > 60) {
      setError(t("Le nombre d'étapes doit être compris entre 1 et 60."));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await call("agentProfile.save", {
        id: initial?.id,
        name: form.name.trim(),
        role: form.role.trim(),
        instructions: form.instructions.trim(),
        providerId: form.providerId || null,
        model: form.model.trim() || null,
        tools: form.tools,
        maxSteps,
        color: form.color,
        enabled: form.enabled,
      });
      pushToast({ tone: "ok", title: t("Profil d'agent enregistré") }, 2500);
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
      title={initial ? t("Modifier le profil d'agent") : t("Nouveau profil d'agent")}
      width={680}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{initial ? t("Enregistrer") : t("Créer le profil")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div>
          <div className="text-xs font-medium text-ink-2">{t("Modèles prédéfinis")}</div>
          <div className="mt-1.5 flex flex-wrap gap-1.5">
            {PROFILE_TEMPLATES.map((tpl) => (
              <button
                key={tpl.label}
                type="button"
                disabled={busy}
                onClick={() => applyTemplate(tpl)}
                className="inline-flex items-center gap-1.5 rounded-full border border-line bg-surface px-2.5 py-1 text-xs font-medium text-ink-2 transition-colors hover:border-accent/50 hover:text-ink disabled:opacity-40"
              >
                <span className="size-2 rounded-full" style={{ backgroundColor: tpl.color }} aria-hidden />
                {t(tpl.label)}
              </button>
            ))}
          </div>
        </div>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t("Nom du profil")} htmlFor="profile-name">
            <TextInput id="profile-name" data-autofocus value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} placeholder={t("Ex. Chercheur Aube")} maxLength={80} />
          </Field>
          <Field label={t("Rôle")} htmlFor="profile-role">
            <TextInput id="profile-role" value={form.role} onChange={(e) => setForm({ ...form, role: e.target.value })} placeholder={t("Ex. Recherche & synthèse")} maxLength={160} />
          </Field>
        </div>
        <Field label={t("Instructions spécifiques")} htmlFor="profile-instructions" hint={t("Ajoutées au prompt système lorsque ce profil exécute une tâche.")}>
          <textarea id="profile-instructions" rows={4} value={form.instructions} onChange={(e) => setForm({ ...form, instructions: e.target.value })} placeholder={t("Méthode, ton, contraintes, format de réponse attendu…")} className="w-full rounded-[12px] border border-line-strong bg-surface px-3 py-2 text-base text-ink placeholder:text-ink-3 focus:outline-none focus-visible:ring-2 focus-visible:ring-accent" />
        </Field>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t("Fournisseur")} htmlFor="profile-provider">
            <select id="profile-provider" value={form.providerId} onChange={(e) => setForm({ ...form, providerId: e.target.value, model: "" })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
              <option value="">{t("Hérité de l'agent")}</option>
              {providers.filter((p) => p.enabled).map((p) => (
                <option key={p.id} value={p.id}>{p.label}</option>
              ))}
            </select>
          </Field>
          <Field label={t("Modèle")} htmlFor="profile-model">
            <TextInput id="profile-model" list="profile-model-options" value={form.model} onChange={(e) => setForm({ ...form, model: e.target.value })} placeholder={form.providerId ? t("Modèle du fournisseur (optionnel)") : t("Hérité de l'agent")} />
            <datalist id="profile-model-options">
              {modelOptions.map((m) => <option key={m} value={m} />)}
            </datalist>
          </Field>
        </div>
        <div className="rounded-[12px] border border-line/70 p-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <div className="text-sm font-medium text-ink">{t("Outils autorisés")}</div>
              <p className="text-xs text-ink-2">{form.tools.length === 0 ? t("Aucun outil sélectionné : tous les outils de l'agent sont hérités.") : t("{count} outil(s) sélectionné(s).", { count: form.tools.length })}</p>
            </div>
            <TextInput value={toolFilter} onChange={(e) => setToolFilter(e.target.value)} placeholder={t("Filtrer les outils…")} className="h-8 w-48 text-sm" aria-label={t("Filtrer les outils du profil")} />
          </div>
          <div className="scroll-area mt-2.5 grid max-h-40 grid-cols-1 gap-1 overflow-y-auto pr-1 sm:grid-cols-2">
            {visibleTools.map((name) => (
              <label key={name} className="flex cursor-pointer items-center gap-2 rounded-[8px] px-1.5 py-1 font-mono text-[11px] text-ink-2 hover:bg-ink/5">
                <input type="checkbox" checked={form.tools.includes(name)} onChange={() => toggleTool(name)} disabled={busy} />
                <span className="truncate">{name}</span>
              </label>
            ))}
          </div>
        </div>
        <div className="grid grid-cols-1 items-end gap-3 sm:grid-cols-3">
          <Field label={t("Étapes max")} htmlFor="profile-steps" error={form.maxSteps && (!Number.isInteger(Number(form.maxSteps)) || Number(form.maxSteps) < 1 || Number(form.maxSteps) > 60) ? "1–60" : null}>
            <TextInput id="profile-steps" type="number" min={1} max={60} value={form.maxSteps} onChange={(e) => setForm({ ...form, maxSteps: e.target.value })} />
          </Field>
          <Field label={t("Couleur")} htmlFor="profile-color">
            <div className="flex items-center gap-2">
              <input id="profile-color" type="color" value={form.color} onChange={(e) => setForm({ ...form, color: e.target.value })} className="h-10 w-12 cursor-pointer rounded-[10px] border border-line-strong bg-surface p-1" />
              <div className="flex flex-wrap gap-1">
                {PROFILE_COLORS.map((c) => (
                  <button key={c} type="button" aria-label={t("Couleur {color}", { color: c })} onClick={() => setForm({ ...form, color: c })} className="size-5 rounded-full border border-line" style={{ backgroundColor: c }} />
                ))}
              </div>
            </div>
          </Field>
          <Field label={t("Actif")} htmlFor="profile-enabled">
            <div className="flex h-10 items-center"><Switch label={t("Profil actif")} checked={form.enabled} onChange={(v) => setForm({ ...form, enabled: v })} /></div>
          </Field>
        </div>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

interface CapabilityForm {
  label: string;
  tool: string;
  site: string;
  maxUses: string;
  ttlHours: string;
}

const EMPTY_CAP: CapabilityForm = { label: "", tool: "library_publish", site: "", maxUses: "5", ttlHours: "24" };

function CapabilityDialog({ open, tools, onClose, onSaved }: { open: boolean; tools: string[]; onClose: () => void; onSaved: () => void }) {
  const [form, setForm] = useState<CapabilityForm>(EMPTY_CAP);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setForm(EMPTY_CAP);
      setError(null);
    }
  }, [open]);

  const options = Array.from(new Set([...DEFAULT_TOOLS, ...tools])).filter(Boolean);
  const risk = riskForTool(form.tool);

  const save = async () => {
    if (!form.tool) {
      setError(t("Choisissez un outil."));
      return;
    }
    const maxUses = Number(form.maxUses);
    if (!Number.isInteger(maxUses) || maxUses < 0) {
      setError(t("Le quota doit être un entier positif ou nul (0 = illimité)."));
      return;
    }
    const ttl = Number(form.ttlHours);
    setBusy(true);
    setError(null);
    try {
      await call("sentinel.create", {
        label: form.label.trim(),
        tool: form.tool,
        site: form.site.trim(),
        maxUses,
        ttlHours: ttl > 0 ? ttl : null,
      });
      pushToast({ tone: "ok", title: t("Capacité Sentinel créée") }, 3000);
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
      title={t("Nouvelle capacité Sentinel")}
      width={540}
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={busy}>{t("Annuler")}</Button>
          <Button variant="primary" loading={busy} onClick={() => void save()}>{t("Créer la capacité")}</Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-sm text-ink-2">{t("Une capacité autorise l'agent à utiliser un outil soumis à approbation sans vous redemander, dans la limite du quota et de la durée choisis. Les achats et paiements demandent toujours votre accord.")}</p>
        <Field label={t("Libellé")} htmlFor="cap-label" hint={t("Pour vous y retrouver dans la liste (facultatif).")}>
          <TextInput id="cap-label" data-autofocus value={form.label} onChange={(e) => setForm({ ...form, label: e.target.value })} placeholder={t("Ex. Publication Instagram Aube")} />
        </Field>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t("Outil")} htmlFor="cap-tool">
            <select id="cap-tool" value={form.tool} onChange={(e) => setForm({ ...form, tool: e.target.value })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 font-mono text-sm text-ink">
              {options.map((name) => (
                <option key={name} value={name}>{name === "*" ? t("Tous les outils") : name}</option>
              ))}
            </select>
          </Field>
          <Field label={t("Site ou domaine")} htmlFor="cap-site" hint={t("Vide = tous les sites.")}>
            <TextInput id="cap-site" value={form.site} onChange={(e) => setForm({ ...form, site: e.target.value })} placeholder="instagram.com" />
          </Field>
        </div>
        <p className="rounded-[10px] bg-attention/10 px-3 py-2 text-sm text-ink-2" role="note">
          <span className="font-medium text-ink">{t(RISK_LABEL[risk] ?? "Externe")} · </span>
          {t(RISK_HINT[risk] ?? RISK_HINT.external)}
        </p>
        <div className="grid grid-cols-2 gap-3">
          <Field label={t("Quota d'utilisations")} htmlFor="cap-max" hint={t("0 = illimité (déconseillé).")} error={!Number.isInteger(Number(form.maxUses)) || Number(form.maxUses) < 0 ? t("Entier positif ou nul attendu.") : null}>
            <TextInput id="cap-max" type="number" min={0} value={form.maxUses} onChange={(e) => setForm({ ...form, maxUses: e.target.value })} />
          </Field>
          <Field label={t("Validité")} htmlFor="cap-ttl">
            <select id="cap-ttl" value={form.ttlHours} onChange={(e) => setForm({ ...form, ttlHours: e.target.value })} className="h-10 w-full rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
              <option value="1">{t("1 heure")}</option>
              <option value="24">{t("24 heures")}</option>
              <option value="168">{t("7 jours")}</option>
              <option value="720">{t("30 jours")}</option>
              <option value="0">{t("Sans expiration")}</option>
            </select>
          </Field>
        </div>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
      </div>
    </Dialog>
  );
}

export function Goals() {
  const [goals, setGoals] = useState<Goal[]>([]);
  const [caps, setCaps] = useState<SentinelCapability[]>([]);
  const [profiles, setProfiles] = useState<AgentProfile[]>([]);
  const [tools, setTools] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [dialog, setDialog] = useState<FormState | null>(null);
  const [planEdit, setPlanEdit] = useState<Goal | null>(null);
  const [capDialog, setCapDialog] = useState(false);
  const [profileDialog, setProfileDialog] = useState<{ profile: AgentProfile | null } | null>(null);
  const [deleteProfile, setDeleteProfile] = useState<AgentProfile | null>(null);
  const [revokeCap, setRevokeCap] = useState<SentinelCapability | null>(null);
  const [showInactiveCaps, setShowInactiveCaps] = useState(false);
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [running, setRunning] = useState<string | null>(null);
  const [planBusy, setPlanBusy] = useState<string | null>(null);
  const [orchestrationBusy, setOrchestrationBusy] = useState<string | null>(null);
  const [taskBusy, setTaskBusy] = useState<string | null>(null);
  const liveApproval = useUi((s) => s.approval);

  const refresh = useCallback(async () => {
    try {
      const r = await call<{ items: Goal[] }>("goal.list", {}, { quiet: true });
      setGoals(r.items ?? []);
    } catch {
      setGoals([]);
    }
    try {
      const r = await call<{ items: SentinelCapability[] }>("sentinel.list", {}, { quiet: true });
      setCaps(r.items ?? []);
    } catch {
      setCaps([]);
    }
    try {
      const r = await call<{ items: AgentProfile[] }>("agentProfile.list", {}, { quiet: true });
      setProfiles(r.items ?? []);
    } catch {
      setProfiles([]);
    }
    setLoading(false);
  }, []);

  useEffect(() => {
    void refresh();
    const timer = setInterval(() => void refresh(), 15000);
    return () => clearInterval(timer);
  }, [refresh]);

  useEffect(() => {
    void call<{ items: { name: string }[] }>("agent.tools", {}, { quiet: true })
      .then((r) => setTools((r.items ?? []).map((item) => item.name)))
      .catch(() => setTools([]));
  }, []);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    const off = onEntity((type) => {
      if (type !== "goal.task" && type !== "capability" && type !== "agentProfile") return;
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => void refresh(), 250);
    });
    return () => {
      off();
      if (timer) clearTimeout(timer);
    };
  }, [refresh]);

  useEffect(() => {
    if (liveApproval) void refresh();
  }, [liveApproval, refresh]);

  const edit = (g: Goal) => setDialog({
    id: g.id,
    title: g.title,
    description: g.description,
    status: g.status,
    progress: g.progress,
    milestones: (Array.isArray(g.milestones) ? g.milestones : []).map((m) => (typeof m === "string" ? m : m.text)).join("\n"),
  });

  const runAgent = async (g: Goal) => {
    setRunning(g.id);
    try {
      await call("goal.run", { id: g.id });
      pushToast({ tone: "ok", title: t("L'agent travaille sur cet objectif"), body: t("Suivez l'avancement dans l'écran Agent.") }, 4000);
    } catch {
      // toast already shown
    } finally {
      setRunning(null);
    }
  };

  const planWithAi = async (g: Goal) => {
    setPlanBusy(g.id);
    try {
      await call("goal.plan", { id: g.id });
      pushToast({ tone: "ok", title: t("Plan de tâches généré") }, 3000);
      await refresh();
    } catch {
      // toast already shown
    } finally {
      setPlanBusy(null);
    }
  };

  const setOrchestration = async (g: Goal, orchestrating: boolean, autonomy: string) => {
    setOrchestrationBusy(g.id);
    try {
      await call("goal.orchestrate", { id: g.id, orchestrating, autonomy });
      if (orchestrating) {
        pushToast({ tone: "ok", title: autonomy === "auto" ? t("Orchestration automatique activée") : t("Orchestration manuelle activée"), body: autonomy === "auto" ? t("Les tâches prêtes s'enchaînent en arrière-plan, dans la limite des approbations et des capacités Sentinel.") : t("Lancez les tâches prêtes une par une depuis le plan.") }, 4500);
      }
      await refresh();
    } catch {
      // toast already shown
    } finally {
      setOrchestrationBusy(null);
    }
  };

  const runTask = async (task: GoalTask) => {
    setTaskBusy(task.id);
    try {
      await call("goal.taskRun", { id: task.id });
      pushToast({ tone: "ok", title: t("Tâche lancée") }, 2500);
      await refresh();
    } catch {
      // toast already shown
    } finally {
      setTaskBusy(null);
    }
  };

  const retryTask = async (task: GoalTask) => {
    setTaskBusy(task.id);
    try {
      await call("goal.taskRetry", { id: task.id });
      pushToast({ tone: "ok", title: t("Tâche réinitialisée") }, 2500);
      await refresh();
    } catch {
      // toast already shown
    } finally {
      setTaskBusy(null);
    }
  };

  const toggleProfile = async (profile: AgentProfile, enabled: boolean) => {
    setProfiles((cur) => cur.map((p) => (p.id === profile.id ? { ...p, enabled } : p)));
    await call("agentProfile.toggle", { id: profile.id, enabled }, { quiet: true }).catch(() => undefined);
    void refresh();
  };

  const removeProfile = async (profile: AgentProfile) => {
    await call("agentProfile.delete", { id: profile.id }, { quiet: true }).catch(() => undefined);
    pushToast({ tone: "ok", title: t("Profil d'agent supprimé") }, 2500);
    setDeleteProfile(null);
    void refresh();
  };

  const revokeCapability = async (cap: SentinelCapability) => {
    try {
      await call("sentinel.revoke", { id: cap.id });
      pushToast({ tone: "ok", title: t("Capacité Sentinel révoquée") }, 3000);
      await refresh();
    } catch {
      // toast already shown
    }
  };

  const remove = async (id: string) => {
    await call("goal.remove", { id }, { quiet: true }).catch(() => undefined);
    setDeleteId(null);
    void refresh();
  };

  const openSession = (sessionId: string | null | undefined) => {
    if (!sessionId) return;
    rememberAgentSession(sessionId);
    navigate("/agent");
  };

  const activeCaps = caps.filter((c) => c.active);
  const inactiveCaps = caps.filter((c) => !c.active);

  const taskIcon = (status: string) => {
    if (status === "done") return <CheckCircle2 className="size-4 text-ok" aria-hidden />;
    if (status === "running") return <Clock3 className="size-4 text-accent-ink" aria-hidden />;
    if (status === "failed" || status === "cancelled") return <XCircle className="size-4 text-danger-ink" aria-hidden />;
    return <Circle className="size-4 text-ink-3" aria-hidden />;
  };

  return (
    <div className="flex h-full min-h-0 flex-col px-8 pt-6">
      <SectionTitle
        actions={
          <>
            <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()}>{t("Actualiser")}</Button>
            <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setDialog(EMPTY_FORM)}>{t("Nouvel objectif")}</Button>
          </>
        }
      >
        {t("Objectifs")}
      </SectionTitle>
      <p className="mt-1 text-sm text-ink-2">{t("Décomposez vos objectifs en tâches orchestrées, confiez-les à des profils d'agents spécialisés et donnez à l'agent des capacités Sentinel bornées (outil, site, quota, expiration) pour qu'il avance en votre absence.")}</p>

      <div className="scroll-area mt-4 min-h-0 flex-1 overflow-y-auto pb-5">
        {loading ? (
          <div className="flex justify-center py-12"><Spinner label={t("Chargement…")} /></div>
        ) : goals.length === 0 ? (
          <div className="glass-card flex flex-col items-center rounded-lg px-6 py-12 text-center">
            <div className="flex size-14 items-center justify-center rounded-2xl bg-ink/5"><Target className="size-7 text-ink-2" aria-hidden /></div>
            <h2 className="mt-3 text-lg font-semibold text-ink">{t("Aucun objectif pour l'instant")}</h2>
            <p className="mt-1 max-w-md text-sm text-ink-2">{t("Créez un objectif (santé, projet, apprentissage, administratif…) et laissez l'agent vous aider à le mener à bien.")}</p>
            <Button className="mt-4" icon={<Plus className="size-4" />} onClick={() => setDialog(EMPTY_FORM)}>{t("Créer un objectif")}</Button>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
            {goals.map((g) => {
              const tasks = Array.isArray(g.tasks) ? g.tasks : [];
              const autonomy = g.autonomy === "auto" ? "auto" : "manual";
              const orchestrating = !!g.orchestrating;
              const runningTask = tasks.find((task) => task.status === "running");
              const hasFailure = tasks.some((task) => task.status === "failed" || task.status === "cancelled");
              const doneCount = tasks.filter((task) => task.status === "done").length;
              const busyOrch = orchestrationBusy === g.id;
              return (
                <article key={g.id} className="glass-card flex flex-col rounded-lg p-5" data-testid={`goal-card-${g.id}`}>
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0 flex-1">
                      <h2 className="text-md font-semibold text-ink">{g.title}</h2>
                      {g.description && <p className="mt-1 whitespace-pre-wrap text-sm text-ink-2">{g.description}</p>}
                    </div>
                    <Pill tone={STATUS_TONE[g.status] ?? "neutral"}>{t(STATUS_LABEL[g.status] ?? g.status)}</Pill>
                  </div>
                  <div className="mt-4">
                    <div className="flex items-center justify-between text-xs text-ink-2"><span>{t("Progression")}</span><span className="font-medium text-ink">{g.progress} %</span></div>
                    <div className="mt-1.5"><ProgressBar done={g.progress} total={100} label={t("Progression")} /></div>
                  </div>
                  {Array.isArray(g.milestones) && g.milestones.length > 0 && (
                    <ul className="mt-3 flex flex-col gap-1 text-sm text-ink-2">
                      {g.milestones.map((m, i) => (
                        <li key={i} className="flex items-start gap-2"><span className="mt-1 size-1.5 shrink-0 rounded-full bg-ink-3" aria-hidden />{typeof m === "string" ? m : m.text}</li>
                      ))}
                    </ul>
                  )}

                  <div className="mt-4 rounded-[12px] border border-line/70 bg-ink/[0.02] p-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-ink-3">
                        <ListChecks className="size-3.5" aria-hidden />
                        {t("Plan de tâches")}
                        {tasks.length > 0 && <span className="font-normal normal-case">· {doneCount}/{tasks.length}</span>}
                      </div>
                      <div className="flex flex-wrap items-center gap-1">
                        {tasks.length === 0 ? (
                          <>
                            <Button size="sm" variant="ghost" icon={<Sparkles className="size-3.5" />} loading={planBusy === g.id} onClick={() => void planWithAi(g)}>{t("Décomposer avec l'IA")}</Button>
                            <Button size="sm" variant="ghost" icon={<ListChecks className="size-3.5" />} onClick={() => setPlanEdit(g)}>{t("Composer le plan")}</Button>
                          </>
                        ) : (
                          <>
                            <Button size="sm" variant="ghost" icon={<Pencil className="size-3.5" />} disabled={!!runningTask} onClick={() => setPlanEdit(g)}>{t("Modifier le plan")}</Button>
                            <Button size="sm" variant="ghost" icon={<Sparkles className="size-3.5" />} loading={planBusy === g.id} disabled={!!runningTask} onClick={() => void planWithAi(g)}>{t("Replanifier avec l'IA")}</Button>
                          </>
                        )}
                      </div>
                    </div>

                    {tasks.length > 0 && (
                      <ol className="mt-2.5 flex flex-col gap-2">
                        {tasks.map((task, i) => {
                          const deps = (task.dependsOn ?? []).map((depId) => tasks.findIndex((x) => x.id === depId)).filter((n) => n >= 0);
                          const depsDone = deps.every((n) => tasks[n]?.status === "done");
                          const ready = task.status === "todo" && depsDone;
                          const agent = task.agentId ? profiles.find((p) => p.id === task.agentId) : undefined;
                          return (
                            <li key={task.id} data-testid={`goal-task-${task.id}`} className="rounded-[10px] border border-line/60 bg-surface/60 px-3 py-2">
                              <div className="flex items-start gap-2">
                                <span className="mt-0.5 shrink-0">{taskIcon(task.status)}</span>
                                <div className="min-w-0 flex-1">
                                  <div className="flex flex-wrap items-center gap-2">
                                    <span className="text-sm font-medium text-ink">{task.title}</span>
                                    <Pill tone={TASK_STATUS_TONE[task.status] ?? "neutral"}>{t(TASK_STATUS_LABEL[task.status] ?? task.status)}</Pill>
                                    {agent && (
                                      <span className="inline-flex items-center gap-1.5 rounded-full bg-ink/5 px-2 py-0.5 text-[11px] font-medium text-ink-2">
                                        <span className="size-2 rounded-full" style={{ backgroundColor: agent.color }} aria-hidden />
                                        {agent.name}
                                      </span>
                                    )}
                                    {deps.length > 0 && <span className="text-[11px] text-ink-3">{t("Dépend de {list}", { list: deps.map((n) => `#${n + 1}`).join(", ") })}</span>}
                                  </div>
                                  {task.error && <p className="mt-1 text-xs text-danger-ink" role="alert">{task.error}</p>}
                                  {task.status === "done" && task.result && (
                                    <details className="mt-1 text-xs text-ink-2">
                                      <summary className="cursor-pointer select-none font-medium text-ink-2 hover:text-ink">{t("Résultat")}</summary>
                                      <p className="mt-1.5 max-h-40 overflow-y-auto whitespace-pre-wrap rounded-[8px] bg-ink/5 p-2">{task.result}</p>
                                    </details>
                                  )}
                                </div>
                                <div className="flex shrink-0 flex-wrap items-center justify-end gap-1">
                                  {ready && (
                                    <Button size="sm" variant="ghost" icon={<Play className="size-3.5" />} loading={taskBusy === task.id} disabled={g.status !== "active"} onClick={() => void runTask(task)}>{t("Lancer")}</Button>
                                  )}
                                  {(task.status === "failed" || task.status === "cancelled") && (
                                    <Button size="sm" variant="ghost" icon={<RotateCcw className="size-3.5" />} loading={taskBusy === task.id} onClick={() => void retryTask(task)}>{t("Réessayer")}</Button>
                                  )}
                                  {task.status === "running" && task.sessionId && (
                                    <Button size="sm" variant="ghost" onClick={() => openSession(task.sessionId)}>{t("Ouvrir")}</Button>
                                  )}
                                  {task.status === "done" && task.sessionId && (
                                    <Button size="sm" variant="ghost" onClick={() => openSession(task.sessionId)}>{t("Voir le résultat")}</Button>
                                  )}
                                </div>
                              </div>
                              {i < tasks.length - 1 && <span className="sr-only">{t("Tâche {n}", { n: i + 1 })}</span>}
                            </li>
                          );
                        })}
                      </ol>
                    )}

                    <div className="mt-3 flex flex-wrap items-center gap-2 border-t border-line/60 pt-3">
                      <Segmented
                        size="sm"
                        label={t("Autonomie de l'orchestration")}
                        value={autonomy}
                        onChange={(v) => void setOrchestration(g, orchestrating, v)}
                        options={[
                          { value: "manual", label: t("Manuel"), disabled: tasks.length === 0 || busyOrch, hint: t("Vous lancez chaque tâche prête à la main.") },
                          { value: "auto", label: t("Auto"), disabled: tasks.length === 0 || busyOrch, hint: t("Les tâches prêtes s'enchaînent automatiquement en arrière-plan.") },
                        ]}
                      />
                      <Button
                        size="sm"
                        variant={orchestrating ? "secondary" : "primary"}
                        icon={orchestrating ? <Pause className="size-3.5" /> : <Play className="size-3.5" />}
                        loading={busyOrch}
                        disabled={g.status !== "active" || (tasks.length === 0 && !orchestrating)}
                        onClick={() => void setOrchestration(g, !orchestrating, autonomy)}
                      >
                        {orchestrating ? t("Mettre en pause") : t("Orchestrer")}
                      </Button>
                      {orchestrating && (
                        <Pill tone={autonomy === "auto" ? "ok" : "neutral"}>{autonomy === "auto" ? t("Orchestration auto") : t("Orchestration manuelle")}</Pill>
                      )}
                    </div>
                    {orchestrating && (
                      <p className="mt-2 text-xs text-ink-2">
                        {autonomy === "auto"
                          ? (hasFailure
                            ? t("Orchestration en attente : une tâche a échoué. Réessayez-la pour reprendre l'enchaînement.")
                            : t("Les tâches prêtes s'enchaînent en arrière-plan, dans la limite des approbations et des capacités Sentinel."))
                          : t("Orchestration activée : lancez les tâches prêtes une par une depuis le plan.")}
                      </p>
                    )}
                  </div>

                  <div className="mt-4 flex flex-wrap items-center gap-2">
                    <Button size="sm" icon={<Play className="size-3.5" />} loading={running === g.id} onClick={() => void runAgent(g)}>{t("Faire avancer par l'agent")}</Button>
                    <Button size="sm" variant="ghost" icon={<Pencil className="size-3.5" />} onClick={() => edit(g)}>{t("Modifier")}</Button>
                    <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteId(g.id)}><Trash2 className="size-4" /></IconButton>
                  </div>
                </article>
              );
            })}
          </div>
        )}

        <section className="glass-card mt-6 rounded-lg p-5" aria-labelledby="team-title">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="min-w-0 flex-1">
              <h2 id="team-title" className="flex items-center gap-2 text-md font-semibold text-ink">
                <Users className="size-4 text-accent-ink" aria-hidden />
                {t("Équipe d'agents")}
              </h2>
              <p className="mt-1 max-w-3xl text-sm text-ink-2">{t("Créez des profils spécialisés (chercheur, rédacteur, créatif…) avec instructions, modèle et outils dédiés, puis assignez-les aux tâches du plan. Les branches indépendantes peuvent s'exécuter en parallèle.")}</p>
            </div>
            <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setProfileDialog({ profile: null })}>{t("Nouveau profil")}</Button>
          </div>
          {profiles.length === 0 ? (
            <p className="mt-4 text-sm text-ink-2">{t("Aucun profil d'agent. Créez-en un ou partez d'un modèle prédéfini (chercheur, rédacteur, créatif, analyste, développeur).")}</p>
          ) : (
            <div className="mt-4 grid grid-cols-1 gap-2.5 xl:grid-cols-2">
              {profiles.map((profile) => (
                <div key={profile.id} data-testid={`agent-profile-${profile.id}`} className={`flex flex-wrap items-start justify-between gap-3 rounded-[12px] border border-line/70 bg-surface/60 px-3.5 py-3 ${profile.enabled ? "" : "opacity-60"}`}>
                  <div className="flex min-w-0 flex-1 items-start gap-2.5">
                    <span className="mt-1 flex size-8 shrink-0 items-center justify-center rounded-[10px] text-white" style={{ backgroundColor: profile.color || "#7c6cff" }}>
                      <Bot className="size-4" aria-hidden />
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-semibold text-ink">{profile.name}</span>
                        {profile.role && <span className="text-xs text-ink-2">{profile.role}</span>}
                        <Pill tone={profile.enabled ? "ok" : "attention"}>{profile.enabled ? t("Actif") : t("En pause")}</Pill>
                      </div>
                      {profile.instructions && <p className="mt-1 line-clamp-2 text-xs text-ink-2">{profile.instructions}</p>}
                      <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-ink-3">
                        <span>{profile.providerId ? `${profile.providerId}${profile.model ? ` · ${profile.model}` : ""}` : t("Modèle hérité de l'agent")}</span>
                        <span>{t("{count} étape(s) max", { count: profile.maxSteps })}</span>
                        <span>{profile.tools.length > 0 ? t("{count} outil(s) autorisé(s)", { count: profile.tools.length }) : t("Tous les outils")}</span>
                      </div>
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    <Switch label={t("Profil actif")} checked={profile.enabled !== false} onChange={(v) => void toggleProfile(profile, v)} />
                    <IconButton label={t("Modifier")} size="sm" onClick={() => setProfileDialog({ profile })}><Pencil className="size-4" /></IconButton>
                    <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteProfile(profile)}><Trash2 className="size-4" /></IconButton>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>

        <section className="glass-card mt-6 rounded-lg p-5" aria-labelledby="sentinel-title">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="min-w-0 flex-1">
              <h2 id="sentinel-title" className="flex items-center gap-2 text-md font-semibold text-ink">
                <ShieldCheck className="size-4 text-accent-ink" aria-hidden />
                {t("Capacités Sentinel")}
              </h2>
              <p className="mt-1 max-w-3xl text-sm text-ink-2">{t("Pré-autorisez un outil sensible pour l'agent autonome, avec un quota d'utilisations et une expiration. Les actions d'achat et de paiement demandent toujours votre accord.")}</p>
            </div>
            <Button size="sm" icon={<Plus className="size-4" />} onClick={() => setCapDialog(true)}>{t("Nouvelle capacité")}</Button>
          </div>

          {caps.length === 0 ? (
            <p className="mt-4 text-sm text-ink-2">{t("Aucune capacité Sentinel. Créez-en une pour laisser l'agent utiliser un outil soumis à approbation sans confirmation, dans une limite de quota et de durée.")}</p>
          ) : (
            <div className="mt-4 flex flex-col gap-2">
              {activeCaps.length === 0 && <p className="text-sm text-ink-2">{t("Aucune capacité active.")}</p>}
              {activeCaps.map((cap) => (
                <div key={cap.id} data-testid={`sentinel-cap-${cap.id}`} className="flex flex-wrap items-start justify-between gap-3 rounded-[12px] border border-line/70 bg-surface/60 px-3.5 py-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-sm font-medium text-ink">{cap.label || cap.tool}</span>
                      <code className="rounded bg-ink/5 px-1.5 py-0.5 font-mono text-xs text-ink-2">{cap.tool}</code>
                      <Pill tone={RISK_TONE[cap.risk ?? ""] ?? "attention"}>{t(RISK_LABEL[cap.risk ?? ""] ?? "Externe")}</Pill>
                    </div>
                    <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-ink-2">
                      <span>{cap.site ? t("Site : {site}", { site: cap.site }) : t("Tous les sites")}</span>
                      <span>{cap.maxUses === 0 ? t("{used} utilisation(s) · illimité", { used: cap.used }) : t("{used}/{max} utilisations", { used: cap.used, max: cap.maxUses })}</span>
                      <span>{cap.expiresAt ? t("Expire le {date}", { date: formatDateTime(cap.expiresAt) }) : t("Sans expiration")}</span>
                    </div>
                  </div>
                  <Button size="sm" variant="ghost" icon={<Trash2 className="size-3.5" />} onClick={() => setRevokeCap(cap)}>{t("Révoquer")}</Button>
                </div>
              ))}
              {inactiveCaps.length > 0 && (
                <div className="mt-1">
                  <button type="button" onClick={() => setShowInactiveCaps((v) => !v)} className="rounded-md text-sm font-medium text-ink-2 hover:text-ink" aria-expanded={showInactiveCaps}>
                    {t("Capacités inactives ({count})", { count: inactiveCaps.length })}
                  </button>
                  {showInactiveCaps && (
                    <div className="mt-2 flex flex-col gap-1.5">
                      {inactiveCaps.slice(0, 10).map((cap) => (
                        <div key={cap.id} className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-line/50 px-3 py-2 text-xs text-ink-3">
                          <span><span className="font-medium text-ink-2">{cap.label || cap.tool}</span> · <code className="font-mono">{cap.tool}</code>{cap.site ? ` · ${cap.site}` : ""}</span>
                          <span>{cap.revokedAt ? t("Révoquée") : t("Inactive")}</span>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </section>
      </div>

      {dialog && <GoalDialog open initial={dialog} onClose={() => setDialog(null)} onSaved={() => void refresh()} />}
      <PlanDialog open={!!planEdit} goal={planEdit} profiles={profiles} onClose={() => setPlanEdit(null)} onSaved={() => void refresh()} />
      <ProfileDialog open={!!profileDialog} initial={profileDialog?.profile ?? null} tools={tools} onClose={() => setProfileDialog(null)} onSaved={() => void refresh()} />
      <CapabilityDialog open={capDialog} tools={tools} onClose={() => setCapDialog(false)} onSaved={() => void refresh()} />
      <Confirm
        open={!!revokeCap}
        title={t("Révoquer cette capacité ?")}
        body={revokeCap ? t("L'agent ne pourra plus utiliser « {label} » sans demander votre accord. Les actions déjà effectuées restent dans le journal d'audit.", { label: revokeCap.label || revokeCap.tool }) : undefined}
        confirmLabel={t("Révoquer")}
        danger
        onCancel={() => setRevokeCap(null)}
        onConfirm={() => {
          const cap = revokeCap;
          setRevokeCap(null);
          if (cap) void revokeCapability(cap);
        }}
      />
      <Confirm
        open={!!deleteProfile}
        title={t("Supprimer ce profil d'agent ?")}
        body={deleteProfile ? t("Les tâches assignées à « {name} » reviendront à l'agent principal. Les exécutions passées restent dans l'historique.", { name: deleteProfile.name }) : undefined}
        confirmLabel={t("Supprimer")}
        danger
        onCancel={() => setDeleteProfile(null)}
        onConfirm={() => { if (deleteProfile) void removeProfile(deleteProfile); }}
      />
      <Confirm
        open={!!deleteId}
        title={t("Supprimer cet objectif ?")}
        confirmLabel={t("Supprimer")}
        danger
        onCancel={() => setDeleteId(null)}
        onConfirm={() => deleteId && void remove(deleteId)}
      />
    </div>
  );
}
