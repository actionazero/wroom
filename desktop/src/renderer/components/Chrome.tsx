import { Activity, AlertTriangle, BookOpen, Brain, CheckCircle2, Clock3, Gauge, HardDrive, Home, IdCard, Images, Info, Layers, LayoutDashboard, Lightbulb, Minus, Plug, PlugZap, RefreshCw, ScrollText, Search, Settings as SettingsIcon, Square, Target, Users, Workflow, X, type LucideIcon } from "lucide-react";
import { useEffect, useState } from "react";
import { formatBytes, formatNumber } from "@shared/format";
import logo from "../assets/logo.png";
import { call } from "../lib/api";
import { NAV, navigate, useRoute } from "../lib/router";
import { dismissToast, pushToast, setState, useUi } from "../lib/store";
import { accountStatus, cx } from "../lib/ui";
import { Avatar } from "./Avatar";
import { LanguageSwitch, LanguageToggle } from "./LanguageSwitch";
import { SidebarCredit } from "./MakerCredit";
import { Dialog, useOverlays } from "./Overlay";
import { Button, IconButton } from "./ui";
import { useUpdateDot } from "../screens/SettingsUpdate";
import { t, tc } from "@shared/i18n";
import { setPendingAgentSession } from "../lib/agentBridge";

/** By route, not by position: an item can be added anywhere in the list without shifting the others' icons. */
const NAV_ICON: Record<(typeof NAV)[number]["route"], LucideIcon> = {
  "/studio": Home,
  "/mission": Activity,
  "/queue": Clock3,
  "/batch": Layers,
  "/library": Images,
  "/accounts": Users,
  "/employees": IdCard,
  "/goals": Target,
  "/spaces": LayoutDashboard,
  "/ideas": Lightbulb,
  "/automations": Workflow,
  "/connectors": PlugZap,
  "/activity": ScrollText,
  "/diagnostics": Gauge,
  "/settings/general": SettingsIcon,
  "/guide": BookOpen,
};

interface GlobalSearchHit { kind: string; ref: string; title: string; snippet: string }
interface PaletteCommand { id: string; label: string; subtitle?: string; run: () => void | Promise<void> }

export function CommandPalette() {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<GlobalSearchHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [active, setActive] = useState(0);
  const connected = useUi((s) => s.connected);

  useEffect(() => {
    const openPalette = () => {
      setOpen(true);
      setQuery("");
      setHits([]);
      setActive(0);
    };
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        openPalette();
      }
    };
    window.addEventListener("wroom:command-palette", openPalette);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("wroom:command-palette", openPalette);
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  useEffect(() => {
    if (!open) return;
    const q = query.trim();
    if (q.length < 2) {
      setHits([]);
      setLoading(false);
      return;
    }
    let live = true;
    const timer = setTimeout(() => {
      setLoading(true);
      call<{ items: GlobalSearchHit[] }>("search.global", { query: q, limit: 25 }, { quiet: true })
        .then((r) => { if (live) setHits(r.items ?? []); }, () => { if (live) setHits([]); })
        .finally(() => { if (live) setLoading(false); });
    }, 200);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [open, query]);

  const commands: PaletteCommand[] = [
    { id: "new-chat", label: t("Nouvelle conversation"), subtitle: t("Ouvrir l'agent"), run: () => { navigate("/agent"); } },
    { id: "memory", label: t("Mémoire"), subtitle: t("Voir et gérer ce que Wroom a mémorisé"), run: () => { navigate("/settings/memory"); } },
    ...NAV.map((n) => ({ id: `nav:${n.route}`, label: tc("nav", n.label), subtitle: t("Aller à {route}", { route: n.route }), run: () => navigate(n.route) })),
    { id: "backup", label: t("Créer une sauvegarde"), subtitle: t("Archive complète chiffrée si mot de passe défini"), run: async () => { await call("agent.backupCreate"); pushToast({ tone: "ok", title: t("Sauvegarde complète créée") }, 3500); } },
    { id: "audit-verify", label: t("Vérifier l'intégrité de l'audit"), run: async () => { const r = await call<{ ok: boolean; checked: number }>("agent.auditVerify"); pushToast({ tone: r.ok ? "ok" : "danger", title: r.ok ? t("Journal d'audit intègre ({count} entrées)", { count: r.checked }) : t("Chaîne d'audit invalide") }, 4000); } },
    { id: "audit-checkpoint", label: t("Créer un point d'ancrage d'audit"), run: async () => { const r = await call<{ path: string }>("agent.auditCheckpoint"); pushToast({ tone: "ok", title: t("Point d'ancrage d'audit créé"), body: r.path }, 5000); } },
    { id: "usage-csv", label: t("Exporter l'usage CSV"), run: async () => { const r = await call<{ path: string }>("usage.export", { days: 30, format: "csv" }); pushToast({ tone: "ok", title: t("Usage exporté ({format})", { format: "CSV" }), body: r.path }, 5000); } },
  ];

  const q = query.trim().toLowerCase();
  const filteredCommands = commands.filter((c) => !q || `${c.label} ${c.subtitle ?? ""}`.toLowerCase().includes(q));
  const total = filteredCommands.length + hits.length;

  const openHit = (hit: GlobalSearchHit) => {
    setOpen(false);
    if (hit.kind === "session" || hit.kind === "message") {
      setPendingAgentSession(hit.ref);
      navigate("/agent");
    } else if (hit.kind === "space") {
      navigate(`/spaces/${encodeURIComponent(hit.ref)}`);
    } else if (hit.kind === "goal") {
      navigate("/goals");
    } else if (hit.kind === "workflow") {
      navigate("/automations");
    } else if (hit.kind === "memory") {
      navigate("/settings/memory");
    } else if (hit.kind === "connector") {
      navigate("/connectors");
    } else if (hit.kind === "audit") {
      navigate("/activity");
    } else {
      navigate("/studio");
    }
  };

  const execute = (index: number) => {
    if (index < filteredCommands.length) {
      const cmd = filteredCommands[index];
      setOpen(false);
      void Promise.resolve(cmd.run()).catch(() => undefined);
    } else {
      const hit = hits[index - filteredCommands.length];
      if (hit) openHit(hit);
    }
  };

  const onInputKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((i) => (total ? (i + 1) % total : 0));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((i) => (total ? (i - 1 + total) % total : 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (total) execute(active);
    }
  };

  return (
    <Dialog open={open} onClose={() => setOpen(false)} title={t("Recherche globale")} width={640}>
      <div className="flex flex-col gap-3">
        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-ink-3" aria-hidden />
          <input
            autoFocus
            value={query}
            onChange={(e) => { setQuery(e.target.value); setActive(0); }}
            onKeyDown={onInputKey}
            placeholder={t("Rechercher conversations, souvenirs, espaces, audit…")}
            aria-label={t("Recherche globale")}
            aria-controls="command-palette-list"
            aria-activedescendant={total ? `palette-item-${active}` : undefined}
            className="h-10 w-full rounded-[12px] border border-line-strong bg-surface pl-9 pr-3 text-base text-ink focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
          />
        </div>
        <p className="text-xs text-ink-3">{t("Tapez pour filtrer les commandes et rechercher dans Wroom. Entrée exécute, Échap ferme.")}</p>
        {loading && <p className="text-sm text-ink-3">{t("Recherche…")}</p>}
        {!loading && query.trim().length >= 2 && hits.length === 0 && filteredCommands.length === 0 && <p className="text-sm text-ink-3">{t("Aucun résultat.")}</p>}
        <div id="command-palette-list" role="listbox" aria-label={t("Commandes et résultats")} className="flex max-h-[440px] flex-col gap-1.5 overflow-y-auto">
          {filteredCommands.length > 0 && <div className="px-1 text-[11px] font-semibold uppercase tracking-wide text-ink-3">{t("Commandes")}</div>}
          {filteredCommands.map((cmd, i) => (
            <button
              key={cmd.id}
              id={`palette-item-${i}`}
              type="button"
              role="option"
              aria-selected={active === i}
              disabled={!connected && cmd.id !== "usage-csv" && !cmd.id.startsWith("nav:")}
              onMouseEnter={() => setActive(i)}
              onClick={() => execute(i)}
              className={cx("flex items-center justify-between gap-3 rounded-[12px] border px-3 py-2 text-left", active === i ? "border-accent/60 bg-surface" : "border-line/60 bg-surface/60 hover:bg-surface")}
            >
              <span className="text-sm font-medium text-ink">{cmd.label}</span>
              {cmd.subtitle && <span className="truncate text-xs text-ink-3">{cmd.subtitle}</span>}
            </button>
          ))}
          {hits.length > 0 && <div className="mt-1 px-1 text-[11px] font-semibold uppercase tracking-wide text-ink-3">{t("Résultats")}</div>}
          {hits.map((hit, j) => {
            const i = filteredCommands.length + j;
            return (
              <button
                key={`${hit.kind}-${hit.ref}-${j}`}
                id={`palette-item-${i}`}
                type="button"
                role="option"
                aria-selected={active === i}
                onMouseEnter={() => setActive(i)}
                onClick={() => execute(i)}
                className={cx("rounded-[12px] border px-3 py-2 text-left", active === i ? "border-accent/60 bg-surface" : "border-line/60 bg-surface/60 hover:bg-surface")}
              >
                <div className="flex items-center gap-2 text-sm">
                  <span className="rounded-full bg-ink/6 px-2 py-0.5 text-[11px] font-medium text-ink-2">{hit.kind}</span>
                  <span className="truncate font-medium text-ink">{hit.title || hit.ref}</span>
                </div>
                {hit.snippet && <p className="mt-1 line-clamp-2 text-xs text-ink-2">{hit.snippet}</p>}
              </button>
            );
          })}
        </div>
      </div>
    </Dialog>
  );
}

export function TitleBar() {
  const winBtn = "flex w-11 items-center justify-center text-ink-2 transition-colors hover:bg-ink/6 hover:text-ink focus:outline-none";
  return (
    <div className="drag pointer-events-auto fixed inset-x-0 top-0 z-30 flex h-11 items-center justify-end" aria-hidden>
      {window.muse?.platform !== "darwin" && (
        <div className="no-drag pointer-events-auto flex h-full items-stretch">
          <button type="button" tabIndex={-1} aria-label={t("Thu nhỏ")} onClick={() => void call("win.minimize", {}, { quiet: true }).catch(() => undefined)} className={winBtn}>
            <Minus className="size-4" aria-hidden />
          </button>
          <button type="button" tabIndex={-1} aria-label={t("Phóng to")} onClick={() => void call("win.maximize", {}, { quiet: true }).catch(() => undefined)} className={winBtn}>
            <Square className="size-3.5" aria-hidden />
          </button>
          <button type="button" tabIndex={-1} aria-label={t("Đóng")} onClick={() => void call("win.close", {}, { quiet: true }).catch(() => undefined)} className={cx(winBtn, "hover:bg-danger hover:text-white")}>
            <X className="size-4" aria-hidden />
          </button>
        </div>
      )}
    </div>
  );
}

export function Sidebar({ collapsed }: { collapsed: boolean }) {
  const r = useRoute();
  const counts = useUi((s) => s.snap?.counts);
  const engine = useUi((s) => s.snap?.engine);
  const connected = useUi((s) => s.connected);
  const updateDot = useUpdateDot();
  const pendingApproval = useUi((s) => !!s.approval);
  // An employee that has work waiting but no account to do it on is the one thing here that needs the person.
  const staffDot = useUi((s) => (s.snap?.employees ?? []).some((e) => e.openTasks > 0 && (e.status === "needs_account" || e.accountTrouble !== null)));
  const active = (route: string) => r.path === route || (route === "/studio" && r.name === "agent") || r.path.startsWith(route.replace("/general", "") + "/") || (route === "/settings/general" && r.path.startsWith("/settings"));
  return (
    <nav aria-label={t("Điều hướng chính")} className={cx("glass relative z-20 m-3 mr-0 flex shrink-0 flex-col overflow-hidden rounded-[22px] pt-3 transition-[width] duration-200", collapsed ? "w-[72px] items-center" : "w-[264px]")}>
      <div className={cx("drag flex h-12 items-center gap-2.5", collapsed ? "justify-center" : "px-5")}>
        <img src={logo} alt="" width={30} height={30} className="size-[30px] rounded-[10px] shadow-sm ring-1 ring-line" />
        {!collapsed && (
          <span className="flex flex-col leading-none">
            <span className="text-md font-semibold tracking-tight text-ink">Wroom</span>
            <span className="mt-0.5 text-[10px] font-medium uppercase tracking-[0.14em] text-ink-3">Studio local</span>
          </span>
        )}
      </div>
      <div className={cx("mb-1", collapsed ? "px-2" : "px-3")}>
        <button
          type="button"
          onClick={() => window.dispatchEvent(new CustomEvent("wroom:command-palette"))}
          aria-label={t("Recherche globale")}
          title={t("Recherche globale (Ctrl+K)")}
          className={cx("flex h-9 w-full items-center gap-2 rounded-[12px] border border-line bg-ink/[0.035] text-sm text-ink-2 transition-colors hover:border-line-strong hover:bg-ink/8 hover:text-ink", collapsed ? "justify-center px-0" : "px-3")}
        >
          <Search className="size-4 shrink-0" aria-hidden />
          {!collapsed && <span className="flex-1 text-left">{t("Recherche globale")}</span>}
          {!collapsed && <span className="font-mono text-[10px] text-ink-3">Ctrl+K</span>}
        </button>
      </div>
      <ul className={cx("mt-3 flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto", collapsed ? "items-center px-2" : "px-3")}>
        {NAV.map((n) => {
          const Icon = NAV_ICON[n.route];
          const on = active(n.route);
          const badge = n.route === "/queue" && counts && counts.unfinished > 0 ? counts.unfinished : 0;
          const dot = n.route === "/queue" && counts && (counts.review > 0 || counts.failedUnseen > 0);
          return (
            <li key={n.route} className={collapsed ? "" : "w-full"}>
              <button
                type="button"
                onClick={() => navigate(n.route)}
                aria-current={on ? "page" : undefined}
                aria-label={collapsed ? tc("nav", n.label) : undefined}
                aria-keyshortcuts={n.key ? `Control+${n.key}` : undefined}
                title={collapsed ? `${tc("nav", n.label)}${n.key ? ` (Ctrl+${n.key})` : ""}` : n.key ? `Ctrl+${n.key}` : undefined}
                className={cx(
                  "relative flex h-11 items-center gap-3 rounded-[14px] text-base transition-all duration-150",
                  collapsed ? "w-11 justify-center" : "w-full px-3.5",
                  on
                    ? "bg-gradient-to-r from-accent/15 via-surface to-surface font-semibold text-ink shadow-sm ring-1 ring-line"
                    : "text-ink-2 hover:bg-surface/60 hover:text-ink",
                )}
              >
                {on && !collapsed && <span className="absolute left-0 top-1/2 h-5 w-[3px] -translate-y-1/2 rounded-r-full bg-accent" aria-hidden />}
                <Icon className={cx("size-[19px] shrink-0", on && "text-accent-ink")} aria-hidden />
                {!collapsed && <span className="flex-1 text-left">{tc("nav", n.label)}</span>}
                {badge > 0 && !collapsed && (
                  <span className="min-w-6 rounded-full bg-ink/8 px-2 py-0.5 text-center text-xs font-semibold text-ink" aria-label={t("{badge} lượt chưa xong", { badge })}>
                    {badge > 999 ? "999+" : formatNumber(badge)}
                  </span>
                )}
                {dot && <span className={cx("rounded-full bg-attention", collapsed ? "absolute right-1.5 top-1.5 size-2" : "size-2")} aria-label={t("Có lượt cần anh xem")} />}
                {n.route === "/mission" && pendingApproval && <span className={cx("rounded-full bg-attention", collapsed ? "absolute right-1.5 top-1.5 size-2" : "size-2")} aria-label={t("Approbation en attente")} />}
                {n.route === "/employees" && staffDot && <span className={cx("rounded-full bg-attention", collapsed ? "absolute right-1.5 top-1.5 size-2" : "size-2")} aria-label={t("Có nhân viên đang chờ tài khoản")} />}
                {n.route.startsWith("/settings") && updateDot && <span className={cx("rounded-full bg-accent", collapsed ? "absolute right-1.5 top-1.5 size-2" : "size-2")} aria-label={t("Có bản mới")} />}
              </button>
            </li>
          );
        })}
      </ul>
      <div className={cx("mt-5 h-px bg-line", collapsed ? "mx-3 w-10" : "mx-5")} />
      {(!connected || engine?.diskState !== "ok") && (
        <div className={cx("m-3 rounded-md bg-attention-soft p-2.5 text-sm text-ink", collapsed && "p-2")} role="status">
          {!connected ? (
            <span className="flex items-center gap-2">
              <Plug className="size-4 shrink-0 text-attention-ink" aria-hidden />
              {!collapsed && t("Đang kết nối lại…")}
            </span>
          ) : (
            <span className="flex items-center gap-2">
              <HardDrive className="size-4 shrink-0 text-attention-ink" aria-hidden />
              {!collapsed && t("Ổ đĩa còn {diskFreeBytes}", { diskFreeBytes: formatBytes(engine?.diskFreeBytes ?? 0) })}
            </span>
          )}
        </div>
      )}
      {collapsed ? (
        <div className="flex justify-center pb-3 pt-1">
          <LanguageToggle origin="sidebar" />
        </div>
      ) : (
        <div className="px-5 pb-3 pt-2">
          <LanguageSwitch origin="sidebar" compact />
        </div>
      )}
      <SidebarCredit collapsed={collapsed} />
    </nav>
  );
}

/** S10 — system banners: lost engine connection, disk low, recovered jobs. */
export function SystemBanners() {
  const engine = useUi((s) => s.snap?.engine);
  const connected = useUi((s) => s.connected);
  const recovered = useUi((s) => s.snap?.recovered);
  const [hideDisk, setHideDisk] = useState(false);
  const items: React.ReactNode[] = [];
  if (!connected)
    items.push(
      <Banner key="conn" tone="danger" icon={<Plug className="size-4" />} title={t("Đang kết nối lại…")} body={t("Bộ máy chạy nền không trả lời. Các lượt vẫn được lưu an toàn trên máy; tạm khoá thao tác cho đến khi nối lại.")}>
        <Button size="sm" variant="secondary" icon={<RefreshCw className="size-3.5" />} onClick={() => location.reload()}>
          {t("Tải lại giao diện")}
        </Button>
      </Banner>,
    );
  if (engine && engine.diskState !== "ok" && !hideDisk)
    items.push(
      <Banner key="disk" tone={engine.diskState === "paused" ? "danger" : "attention"} icon={<HardDrive className="size-4" />} title={engine.diskState === "paused" ? t("Ổ đĩa gần đầy — đã tạm dừng tải về") : t("Ổ đĩa sắp đầy")} body={t("Còn {diskFreeBytes} trống ở thư mục thư viện.", { diskFreeBytes: formatBytes(engine.diskFreeBytes ?? 0) })}>
        <Button size="sm" variant="secondary" onClick={() => navigate("/settings/general")}>
          {t("Mở Cài đặt")}
        </Button>
        {engine.diskState === "warn" && (
          <IconButton label={t("Ẩn")} size="sm" onClick={() => setHideDisk(true)}>
            <X className="size-4" />
          </IconButton>
        )}
      </Banner>,
    );
  if (recovered && (recovered.recovered > 0 || recovered.review > 0))
    items.push(
      <Banner key="rec" tone="info" icon={<CheckCircle2 className="size-4" />} title={t("Đã khôi phục {recovered} lượt{value}", { recovered: formatNumber(recovered.recovered), value: recovered.review ? t(" · {review} cần xem", { review: formatNumber(recovered.review) }) : "" })} body={t("Hàng chờ được giữ nguyên từ lần mở trước.")}>
        {recovered.review > 0 && (
          <Button size="sm" variant="secondary" onClick={() => navigate("/queue?f=review")}>
            {t("Xem")}
          </Button>
        )}
        <IconButton
          label={t("Ẩn")}
          size="sm"
          onClick={() => {
            void call("app.dismissRecovered");
            setState((s) => ({ snap: s.snap ? { ...s.snap, recovered: null } : s.snap }));
          }}
        >
          <X className="size-4" />
        </IconButton>
      </Banner>,
    );
  if (!items.length) return null;
  return <div className="flex flex-col gap-2 px-8 pt-3">{items}</div>;
}

function Banner({ tone, icon, title, body, children }: { tone: "danger" | "attention" | "info"; icon: React.ReactNode; title: string; body?: string; children?: React.ReactNode }) {
  return (
    <div role={tone === "danger" ? "alert" : "status"} className={cx("glass-card flex items-center gap-3 rounded-md px-4 py-2.5", tone === "danger" ? "border-l-4 border-l-danger" : tone === "attention" ? "border-l-4 border-l-attention" : "border-l-4 border-l-accent")}>
      <span className={cx("shrink-0", tone === "danger" ? "text-danger-ink" : tone === "attention" ? "text-attention-ink" : "text-accent-ink")}>{icon}</span>
      <div className="min-w-0 flex-1">
        <div className="text-base font-medium text-ink">{title}</div>
        {body && <div className="text-sm text-ink-2">{body}</div>}
      </div>
      <div className="flex shrink-0 items-center gap-1.5">{children}</div>
    </div>
  );
}

export function Toasts() {
  const toasts = useUi((s) => s.toasts);
  const live = useUi((s) => s.live);
  useUi((s) => s.snap?.settings.language); // notices on screen are worded again when the language changes
  const overlays = useOverlays();
  return (
    <>
      <div aria-live="polite" className="sr-only">
        {live}
      </div>
      {/* Never over an overlay's buttons: beneath a modal's scrim; top-left (empty canvas / page header) beside a right panel. */}
      {/* Bottom-right sits above the Studio composer (its height is published as --composer-clear) so the send button stays reachable. */}
      <div data-toasts className={cx("pointer-events-none fixed flex w-[360px] flex-col gap-2", overlays.modal ? "z-40" : "z-[70]", overlays.side && !overlays.modal ? "left-5 top-5" : "right-5 bottom-[calc(var(--composer-clear,0px)+20px)]")}>
        {toasts.map((item) => (
          <div key={item.id} role={item.tone === "danger" ? "alert" : "status"} className="glass-strong pointer-events-auto flex items-start gap-3 rounded-md px-4 py-3">
            <span className={cx("mt-0.5 shrink-0", item.tone === "ok" ? "text-ok-ink" : item.tone === "danger" ? "text-danger-ink" : item.tone === "attention" ? "text-attention-ink" : "text-accent-ink")}>
              {item.tone === "ok" ? <CheckCircle2 className="size-4" /> : item.tone === "info" ? <Info className="size-4" /> : <AlertTriangle className="size-4" />}
            </span>
            <div className="min-w-0 flex-1">
              <div className="text-base font-medium text-ink">{item.vi ? t(item.vi.title) : item.title}</div>
              {(item.vi ? item.vi.body : item.body) && <div className="mt-0.5 text-sm text-ink-2">{item.vi ? t(item.vi.body) : item.body}</div>}
              {(item.route || item.action) && (
                <button
                  type="button"
                  className="mt-1.5 text-sm font-semibold text-accent-ink hover:underline"
                  onClick={() => {
                    if (item.action) item.action.run();
                    else if (item.route) navigate(item.route);
                    dismissToast(item.id);
                  }}
                >
                  {item.action?.label ?? t("Mở")}
                </button>
              )}
            </div>
            <IconButton label={t("Đóng thông báo")} size="sm" className="-mr-2 -mt-1" onClick={() => dismissToast(item.id)}>
              <X className="size-3.5" />
            </IconButton>
          </div>
        ))}
      </div>
    </>
  );
}
