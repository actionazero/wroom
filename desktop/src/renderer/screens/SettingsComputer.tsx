import { useState, useCallback, useEffect } from "react";
import { Camera, CheckCircle2, Info, RefreshCw, XCircle } from "lucide-react";
import type { ComputerStatus } from "@shared/computer";
import type { ComputerScope, Settings } from "@shared/types";
import { t } from "@shared/i18n";
import { act, call } from "../lib/api";
import { pushToast, useUi } from "../lib/store";
import { Band } from "../components/EmployeeBits";
import { Button, Pill, Segmented, Spinner, Switch } from "../components/ui";

function Card({ title, sub, actions, children }: { title: string; sub?: string; actions?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="glass-card mb-4 rounded-lg p-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <h2 className="text-md font-semibold text-ink">{title}</h2>
          {sub && <p className="mt-1 text-sm text-ink-2">{sub}</p>}
        </div>
        {actions}
      </div>
      <div className="mt-4 flex flex-col gap-4">{children}</div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-4">
      <div className="min-w-0 flex-1">
        <div className="text-base text-ink">{label}</div>
        {hint && <div className="text-sm text-ink-2">{hint}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

function availability(ok: boolean) {
  return <Pill tone={ok ? "ok" : "danger"} icon={ok ? <CheckCircle2 className="size-3.5" aria-hidden /> : <XCircle className="size-3.5" aria-hidden />}>{ok ? t("Disponible") : t("Indisponible")}</Pill>;
}


function ToolPill({ ok, label }: { ok: boolean; label: string }) {
  return (
    <span className="inline-flex items-center gap-1.5 rounded-full bg-ink/5 px-2.5 py-1 text-xs text-ink-2">
      {ok ? <CheckCircle2 className="size-3.5 text-ok-ink" aria-hidden /> : <XCircle className="size-3.5 text-danger-ink" aria-hidden />}
      <span className="font-mono">{label}</span>
    </span>
  );
}

export function ComputerSettings() {
  const s = useUi((x) => x.snap?.settings);
  const [status, setStatus] = useState<ComputerStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [lastShot, setLastShot] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      const st = await call<ComputerStatus>("computer.status", {}, { quiet: true });
      setStatus(st);
      setError(null);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setLoading(false);
    }
  }, []);

  const enabled = s?.computerEnabled ?? false;
  const scope: ComputerScope = s?.computerScope === "always" ? "always" : "ask";

  useEffect(() => {
    void refresh();
  }, [refresh, enabled, scope]);

  if (!s) return null;

  const update = async <K extends keyof Settings>(key: K, value: Settings[K]) => {
    await act<Settings>("settings.set", { key, value });
  };

  const testScreenshot = async () => {
    setTesting(true);
    const r = await act<{ path: string; message: string }>("computer.testScreenshot", {});
    setTesting(false);
    if (r?.path) {
      setLastShot(r.path);
      pushToast({ tone: "ok", title: t("Capture enregistrée : {path}", { path: r.path }) }, 7000);
      void refresh();
    }
  };

  return (
    <>
      <Card title={t("Computer Use")} sub={t("Pilote le clavier et le pointeur sous Wayland : wtype/wlrctl (Hyprland/Omarchy) ou ydotool (KDE Plasma/BigLinux). Capture via grim ou Spectacle. Désactivé par défaut ; chaque action passe par l'approbation.")}>
        <Row label={t("Activer Computer Use")} hint={t("Nécessite Wayland. Clavier/pointeur : wtype + wlrctl (wlroots) ou ydotool (KDE Plasma, avec /dev/uinput accessible et ydotoold). Capture : grim ou Spectacle. X11 n'est pas pris en charge.")}>
          <Switch label={t("Activer Computer Use")} checked={enabled} onChange={(v) => void update("computerEnabled", v)} />
        </Row>
        <div className="flex flex-col gap-2.5">
          <div>
            <div className="text-base text-ink">{t("Portée d'approbation")}</div>
            <div className="text-sm text-ink-2">{t("Demander à chaque action ou autoriser automatiquement les outils Computer Use activés.")}</div>
          </div>
          <div className="max-w-full overflow-x-auto pb-0.5">
            <Segmented<ComputerScope>
              label={t("Portée d'approbation")}
              value={scope}
              onChange={(v) => void update("computerScope", v)}
              options={[
                { value: "ask", label: t("Demander à chaque action") },
                { value: "always", label: t("Toujours autoriser (Computer Use)") },
              ]}
            />
          </div>
        </div>
        {enabled && scope === "always" && (
          <Band tone="attention" icon={<Info className="size-4 text-attention-ink" aria-hidden />}>
            {t("Toutes les actions Computer Use seront exécutées sans confirmation. Réservez ce mode aux agents de confiance.")}
          </Band>
        )}
      </Card>

      <Card title={t("Environnement")} sub={t("État de la session Wayland et des outils détectés sur cette machine.")}>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="ghost" icon={<RefreshCw className="size-4" />} onClick={() => void refresh()} disabled={loading}>
            {t("Actualiser")}
          </Button>
          <Button size="sm" icon={<Camera className="size-4" />} loading={testing} disabled={!enabled || !status?.canScreenshot || testing} onClick={() => void testScreenshot()}>
            {t("Tester une capture d'écran")}
          </Button>
        </div>
        {error && <p className="text-sm text-danger-ink" role="alert">{error}</p>}
        {loading && !status ? (
          <Spinner label={t("Chargement…")} />
        ) : status ? (
          <dl className="grid grid-cols-[210px_1fr] gap-x-4 gap-y-2.5 text-sm">
            <dt className="text-ink-2">{t("Session Wayland")}</dt>
            <dd className="flex flex-wrap items-center gap-2">
              {availability(status.wayland)}
              {!status.wayland && <span className="text-ink-3">{t("X11 n'est pas pris en charge.")}</span>}
            </dd>
            <dt className="text-ink-2">{t("Bureau")}</dt>
            <dd className="text-ink">{status.desktop}</dd>
            <dt className="text-ink-2">{t("Capture")}</dt>
            <dd className="flex flex-wrap items-center gap-2">
              <code className="rounded bg-ink/5 px-1.5 py-0.5 font-mono text-xs text-ink">{status.screenshotTool}</code>
              {availability(status.canScreenshot)}
            </dd>
            <dt className="text-ink-2">{t("Clavier et pointeur")}</dt>
            <dd className="flex flex-wrap items-center gap-2">
              <code className="rounded bg-ink/5 px-1.5 py-0.5 font-mono text-xs text-ink">{status.inputBackend}</code>
              {availability(status.canInput)}
            </dd>
            <dt className="text-ink-2">{t("Outils détectés")}</dt>
            <dd className="flex flex-wrap gap-1.5">
              <ToolPill ok={status.hasGrim} label="grim" />
              <ToolPill ok={status.hasSpectacle} label="spectacle" />
              <ToolPill ok={status.hasWtype} label="wtype" />
              <ToolPill ok={status.hasWlrctl} label="wlrctl" />
              <ToolPill ok={status.hasYdotool} label="ydotool" />
              <ToolPill ok={status.ydotooldRunning} label="ydotoold" />
              <ToolPill ok={status.uinputAccessible} label="/dev/uinput" />
            </dd>
            <dt className="text-ink-2">{t("Dossier des captures")}</dt>
            <dd>
              <code className="break-all rounded bg-ink/5 px-1.5 py-0.5 font-mono text-xs text-ink">{status.screenshotsDir}</code>
            </dd>
            {lastShot && (
              <>
                <dt className="text-ink-2">{t("Dernière capture")}</dt>
                <dd>
                  <code className="break-all rounded bg-ink/5 px-1.5 py-0.5 font-mono text-xs text-ink">{lastShot}</code>
                </dd>
              </>
            )}
          </dl>
        ) : null}
        {!enabled && <p className="text-sm text-ink-3">{t("Computer Use est désactivé. Activez-le ci-dessus pour autoriser les outils et tester une capture.")}</p>}
      </Card>

      <Card title={t("Prérequis")} sub={t("Installez les outils adaptés à votre bureau Wayland, puis reconnectez votre session si nécessaire.")}>
        <div className="flex flex-col gap-3 text-sm leading-relaxed text-ink-2">
          <div>
            <p className="font-medium text-ink">{t("Hyprland / wlroots (Omarchy)")}</p>
            <p className="mt-1">{t("Capture : grim. Clavier : wtype. Pointeur : wlrctl (AUR), ou ydotool en solution de repli.")}</p>
            <code className="mt-1.5 block overflow-x-auto rounded-[10px] bg-ink/5 px-3 py-2 font-mono text-xs text-ink">pacman -S --needed grim wtype && yay -S --needed wlrctl</code>
          </div>
          <div>
            <p className="font-medium text-ink">{t("KDE Plasma (KWin)")}</p>
            <p className="mt-1">{t("Capture : spectacle. Clavier et pointeur : ydotool (nécessite /dev/uinput accessible et le service utilisateur ydotoold).")}</p>
            <code className="mt-1.5 block overflow-x-auto rounded-[10px] bg-ink/5 px-3 py-2 font-mono text-xs text-ink">pacman -S --needed spectacle ydotool</code>
          </div>
        </div>
      </Card>
    </>
  );
}
