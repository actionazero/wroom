import { CheckCircle2, FolderOpen, ShieldCheck, Sparkles } from "lucide-react";
import { useEffect, useState } from "react";
import { t } from "@shared/i18n";
import type { ProviderView } from "@shared/types";
import { LanguageSwitch } from "../components/LanguageSwitch";
import { Button, Pill } from "../components/ui";
import { call } from "../lib/api";
import { navigate } from "../lib/router";
import { pushToast, useUi } from "../lib/store";
import { cx } from "../lib/ui";

const STEPS = ["Avant de commencer", "Dossier de la bibliothèque", "Fournisseurs IA"];

function useStep() {
  const stepRaw = useUi((s) => s.snap?.settings.onboardingStep ?? 0);
  return Math.min(stepRaw, 3);
}

async function saveStep(n: number) {
  await call("settings.set", { key: "onboardingStep", value: n }, { quiet: true }).catch(() => undefined);
}

export function Onboarding() {
  const step = useStep();
  const settings = useUi((s) => s.snap?.settings);
  const providers = useUi((s) => s.snap?.providers ?? []);
  const [agreed, setAgreed] = useState(false);
  const [busy, setBusy] = useState(false);

  const go = async (n: number) => {
    setBusy(true);
    try {
      await saveStep(n);
      if (n >= 4) navigate("/studio", { replace: true });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="relative flex h-full flex-col items-center overflow-y-auto px-6 py-10">
      <div className="canvas-glow" aria-hidden />
      <div className="relative z-10 w-full max-w-[860px]">
        <header className="flex items-start justify-between gap-4">
          <div>
            <h1 className="text-2xl font-semibold tracking-tight text-ink">{t("Bienvenue dans Wroom")}</h1>
            <p className="mt-1 text-sm text-ink-2">{t("Quelques étapes rapides, environ une minute.")}</p>
          </div>
          <LanguageSwitch origin="onboarding" />
        </header>

        <ol className="mt-6 flex flex-wrap items-center gap-x-2 gap-y-2 text-sm">
          {STEPS.map((label, i) => (
            <li key={label} className="flex items-center gap-2">
              <span className={cx("flex size-7 items-center justify-center rounded-full text-xs font-semibold", i < step ? "bg-ok text-on-ink" : i === step ? "bg-ink text-on-ink" : "bg-ink/8 text-ink-3")}>
                {i < step ? <CheckCircle2 className="size-4" aria-hidden /> : i + 1}
              </span>
              <span className={cx(i === step ? "font-medium text-ink" : "text-ink-2")}>{t(label)}</span>
              {i < STEPS.length - 1 && <span className="mx-1 hidden h-px w-8 bg-line sm:block" aria-hidden />}
            </li>
          ))}
        </ol>

        <section className="glass-card mt-6 rounded-lg p-6">
          {step === 0 && (
            <div className="flex flex-col gap-4">
              <h2 className="text-lg font-semibold text-ink">{t("Avant de commencer")}</h2>
              <ul className="list-disc space-y-2 pl-5 text-base text-ink-2">
                <li>{t("Wroom génère des images, des vidéos et des réponses grâce aux fournisseurs IA que vous configurez (Ollama en local, OpenRouter, DeepSeek, NVIDIA…). Aucune donnée n'est envoyée sans votre action.")}</li>
                <li>{t("Tout reste sur votre ordinateur : file d'attente, bibliothèque, clés et conversations.")}</li>
                <li>{t("Aucun service imposé : choisissez vos propres moteurs.")}</li>
              </ul>
              <label className="flex items-start gap-2.5 text-base text-ink">
                <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} className="mt-1 size-4 accent-accent" />
                <span>{t("J'ai compris")}</span>
              </label>
              <div className="flex justify-end">
                <Button variant="primary" disabled={!agreed || busy} onClick={() => void go(1)}>
                  {t("Continuer")}
                </Button>
              </div>
            </div>
          )}

          {step === 1 && (
            <div className="flex flex-col gap-4">
              <h2 className="flex items-center gap-2 text-lg font-semibold text-ink">
                <FolderOpen className="size-5 text-ink-2" aria-hidden />
                {t("Dossier de la bibliothèque")}
              </h2>
              <p className="text-base text-ink-2">{t("Les images et vidéos générées sont enregistrées dans ce dossier, organisées par mois.")}</p>
              <div className="flex flex-wrap items-center gap-3">
                <code className="min-w-0 flex-1 truncate rounded-[10px] bg-ink/5 px-3 py-2 font-mono text-sm text-ink">{settings?.libraryDir}</code>
                <Button icon={<FolderOpen className="size-4" />} onClick={() => void call("settings.pickLibraryDir").catch(() => undefined)}>
                  {t("Choisir un autre dossier")}
                </Button>
              </div>
              <div className="flex justify-between">
                <Button variant="ghost" onClick={() => void go(0)}>
                  {t("Retour")}
                </Button>
                <Button variant="primary" loading={busy} onClick={() => void go(2)}>
                  {t("Utiliser ce dossier")}
                </Button>
              </div>
            </div>
          )}

          {step === 2 && (
            <div className="flex flex-col gap-4">
              <h2 className="flex items-center gap-2 text-lg font-semibold text-ink">
                <Sparkles className="size-5 text-ink-2" aria-hidden />
                {t("Fournisseurs IA")}
              </h2>
              <p className="text-base text-ink-2">{t("Ces moteurs seront utilisés pour générer. Vous pourrez les modifier à tout moment dans Fournisseurs.")}</p>
              <ProviderSummary providers={providers} />
              <div className="flex flex-wrap justify-between gap-3">
                <Button variant="ghost" onClick={() => void go(1)}>
                  {t("Retour")}
                </Button>
                <div className="flex gap-2">
                  <Button icon={<Sparkles className="size-4" />} onClick={() => navigate("/accounts")}>
                    {t("Configurer les fournisseurs")}
                  </Button>
                  <Button variant="primary" loading={busy} onClick={() => void go(3)}>
                    {t("Continuer")}
                  </Button>
                </div>
              </div>
            </div>
          )}

          {step === 3 && (
            <div className="flex flex-col items-center gap-4 py-4 text-center">
              <span className="flex size-14 items-center justify-center rounded-full bg-ok-soft text-ok-ink">
                <ShieldCheck className="size-7" aria-hidden />
              </span>
              <h2 className="text-xl font-semibold text-ink">{t("Vous êtes prêt !")}</h2>
              <p className="text-base text-ink-2">{t("Vous pouvez commencer à créer dans Studio.")}</p>
              <Button
                variant="primary"
                size="md"
                loading={busy}
                onClick={() => {
                  setBusy(true);
                  void call("settings.set", { key: "onboardingStep", value: 4 }, { quiet: true })
                    .then(() => navigate("/studio", { replace: true }))
                    .catch(() => pushToast({ tone: "danger", title: t("Erreur") }))
                    .finally(() => setBusy(false));
                }}
              >
                {t("Ouvrir Studio")}
              </Button>
            </div>
          )}
        </section>
      </div>
    </div>
  );
}

function ProviderSummary({ providers }: { providers: ProviderView[] }) {
  if (providers.length === 0) return <p className="text-sm text-ink-2">{t("Aucun fournisseur configuré")}</p>;
  return (
    <ul className="flex flex-col gap-2">
      {providers.map((p) => (
        <li key={p.id} className="flex flex-wrap items-center justify-between gap-2 rounded-[12px] bg-surface/60 px-3 py-2 ring-1 ring-line">
          <div className="min-w-0">
            <div className="text-sm font-medium text-ink">{p.label}</div>
            <div className="truncate font-mono text-xs text-ink-3">{p.chatModel || p.baseUrl}</div>
          </div>
          <Pill tone={!p.enabled ? "neutral" : p.state === "ready" ? "ok" : p.state === "error" ? "danger" : "neutral"}>
            {!p.enabled ? t("Inactif") : p.state === "ready" ? t("Prêt") : p.state === "error" ? t("Erreur") : t("Inconnu")}
          </Pill>
        </li>
      ))}
    </ul>
  );
}
