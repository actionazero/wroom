import { useCallback, useEffect, useState } from "react";
import { Pencil, Play, Plus, RefreshCw, Target, Trash2 } from "lucide-react";
import type { Goal } from "@shared/agent";
import { t } from "@shared/i18n";
import { call } from "../lib/api";
import { pushToast, useUi } from "../lib/store";
import { Confirm, Dialog } from "../components/Overlay";
import { ProgressBar } from "../components/EmployeeBits";
import { Button, Field, IconButton, Pill, SectionTitle, Spinner, TextInput } from "../components/ui";

const STATUS_TONE: Record<string, "ok" | "neutral" | "attention"> = { active: "ok", paused: "attention", done: "neutral", archived: "neutral" };
const STATUS_LABEL: Record<string, string> = { active: "Actif", paused: "En pause", done: "Terminé", archived: "Archivé" };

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

export function Goals() {
  const [goals, setGoals] = useState<Goal[]>([]);
  const [loading, setLoading] = useState(true);
  const [dialog, setDialog] = useState<FormState | null>(null);
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [running, setRunning] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const r = await call<{ items: Goal[] }>("goal.list", {}, { quiet: true });
      setGoals(r.items ?? []);
    } catch {
      setGoals([]);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
    const timer = setInterval(() => void refresh(), 15000);
    return () => clearInterval(timer);
  }, [refresh]);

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

  const remove = async (id: string) => {
    await call("goal.remove", { id }, { quiet: true }).catch(() => undefined);
    setDeleteId(null);
    void refresh();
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
      <p className="mt-1 text-sm text-ink-2">{t("Suivez vos objectifs à long terme : l'agent peut les faire avancer, mettre à jour leur progression et vous suggérer la prochaine étape (heartbeat).")}</p>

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
            {goals.map((g) => (
              <article key={g.id} className="glass-card flex flex-col rounded-lg p-5">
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
                <div className="mt-4 flex flex-wrap items-center gap-2">
                  <Button size="sm" icon={<Play className="size-3.5" />} loading={running === g.id} onClick={() => void runAgent(g)}>{t("Faire avancer par l'agent")}</Button>
                  <Button size="sm" variant="ghost" icon={<Pencil className="size-3.5" />} onClick={() => edit(g)}>{t("Modifier")}</Button>
                  <IconButton label={t("Supprimer")} size="sm" onClick={() => setDeleteId(g.id)}><Trash2 className="size-4" /></IconButton>
                </div>
              </article>
            ))}
          </div>
        )}
      </div>

      {dialog && <GoalDialog open initial={dialog} onClose={() => setDialog(null)} onSaved={() => void refresh()} />}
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
