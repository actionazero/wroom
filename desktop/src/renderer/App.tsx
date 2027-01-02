import { Fragment, lazy, Suspense, useEffect, useState } from "react";
import { getLocale, localeTag, setLocale, type Locale } from "@shared/i18n";
import type { Snapshot } from "@shared/types";
import { CommandPalette, Sidebar, SystemBanners, TitleBar, Toasts } from "./components/Chrome";
import { Confirm } from "./components/Overlay";
import { ComputerApprovalDialog } from "./components/ComputerApproval";
import { ChatCompareDialog } from "./components/ChatCompare";
import { Dialog } from "./components/Overlay";
import { Button, Spinner } from "./components/ui";
import { cx } from "./lib/ui";
import { call, hasBridge } from "./lib/api";
import { focusComposer } from "./lib/composer";
import { useHotkey, useWindowWidth } from "./lib/hooks";
import { back, NAV, navigate, useRoute } from "./lib/router";
import { CONNECTION_LOST_MS } from "@shared/constants";
import { applyEvents, getState, resync, setState, subscribe, useUi } from "./lib/store";
import { resumeJobId, resumeRoute } from "@shared/resumeRoute";
// Secondary screens are lazy-loaded so the first paint only ships the app shell and the active screen.
const Accounts = lazy(() => import("./screens/Accounts").then((m) => ({ default: m.Accounts })));
const BatchEditor = lazy(() => import("./screens/Batches").then((m) => ({ default: m.BatchEditor })));
const BatchList = lazy(() => import("./screens/Batches").then((m) => ({ default: m.BatchList })));
const BatchRoute = lazy(() => import("./screens/Batches").then((m) => ({ default: m.BatchRoute })));
const JobDrawer = lazy(() => import("./screens/JobDrawer").then((m) => ({ default: m.JobDrawer })));
const ChainDrawer = lazy(() => import("./screens/Extend").then((m) => ({ default: m.ChainDrawer })));
const ExtendSheet = lazy(() => import("./screens/Extend").then((m) => ({ default: m.ExtendSheet })));
const Library = lazy(() => import("./screens/Library").then((m) => ({ default: m.Library })));
const Lightbox = lazy(() => import("./screens/Library").then((m) => ({ default: m.Lightbox })));
const Onboarding = lazy(() => import("./screens/Onboarding").then((m) => ({ default: m.Onboarding })));
const Queue = lazy(() => import("./screens/Queue").then((m) => ({ default: m.Queue })));
const Settings = lazy(() => import("./screens/Settings").then((m) => ({ default: m.Settings })));
const Studio = lazy(() => import("./screens/Studio").then((m) => ({ default: m.Studio })));
const Mission = lazy(() => import("./screens/Mission").then((m) => ({ default: m.Mission })));
const Guide = lazy(() => import("./screens/Guide").then((m) => ({ default: m.Guide })));
const Goals = lazy(() => import("./screens/Goals").then((m) => ({ default: m.Goals })));
const Spaces = lazy(() => import("./screens/Spaces").then((m) => ({ default: m.Spaces })));
const Ideas = lazy(() => import("./screens/Ideas").then((m) => ({ default: m.Ideas })));
const Automations = lazy(() => import("./screens/Automations").then((m) => ({ default: m.Automations })));
const Connectors = lazy(() => import("./screens/Connectors").then((m) => ({ default: m.Connectors })));
const Activity = lazy(() => import("./screens/Activity").then((m) => ({ default: m.Activity })));
const Diagnostics = lazy(() => import("./screens/Diagnostics").then((m) => ({ default: m.Diagnostics })));
const Employees = lazy(() => import("./screens/Employees").then((m) => ({ default: m.Employees })));
import { t } from "@shared/i18n";

// Root: boot from the main-process snapshot, apply batched events, route, global shortcuts and display mode.

/** When the bundle started running (renderer time origin = navigation start); logged with the first frame. */
const SCRIPT_MS = performance.now();

function useBoot() {
  useEffect(() => {
    if (!hasBridge()) {
      setState({ bootError: t("Giao diện này chỉ chạy bên trong ứng dụng Wroom.") });
      return;
    }
    const off = window.muse.onEvents(applyEvents);
    let cancelled = false;
    const boot = async () => {
      try {
        const snap = await call<Snapshot>("app.snapshot", {}, { quiet: true });
        const snapMs = performance.now();
        const jobId = resumeJobId(snap.settings.lastRoute);
        const jobExists = jobId ? await call("job.get", { jobId }, { quiet: true }).then(() => true, () => false) : null;
        if (cancelled) return;
        const route = resumeRoute(snap, jobExists);
        setState({ snap, ready: true, route, lastBeat: Date.now() });
        // Two frames later the first screen is painted and clickable: report it for the §5 start-up budget.
        requestAnimationFrame(() => requestAnimationFrame(() => void call("app.markReady", { ms: performance.now(), scriptMs: SCRIPT_MS, snapMs }, { quiet: true }).catch(() => undefined)));
      } catch (e) {
        setState({ bootError: (e as Error).message });
      }
    };
    void boot();
    // Heartbeat watchdog (AC-APP-05): main pulses every HEARTBEAT_MS; a gap > CONNECTION_LOST_MS means the
    // engine is hung or gone. When pulses resume, re-read the whole snapshot so nothing missed stays stale.
    // Only after the first snapshot: the window loads while the engine is still opening the store.
    const timer = setInterval(() => {
      const st = getState();
      if (st.ready && st.connected && Date.now() - st.lastBeat > CONNECTION_LOST_MS) setState({ connected: false });
    }, 250);
    let wasConnected = true;
    const unsub = subscribe(() => {
      const c = getState().connected;
      if (c && !wasConnected && getState().ready) void resync(() => call<Snapshot>("app.snapshot", {}, { quiet: true })).catch(() => undefined);
      wasConnected = c;
    });
    return () => {
      cancelled = true;
      off();
      unsub();
      clearInterval(timer);
    };
  }, []);
}

function applyUiPrefs() {
  const scale = Number(localStorage.getItem("wroom.uiScale") || "100");
  const safeScale = [100, 110, 120, 130].includes(scale) ? scale : 100;
  document.documentElement.style.fontSize = `${safeScale}%`;
  const contrast = localStorage.getItem("wroom.contrast") === "high";
  if (contrast) document.documentElement.dataset.contrast = "high";
  else delete document.documentElement.dataset.contrast;
}

function useTheme() {
  const theme = useUi((s) => s.snap?.settings.theme ?? "system");
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const effective = theme === "dark" || (theme === "system" && mq.matches) ? "dark" : "light";
      document.documentElement.dataset.theme = effective;
      document.documentElement.style.colorScheme = effective;
    };
    apply();
    if (typeof mq.addEventListener === "function") {
      mq.addEventListener("change", apply);
      return () => mq.removeEventListener("change", apply);
    }
    return undefined;
  }, [theme]);
}

function useDisplayMode() {
  const mode = useUi((s) => s.snap?.settings.displayMode ?? "auto");
  const gpu = useUi((s) => s.snap?.engine.gpuCompositing ?? true);
  const transparency = useUi((s) => s.snap?.engine.osTransparency ?? true);
  const reducedMotion = useUi((s) => s.snap?.engine.osReducedMotion ?? false);
  useEffect(() => {
    const effective = !transparency ? "solid" : mode === "auto" ? (gpu ? "full" : "light") : mode;
    document.documentElement.dataset.glass = effective;
  }, [mode, gpu, transparency]);
  // AC-A11Y-03: Windows "Show animations" off → avatars stand still (styles.css html[data-motion="reduce"]).
  useEffect(() => {
    if (reducedMotion) document.documentElement.dataset.motion = "reduce";
    else delete document.documentElement.dataset.motion;
  }, [reducedMotion]);
  useEffect(() => {
    applyUiPrefs();
    const onPrefs = () => applyUiPrefs();
    window.addEventListener("wroom:ui-prefs", onPrefs);
    return () => window.removeEventListener("wroom:ui-prefs", onPrefs);
  }, []);
}

/**
 * R120: the UI language comes from the settings snapshot. It is applied before children render, and the screen tree is
 * keyed by it so every text (including memoised rows and module-level label tables read at render) switches at once
 * without a restart. Drafts and the open route live in stores, so nothing the user typed is lost.
 */
function useLanguage(): Locale {
  const lang = useUi((s) => s.snap?.settings.language ?? getLocale());
  if (getLocale() !== lang) setLocale(lang);
  useEffect(() => {
    document.documentElement.lang = localeTag(lang);
    // The last screen-reader announcement was worded in the language before; it must not be read out in the new one.
    setState({ live: "" });
  }, [lang]);
  return lang;
}

export function App() {
  useBoot();
  useDisplayMode();
  useTheme();
  const lang = useLanguage();
  const ready = useUi((s) => s.ready);
  const bootError = useUi((s) => s.bootError);
  const confirmQuit = useUi((s) => s.confirmQuit);
  const connected = useUi((s) => s.connected);
  const r = useRoute();
  const width = useWindowWidth();
  const [quitting, setQuitting] = useState(false);
  const [helpOpen, setHelpOpen] = useState(false);

  useHotkey((e) => {
    const nav = e.ctrlKey && !e.shiftKey && !e.altKey ? NAV.find((n) => n.key === e.key) : undefined;
    if (nav) {
      e.preventDefault();
      navigate(nav.route);
    } else if (e.ctrlKey && e.key.toLowerCase() === "n") {
      e.preventDefault();
      navigate("/studio");
      setTimeout(focusComposer, 30);
    } else if (e.altKey && e.key === "ArrowLeft") {
      e.preventDefault();
      back();
    } else if (e.key === "?" && !e.ctrlKey && !e.altKey && !e.metaKey) {
      const tag = (e.target as HTMLElement | null)?.tagName ?? "";
      if (!["INPUT", "TEXTAREA", "SELECT"].includes(tag)) {
        e.preventDefault();
        setHelpOpen(true);
      }
    }
  });

  if (bootError)
    return (
      <div className="flex h-full items-center justify-center p-10 text-center">
        <div className="glass max-w-md rounded-lg p-8">
          <h1 className="text-lg font-semibold text-ink">{t("Không khởi động được giao diện")}</h1>
          <p className="mt-2 text-base text-ink-2">{bootError}</p>
          {hasBridge() && (
            <Button className="mt-4" onClick={() => location.reload()}>
              {t("Thử lại")}
            </Button>
          )}
        </div>
      </div>
    );
  if (!ready)
    return (
      <div className="flex h-full items-center justify-center">
        <div className="canvas-glow" />
        <Spinner className="size-6" label={t("Đang mở Wroom")} />
      </div>
    );

  const onboarding = r.name === "onboarding";
  let view: React.ReactNode;
  switch (r.name) {
    case "onboarding":
      view = <Onboarding />;
      break;
    case "queue":
      view = <Queue />;
      break;
    case "batches":
      view = <BatchList />;
      break;
    case "batchNew":
      view = <BatchEditor />;
      break;
    case "batch":
      view = <BatchRoute id={r.id} />;
      break;
    case "library":
      view = <Library />;
      break;
    case "accounts":
      view = <Accounts />;
      break;
    case "settings":
      view = <Settings />;
      break;
    case "guide":
      view = <Guide slug={r.slug} />;
      break;
    case "employees":
      view = <Employees />;
      break;
    case "agent":
      view = <Studio agent />;
      break;
    case "mission":
      view = <Mission />;
      break;
    case "goals":
      view = <Goals />;
      break;
    case "spaces":
      view = <Spaces initialId={r.id} />;
      break;
    case "ideas":
      view = <Ideas />;
      break;
    case "automations":
      view = <Automations />;
      break;
    case "connectors":
      view = <Connectors initialTab={r.tab} />;
      break;
    case "activity":
      view = <Activity initialTab={r.tab} />;
      break;
    case "diagnostics":
      view = <Diagnostics />;
      break;
    default:
      view = <Studio />;
  }

  return (
    <Fragment key={lang}>
    <div className="relative flex h-full">
      <a href="#main" className="sr-only focus:not-sr-only focus:fixed focus:left-3 focus:top-3 focus:z-[100] focus:rounded-[10px] focus:bg-surface focus:px-3 focus:py-2 focus:text-sm focus:text-ink focus:shadow-lg">{t("Aller au contenu principal")}</a>
      <div className="canvas-glow" aria-hidden />
      <TitleBar />
      <CommandPalette />
      {!onboarding && <Sidebar collapsed={width < 1280} />}
      <main className="relative z-10 flex min-w-0 flex-1 flex-col pt-11" id="main">
        <SystemBanners />
        {/* Lost engine: data stays visible but dimmed and inert, so no write can be attempted (spec §2.6, AC-APP-05). */}
        <div className={cx("screen-enter min-h-0 flex-1", !connected && "pointer-events-none opacity-60")} inert={!connected} aria-busy={!connected}>
          <Suspense fallback={<div className="flex h-full items-center justify-center"><Spinner className="size-6" label={t("Chargement de l'écran…")} /></div>}>
            {view}
          </Suspense>
        </div>
      </main>
      <div inert={!connected} className="contents">
        <Suspense fallback={null}>
          <ChainDrawer />
          <JobDrawer />
          <Lightbox />
          <ExtendSheet />
        </Suspense>
      </div>
      <Toasts />
      <ComputerApprovalDialog />
      <ChatCompareDialog />
      <Dialog open={helpOpen} onClose={() => setHelpOpen(false)} title={t("Raccourcis clavier et accessibilité")} width={560} footer={<Button onClick={() => setHelpOpen(false)}>{t("Fermer")}</Button>}>
        <div className="flex flex-col gap-3 text-sm">
          <div className="grid grid-cols-[160px_1fr] gap-x-3 gap-y-2">
            <kbd className="font-mono text-xs text-ink">Ctrl+K</kbd><span>{t("Palette de commandes et recherche globale")}</span>
            <kbd className="font-mono text-xs text-ink">Ctrl+N</kbd><span>{t("Nouvelle conversation dans le Studio")}</span>
            <kbd className="font-mono text-xs text-ink">Ctrl+1 … Ctrl+8</kbd><span>{t("Navigation rapide entre les écrans principaux")}</span>
            <kbd className="font-mono text-xs text-ink">Alt+←</kbd><span>{t("Revenir à l'écran précédent")}</span>
            <kbd className="font-mono text-xs text-ink">Ctrl+F</kbd><span>{t("Rechercher dans la Bibliothèque")}</span>
            <kbd className="font-mono text-xs text-ink">Entrée / Maj+Entrée</kbd><span>{t("Envoyer / nouvelle ligne dans le composeur")}</span>
            <kbd className="font-mono text-xs text-ink">Échap</kbd><span>{t("Fermer la fenêtre modale active")}</span>
            <kbd className="font-mono text-xs text-ink">?</kbd><span>{t("Afficher cette aide")}</span>
          </div>
          <p className="text-xs text-ink-2">{t("Taille du texte et contraste élevé sont réglables dans Réglages › Général. Le lien « Aller au contenu principal » est le premier focus clavier.")}</p>
        </div>
      </Dialog>
      <Confirm
        open={!!confirmQuit}
        title={t("Thoát khi còn lượt đang chạy?")}
        body={t("Còn {running} lượt đang tạo. Lượt đã gửi sẽ được đối soát khi mở lại app; lượt chưa gửi vẫn nằm trong hàng chờ.", { running: confirmQuit?.running ?? 0 })}
        confirmLabel={t("Thoát")}
        cancelLabel={t("Tiếp tục chạy")}
        danger
        busy={quitting}
        onCancel={() => setState({ confirmQuit: null })}
        onConfirm={async () => {
          setQuitting(true);
          await call("app.quit", { force: true }).catch(() => undefined);
        }}
      />
    </div>
    </Fragment>
  );
}
