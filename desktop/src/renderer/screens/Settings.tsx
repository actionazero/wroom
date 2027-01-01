import { AlertTriangle, Bell, Brain, Cable, Copy, FileArchive, FolderOpen, Gauge, Info, ListOrdered, MoreHorizontal, MousePointerClick, Network, Plug, RefreshCw, Shield, SlidersHorizontal, Trash2, Upload, Unlink } from "lucide-react";
import { useEffect, useState } from "react";
import { BRAND } from "@shared/brand";
import { formatBytes, formatDateTime, formatLatency, formatNumber } from "@shared/format";
import type { Settings as SettingsT } from "@shared/types";
import type { SecretStore } from "@shared/platform";
import { Avatar } from "../components/Avatar";
import { Band } from "../components/EmployeeBits";
import { Confirm, Menu } from "../components/Overlay";
import { Button, Empty, IconButton, Pill, SectionTitle, Segmented, Spinner, Stepper, Switch } from "../components/ui";
import { act, call } from "../lib/api";
import { IS_LINUX, IS_MAC, IS_WINDOWS } from "../lib/platform";
import { navigate, useRoute } from "../lib/router";
import { pushToast, useUi } from "../lib/store";
import { cx } from "../lib/ui";
import { ApiSettings } from "./SettingsApi";
import { ComputerSettings } from "./SettingsComputer";
import { MemorySettings } from "./Memory";
import { UpdateCard } from "./SettingsUpdate";
import { LanguageSwitch } from "../components/LanguageSwitch";
import { MakerCard } from "../components/MakerCredit";
import { t } from "@shared/i18n";

// S08 proxy pool · S09 other settings (general, queue, notifications, security, diagnostics, about).

const TABS = [
  { key: "general", label: "Chung", icon: SlidersHorizontal },
  { key: "memory", label: "Mémoire", icon: Brain },
  { key: "queue", label: "Hàng chờ", icon: ListOrdered },
  { key: "notifications", label: "Thông báo", icon: Bell },
  { key: "api", label: "API & agent", icon: Plug },
  { key: "computer", label: "Computer Use", icon: MousePointerClick },
  { key: "security", label: "Bảo mật", icon: Shield },
  { key: "diagnostics", label: "Chẩn đoán", icon: Gauge },
  { key: "about", label: "Giới thiệu", icon: Info },
];

async function setSetting<K extends keyof SettingsT>(key: K, value: SettingsT[K]) {
  await act("settings.set", { key, value });
}

export function Settings() {
  const r = useRoute();
  const tab = r.name === "settings" ? r.tab : "general";
  return (
    <div className="flex h-full flex-col px-8 pt-6">
      <SectionTitle>{t("Cài đặt")}</SectionTitle>
      <div className="mt-5 flex min-h-0 flex-1 gap-6 pb-5">
        <nav aria-label={t("Mục cài đặt")} className="w-[200px] shrink-0">
          <ul className="flex flex-col gap-1">
            {TABS.map((item) => (
              <li key={item.key}>
                <button type="button" aria-current={tab === item.key ? "page" : undefined} onClick={() => navigate(`/settings/${item.key}`)} className={cx("flex h-10 w-full items-center gap-2.5 rounded-[12px] px-3 text-base", tab === item.key ? "bg-surface font-semibold text-ink shadow-sm" : "text-ink-2 hover:bg-surface/60 hover:text-ink")}>
                  <item.icon className="size-4" aria-hidden />
                  <span className="flex-1 text-left">{t(item.label)}</span>
                </button>
              </li>
            ))}
          </ul>
        </nav>
        <div className="scroll-area min-w-0 flex-1">
          {tab === "memory" ? <MemorySettings /> : tab === "queue" ? <QueueSettings /> : tab === "notifications" ? <NotifySettings /> : tab === "api" ? <ApiSettings /> : tab === "computer" ? <ComputerSettings /> : tab === "security" ? <SecuritySettings /> : tab === "diagnostics" ? <Diagnostics /> : tab === "about" ? <About /> : <General />}
        </div>
      </div>
    </div>
  );
}

function Card({ title, children, sub }: { title: string; sub?: string; children: React.ReactNode }) {
  return (
    <section className="glass-card mb-4 rounded-lg p-5">
      <h2 className="text-md font-semibold text-ink">{title}</h2>
      {sub && <p className="mt-1 text-sm text-ink-2">{sub}</p>}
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

function General() {
  const s = useUi((x) => x.snap?.settings);
  const engine = useUi((x) => x.snap?.engine);
  const [uiScale, setUiScaleState] = useState(() => localStorage.getItem("wroom.uiScale") || "100");
  const [highContrast, setHighContrast] = useState(() => localStorage.getItem("wroom.contrast") === "high");
  const applyPrefs = (scale: string, contrast: boolean) => {
    setUiScaleState(scale);
    setHighContrast(contrast);
    localStorage.setItem("wroom.uiScale", scale);
    localStorage.setItem("wroom.contrast", contrast ? "high" : "normal");
    window.dispatchEvent(new Event("wroom:ui-prefs"));
  };
  if (!s || !engine) return null;
  // R21: three choices. Until the user picks one, the machine default is shown as the selected choice.
  const machineDefault = engine.gpuCompositing ? "full" : "light";
  const chosen = s.displayMode === "auto" ? machineDefault : s.displayMode;
  const label = { full: t("Kính đầy đủ"), light: t("Kính nhẹ"), solid: t("Nền đặc") } as const;
  const autoNote = engine.gpuCompositing
    ? t("Đang theo mặc định của máy: có GPU tăng tốc nên dùng Kính đầy đủ.")
    : t("Đang theo mặc định của máy: không có GPU tăng tốc (như máy chủ ảo) nên dùng Kính nhẹ để cuộn mượt.");
  const effective = !engine.osTransparency ? t("Nền đặc (Windows đang tắt hiệu ứng trong suốt)") : label[chosen];
  return (
    <>
      <Card title={t("Ngôn ngữ")} sub={t("Đổi là có hiệu lực ngay trên mọi màn, thông báo và menu khay; lưu cho lần mở sau.")}>
        <LanguageSwitch origin="settings" size="md" />
      </Card>
      <Card title={t("Thư viện")} sub={t("Ảnh và video tải về được lưu thẳng vào thư mục này, chia theo tháng và theo lô.")}>
        <div className="flex flex-wrap items-center gap-3">
          <code className="min-w-0 flex-1 truncate rounded-[10px] bg-ink/5 px-3 py-2 font-mono text-xs text-ink" data-selectable title={s.libraryDir}>
            {s.libraryDir}
          </code>
          <Button size="sm" icon={<FolderOpen className="size-4" />} onClick={() => void act("settings.pickLibraryDir", {}, t("Đã đổi thư mục thư viện"))}>
            {t("Đổi thư mục")}
          </Button>
        </div>
        <p className="text-sm text-ink-2">{t("Đổi thư mục chỉ áp dụng cho tệp mới; tệp cũ giữ nguyên chỗ. Còn trống {diskFreeBytes}.", { diskFreeBytes: formatBytes(engine.diskFreeBytes ?? 0) })}</p>
      </Card>
      <Card title={t("Thème")} sub={t("Choisissez l'apparence de Wroom ou suivez le réglage du système.")}>
        <Segmented
          label={t("Thème de l'interface")}
          value={s.theme ?? "system"}
          onChange={(v) => void setSetting("theme", v)}
          options={[
            { value: "system", label: t("Système") },
            { value: "light", label: t("Clair") },
            { value: "dark", label: t("Sombre") },
          ]}
        />
      </Card>
      <Card title={t("Hiển thị")} sub={t("Đang dùng: {effective}", { effective })}>
        <Segmented
          label={t("Chế độ kính")}
          value={chosen}
          onChange={(v) => void setSetting("displayMode", v)}
          options={[
            { value: "full", label: label.full },
            { value: "light", label: label.light },
            { value: "solid", label: label.solid },
          ]}
        />
        <p className="text-sm text-ink-2">
          {!IS_WINDOWS
            ? t("{value} Máy bật “Giảm chuyển động” thì avatar đứng yên.", { value: s.displayMode === "auto" ? autoNote : t("Lựa chọn này được giữ cho các lần mở sau.") })
            : t("{value} Windows bật “Giảm chuyển động” thì avatar đứng yên.", { value: s.displayMode === "auto" ? autoNote : t("Windows tắt “Hiệu ứng trong suốt” thì luôn dùng Nền đặc; bật lại sẽ về lựa chọn này.") })}
        </p>
      </Card>
      <Card title={t("Accessibilité et confort visuel")} sub={t("Ces préférences sont enregistrées sur cet appareil et s'appliquent immédiatement.")}>
        <Row label={t("Taille du texte de l'interface")} hint={t("Agrandit toute l'interface sans casser la mise en page (100 % à 130 %).")}>
          <select aria-label={t("Taille du texte de l'interface")} value={uiScale} onChange={(e) => applyPrefs(e.target.value, highContrast)} className="h-10 rounded-[12px] border border-line-strong bg-surface px-3 text-base text-ink">
            <option value="100">100 %</option><option value="110">110 %</option><option value="120">120 %</option><option value="130">130 %</option>
          </select>
        </Row>
        <Row label={t("Contraste élevé")} hint={t("Renforce les bordures, textes secondaires et couleurs d'accent pour une meilleure lisibilité.")}>
          <Switch label={t("Contraste élevé")} checked={highContrast} onChange={(v) => applyPrefs(uiScale, v)} />
        </Row>
      </Card>
      <Card title={t("Khởi động")}>
        <Row
          label={IS_WINDOWS ? t("Mở Wroom khi đăng nhập Windows") : t("Mở Wroom khi đăng nhập máy")}
          hint={IS_LINUX ? t("Mở ẩn cửa sổ và tiếp tục hàng chờ. Màn hình không có khay hệ thống thì chạy lại wroom để hiện cửa sổ.") : IS_MAC ? t("Mở khi anh đăng nhập máy và tiếp tục hàng chờ. Chưa được kiểm trên máy Mac.") : t("Mở thu nhỏ dưới khay, tiếp tục hàng chờ.")}
        >
          <Switch label={IS_WINDOWS ? t("Mở khi đăng nhập Windows") : t("Mở khi đăng nhập máy")} checked={s.launchAtLogin} onChange={(v) => void setSetting("launchAtLogin", v)} />
        </Row>
      </Card>
    </>
  );
}

function QueueSettings() {
  const s = useUi((x) => x.snap?.settings);
  if (!s) return null;
  return (
    <Card title={t("Tâches simultanées")} sub={t("Les tâches sont exécutées en arrière-plan par le moteur Wroom ; les résultats arrivent dans la File d'attente et la Bibliothèque.")}>
      <Row label={t("Tâches simultanées")} hint={t("Nombre maximum de générations exécutées en même temps (1–8).")}>
        <Stepper label={t("Tâches simultanées")} value={Math.min(8, Math.max(1, s.globalConcurrency))} onChange={(v) => void setSetting("globalConcurrency", v)} min={1} max={8} step={1} />
      </Row>
    </Card>
  );
}

function NotifySettings() {
  const s = useUi((x) => x.snap?.settings);
  if (!s) return null;
  return (
    <Card title={IS_WINDOWS ? t("Thông báo Windows") : t("Thông báo của máy")} sub={t("Soyez prévenu à la fin d'une génération ou en cas d'échec.")}>
      <Row label={IS_WINDOWS ? t("Hiện thông báo Windows") : t("Hiện thông báo của máy")} hint={t("Khi tắt, thông báo vẫn hiện trong app.")}>
        <Switch label={IS_WINDOWS ? t("Thông báo Windows") : t("Thông báo của máy")} checked={s.notifications} onChange={(v) => void setSetting("notifications", v)} />
      </Row>
    </Card>
  );
}

const KEY_STORE_NAME: Record<string, string> = { gnome_libsecret: "GNOME Keyring", kwallet: "KWallet", kwallet5: "KWallet", kwallet6: "KWallet", keychain: "Keychain" };

/** One line for the list: what protects the saved secrets on this machine. */
function secretLine(store: SecretStore | undefined): string {
  if (store?.level === "os") return t("Les clés API sont conservées dans le trousseau système de votre session ({backend}) ; seul ce compte utilisateur peut les lire.", { backend: KEY_STORE_NAME[store.backend] ?? store.backend });
  return t("Les clés API sont enregistrées dans un fichier local lisible uniquement par ce compte utilisateur (trousseau système indisponible).");
}

/** Said plainly when this machine has no keyring, or cannot open the secrets it saved. */
function SecretStoreNotice({ store }: { store: SecretStore | undefined }) {
  if (!store || (store.level === "os" && !store.unreadable)) return null;
  return (
    <div className="mb-4 flex flex-col gap-3" data-testid="secret-store-notice">
      {store.level === "plain" && (
        <Band tone="attention" icon={<AlertTriangle className="size-4 text-attention-ink" aria-hidden />}>
          <span className="font-semibold">{t("Le trousseau système est indisponible : les clés API sont enregistrées dans un fichier local lisible uniquement par ce compte utilisateur.")}</span>
        </Band>
      )}
      {store.unreadable > 0 && (
        <Band tone="danger" icon={<AlertTriangle className="size-4 text-danger-ink" aria-hidden />}>
          {t("Certaines clés enregistrées n'ont pas pu être relues dans cette session. Rouvrez votre session ou ressaisissez les clés API dans Fournisseurs.")}
        </Band>
      )}
    </div>
  );
}

function SecuritySettings() {
  const store = useUi((x) => x.snap?.engine?.secretStore);
  return (
    <>
      <SecretStoreNotice store={store} />
      <Card title={t("Dữ liệu nằm trên máy này")} sub={t("Không có máy chủ hay tài khoản Wroom nào cả.")}>
        <ul className="list-disc space-y-1.5 pl-5 text-sm text-ink-2">
          <li>{secretLine(store)}</li>
          <li>{t("Toutes vos données restent sur cet ordinateur : Wroom n'a pas de compte en ligne.")}</li>
          <li>{t("Les clés API des fournisseurs sont conservées dans le trousseau système de votre session.")}</li>
          <li>{t("Les clés API créées pour les agents sont stockées uniquement sous forme de hachage et révocables à tout moment.")}</li>
          <li>{t("Les échanges avec les fournisseurs passent par votre connexion réseau ; Wroom n'envoie rien d'autre.")}</li>
          <li>{t("Les diagnostics exportés ne contiennent pas vos clés API.")}</li>
        </ul>
        <div>
          <Button size="sm" icon={<FolderOpen className="size-4" />} onClick={() => void act("settings.openDataDir")}>
            {t("Mở thư mục dữ liệu")}
          </Button>
        </div>
      </Card>
    </>
  );
}

function Diagnostics() {
  const engine = useUi((x) => x.snap?.engine);
  const [busy, setBusy] = useState(false);
  return (
    <>
      <Card title={t("Gói chẩn đoán")} sub={t("Génère un fichier ZIP avec l'état de Wroom et les journaux, sans les clés API.")}>
        <div>
          <Button
            icon={<FileArchive className="size-4" />}
            loading={busy}
            onClick={async () => {
              setBusy(true);
              const r = await act<{ path: string; bytes: number } | null>("diagnostics.export");
              setBusy(false);
              if (r) pushToast({ tone: "ok", title: t("Đã xuất gói chẩn đoán"), body: `${r.path} · ${formatBytes(r.bytes)}` }, 6000);
            }}
          >
            {t("Xuất gói chẩn đoán (.zip)")}
          </Button>
        </div>
      </Card>
      {engine && (
        <Card title={t("Tình trạng bộ máy")}>
          <dl className="grid grid-cols-[200px_1fr] gap-y-2 text-sm">
            <dt className="text-ink-2">{t("Phiên bản")}</dt>
            <dd className="font-mono text-xs leading-5 text-ink">{engine.version}</dd>
            <dt className="text-ink-2">{t("Tăng tốc đồ hoạ")}</dt>
            <dd className="text-ink">{engine.gpuCompositing ? t("Có") : t("Không (dùng Kính nhẹ)")}</dd>
            <dt className="text-ink-2">{t("Hiệu ứng trong suốt")}</dt>
            <dd className="text-ink">{engine.osTransparency ? t("Bật") : t("Tắt")}</dd>
            <dt className="text-ink-2">{t("Ổ đĩa thư viện")}</dt>
            <dd className="text-ink">{engine.diskFreeBytes !== null ? t("Còn {diskFreeBytes}", { diskFreeBytes: formatBytes(engine.diskFreeBytes) }) : t("Không đọc được")}</dd>
          </dl>
        </Card>
      )}
    </>
  );
}

/** Linux has no installer that swaps the app in place: a new archive is extracted beside the old one and registered. */
/** The macOS build is installed by its own script: the same three steps bring a new build in, data untouched. */
function MacManualUpdate() {
  return (
    <details className="group border-t border-line pt-4">
      <summary className="cursor-pointer select-none text-base text-ink marker:text-ink-3">{t("Cập nhật bản macOS (zip)")}</summary>
      <div className="mt-3 flex flex-col gap-3">
        <p className="text-sm leading-relaxed text-ink-2">{t("Bản macOS chưa tự cài bản mới: tải gói zip mới rồi chạy lại tệp cài. Dữ liệu, tài khoản và thư viện nằm ngoài app nên được giữ nguyên.")}</p>
        <ol className="list-decimal space-y-1.5 pl-5 text-sm text-ink-2">
          <li>{t("Tải tệp Wroom-…-mac-arm64.zip mới, chạy shasum -a 256 với tệp zip rồi so kết quả với SHA-256 trên trang Tải về. Tệp .sha256 là tuỳ chọn, có trên GitHub Releases.")}</li>
          <li>{t("Giải nén rồi mở “Install Wroom.command”: tệp cài yêu cầu Wroom đang chạy thoát, chép bản mới vào chỗ bản cũ rồi mở lại.")}</li>
          <li>{t("Nếu macOS chặn tệp cài vì chưa ký số: vào Cài đặt hệ thống › Quyền riêng tư & Bảo mật rồi bấm “Vẫn mở”.")}</li>
        </ol>
      </div>
    </details>
  );
}

function LinuxManualUpdate() {
  const cmd = "tar -xzf Wroom-*-linux-x64.tar.gz && cd Wroom-*-linux-x64 && ./install.sh";
  return (
    <details className="group border-t border-line pt-4">
      <summary className="cursor-pointer select-none text-base text-ink marker:text-ink-3">{t("Cập nhật bản Linux (tar.gz)")}</summary>
      <div className="mt-3 flex flex-col gap-3">
        <p className="text-sm leading-relaxed text-ink-2">{t("Bản Linux chưa tự cài bản mới: tải gói mới về rồi đăng ký nó thay cho bản cũ. Dữ liệu, tài khoản và thư viện nằm ngoài thư mục app nên được giữ nguyên.")}</p>
        <ol className="list-decimal space-y-1.5 pl-5 text-sm text-ink-2">
          <li>{t("Tải tệp Wroom-…-linux-x64.tar.gz mới cùng tệp .sha256, rồi kiểm bằng lệnh sha256sum -c với tệp .sha256 đó.")}</li>
          <li>{t("Thoát Wroom: chạy ./wroom --quit, hoặc chọn Thoát ở biểu tượng khay.")}</li>
          <li>{t("Chạy lệnh dưới trong thư mục chứa tệp vừa tải: gói được giải nén ra thư mục mới, lối tắt trong menu và lệnh wroom trỏ sang bản mới.")}</li>
        </ol>
        <div className="flex items-center gap-2">
          <code className="min-w-0 flex-1 truncate rounded-[10px] bg-ink/5 px-3 py-2 font-mono text-xs text-ink" data-selectable>
            {cmd}
          </code>
          <IconButton
            label={t("Chép lệnh")}
            size="sm"
            onClick={() => {
              void navigator.clipboard.writeText(cmd);
              pushToast({ tone: "ok", title: t("Đã chép lệnh") }, 2500);
            }}
          >
            <Copy className="size-4" />
          </IconButton>
        </div>
      </div>
    </details>
  );
}

function About() {
  const engine = useUi((x) => x.snap?.engine);
  return (
    <>
      <Card title={BRAND.name} sub={IS_LINUX ? t("Phiên bản {version} · bản Linux thử nghiệm", { version: engine?.version ?? "" }) : IS_MAC ? t("Phiên bản {version} · bản macOS thử nghiệm, chưa ký số", { version: engine?.version ?? "" }) : t("Phiên bản {version} · bản cài thử nghiệm, chưa ký số", { version: engine?.version ?? "" })}>
        <p className="text-sm font-medium text-ink-2">{t("Passerelle IA locale — Ollama, OpenRouter, DeepSeek, NVIDIA")}</p>
        <p className="text-sm leading-relaxed text-ink-2">{t("Générez des images et des vidéos, discutez avec vos IA et faites travailler des employés IA — avec vos propres fournisseurs, sans compte externe imposé.")}</p>
      </Card>
      <MakerCard />
      <UpdateCard />
      <Card title={t("Logiciels libres et crédits")} sub={t("Wroom est construit avec des composants open source.")}>
        <ul className="space-y-1.5 text-sm text-ink-2">
          {[
            ["Tauri", "MIT / Apache-2.0"],
            ["Rust", "MIT / Apache-2.0"],
            ["React", "MIT"],
            ["Tailwind CSS", "MIT"],
            ["Lucide", "ISC"],
            ["axum", "MIT"],
            ["reqwest", "MIT / Apache-2.0"],
            ["Ollama", "MIT"],
            ["FFmpeg", "LGPL / GPL"],
          ].map(([name, license]) => (
            <li key={name}>
              <span className="font-medium text-ink">{name}</span> <span className="font-mono text-xs text-ink-3">({license})</span>
            </li>
          ))}
        </ul>
        <p className="text-sm text-ink-2">{t("Licences : voir le fichier LICENSE du projet.")}</p>
      </Card>
    </>
  );
}

