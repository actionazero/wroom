import { museExtendEligibility } from "@shared/museExtend";
import { useVirtualizer } from "@tanstack/react-virtual";
import { AlertTriangle, Archive, ArrowRightToLine, Captions, ChevronLeft, ChevronRight, Columns2, Copy, Download, ExternalLink, Film, FlipHorizontal, FlipVertical, FolderOpen, FolderPlus, Heart, Image as ImageIcon, Images, Info, Layers, Music, Play, RefreshCw, RotateCw, Scissors, Search, ShieldCheck, SlidersHorizontal, Tag, Trash2, Wand2, X } from "lucide-react";
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { formatBytes, formatDateTime, formatElapsed, formatNumber, formatTime } from "@shared/format";
import type { Asset, Batch, JobKind, Page } from "@shared/types";
import { Confirm, Dialog, Menu, useLayer, useOverlayPresence } from "../components/Overlay";
import { Button, Empty, IconButton, SectionTitle, SitePill, Spinner } from "../components/ui";
import { act, call } from "../lib/api";
import { useDebounced, useFocusTrap, useHotkey, useWindowWidth } from "../lib/hooks";
import { IS_WINDOWS } from "../lib/platform";
import { navigate } from "../lib/router";
import { onEntity, pushToast, setState, useUi } from "../lib/store";
import { assetUrl, cx, thumbUrl } from "../lib/ui";
import { useAsReference } from "./JobCard";
import { Lineage, openExtend } from "./Extend";
import { t } from "@shared/i18n";

// S06 library grid (virtualized rows) + S06b lightbox. Files live on disk; the app only indexes them (R13).

const memory: { kind: JobKind | "all"; batchId: string; account: string; collection: string; tag: string; fav: boolean; search: string; scroll: number } = { kind: "all", batchId: "", account: "", collection: "", tag: "", fav: false, search: "", scroll: 0 };

type AudioLine = { path: string; volume: number; fadeInS: number; fadeOutS: number };

/** Parses timeline audio lines: `uploads/music.mp3 | volume=0.8 | fadeIn=1 | fadeOut=2`. */
function parseAudioLines(input: string): AudioLine[] {
  return input
    .split(/\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .slice(0, 8)
    .map((line) => {
      const parts = line.split("|").map((x) => x.trim());
      const path = parts[0] ?? "";
      let volume = 1;
      let fadeInS = 0;
      let fadeOutS = 0;
      for (const opt of parts.slice(1)) {
        const [rawKey, rawVal] = opt.split("=");
        const key = (rawKey ?? "").trim().toLowerCase();
        const val = Number((rawVal ?? "").trim().replace(",", "."));
        if (!Number.isFinite(val)) continue;
        if (key === "volume" || key === "vol") volume = Math.max(0, Math.min(2, val));
        else if (key === "fadein" || key === "fade-in" || key === "in" || key === "entree" || key === "entrée") fadeInS = Math.max(0, val);
        else if (key === "fadeout" || key === "fade-out" || key === "out" || key === "sortie") fadeOutS = Math.max(0, val);
      }
      return { path, volume, fadeInS, fadeOutS };
    })
    .filter((x) => x.path.length > 0);
}

export function Library() {
  const [kind, setKind] = useState<JobKind | "all">(memory.kind);
  const [batchId, setBatchId] = useState(memory.batchId);
  const [account, setAccount] = useState(memory.account);
  const [collection, setCollection] = useState(memory.collection);
  const [tag, setTag] = useState(memory.tag);
  const [fav, setFav] = useState(memory.fav);
  const [search, setSearch] = useState(memory.search);
  const q = useDebounced(search, 250);
  const [items, setItems] = useState<Asset[]>([]);
  const [total, setTotal] = useState(0);
  const [cursor, setCursor] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [facets, setFacets] = useState<{ batches: { id: string; name: string }[]; accounts: string[]; collections?: { id: string; name: string; count?: number }[]; tags?: { tag: string; count: number }[] }>({ batches: [], accounts: [], collections: [], tags: [] });
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [confirmTrash, setConfirmTrash] = useState<string[] | null>(null);
  const [rescanning, setRescanning] = useState(false);
  const [collectionDialog, setCollectionDialog] = useState(false);
  const [newCollection, setNewCollection] = useState("");
  const [bulkTag, setBulkTag] = useState<string | null>(null);
  const [compareIds, setCompareIds] = useState<string[]>([]);
  const [dupOpen, setDupOpen] = useState(false);
  const [dups, setDups] = useState<{ groups: { sha256: string; count: number; items: Asset[] }[]; duplicateCount: number } | null>(null);
  const [busyZip, setBusyZip] = useState(false);
  const [batchOpen, setBatchOpen] = useState(false);
  const [batchWidth, setBatchWidth] = useState("");
  const [batchHeight, setBatchHeight] = useState("");
  const [batchFormat, setBatchFormat] = useState("keep");
  const [batchQuality, setBatchQuality] = useState("90");
  const [busyBatch, setBusyBatch] = useState(false);
  const [compareAssets, setCompareAssets] = useState<Asset[]>([]);
  const req = useRef(0);
  const parent = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const width = useWindowWidth();
  const batches = useUi((s) => s.snap?.batches ?? []);
  const caps = useUi((s) => s.snap?.capabilities);

  useEffect(() => {
    Object.assign(memory, { kind, batchId, account, collection, tag, fav, search });
  }, [kind, batchId, account, collection, tag, fav, search]);

  // S06-chain: a Kéo dài chain is one tile (its newest output) with “Chuỗi · n bản”.
  const filter = useMemo(() => ({ kind: kind === "all" ? undefined : kind, batchId: batchId || undefined, accountAlias: account || undefined, collectionId: collection || undefined, tag: tag || undefined, favorite: fav || undefined, search: q || undefined, collapseChains: true }), [kind, batchId, account, collection, tag, fav, q]);
  const matches = useCallback(
    (a: Asset) => !a.trashedAt && a.kind !== "file" && (!filter.kind || a.kind === filter.kind) && (!filter.batchId || (filter.batchId === "__standalone" ? a.batchId === null : a.batchId === filter.batchId)) && (!filter.accountAlias || a.accountAlias === filter.accountAlias) && (!filter.collectionId || (filter.collectionId === "__none" ? !a.collectionId : a.collectionId === filter.collectionId)) && (!filter.tag || (a.tags ?? []).some((x) => x.toLowerCase() === filter.tag?.toLowerCase())) && (!filter.favorite || a.favorite) && (!filter.search || a.prompt.toLowerCase().includes(filter.search.toLowerCase())),
    [filter],
  );

  const load = useCallback(
    async (more: boolean, cur: number | null) => {
      const id = ++req.current;
      setLoading(true);
      try {
        const page = await call<Page<Asset>>("library.query", { ...filter, cursor: more ? cur : null, limit: 240 }, { quiet: true });
        if (id !== req.current) return;
        setItems((prev) => (more ? [...prev, ...page.items] : page.items));
        setCursor(page.nextCursor);
        setTotal(page.total);
      } finally {
        if (id === req.current) setLoading(false);
      }
    },
    [filter],
  );
  useEffect(() => {
    void load(false, null);
    setSelected(new Set());
  }, [load]);
  useEffect(() => {
    void call<typeof facets>("library.facets", {}, { quiet: true }).then(setFacets, () => undefined);
  }, [total]);
  useEffect(
    () =>
      onEntity((type, p) => {
        if (type === "collections") { void load(false, null); return; }
        if (type !== "asset") return;
        const a = p as Asset;
        setItems((prev) => {
          const i = prev.findIndex((x) => x.id === a.id);
          if (i >= 0) {
            if (!matches(a)) {
              setTotal((prev) => prev - 1);
              return prev.filter((x) => x.id !== a.id);
            }
            const n = prev.slice();
            n[i] = a;
            return n;
          }
          if (!matches(a)) return prev;
          // A new output of a chain replaces that chain's tile instead of adding a second one.
          const same = a.chainId ? prev.find((x) => x.chainId === a.chainId) : undefined;
          if (same) return [{ ...a, chainCount: (same.chainCount ?? 1) + 1 }, ...prev.filter((x) => x.chainId !== a.chainId)];
          setTotal((prev) => prev + 1);
          return [a, ...prev];
        });
      }),
    [matches],
  );

  useHotkey((e) => {
    const tag = (e.target as HTMLElement)?.tagName;
    if (e.ctrlKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      searchRef.current?.focus();
    } else if (e.key === "Delete" && selected.size && tag !== "INPUT" && tag !== "TEXTAREA") {
      setConfirmTrash([...selected]);
    } else if (e.key === " " && selected.size === 1 && tag !== "INPUT" && tag !== "TEXTAREA" && tag !== "BUTTON") {
      e.preventDefault();
      setState({ lightbox: { assetId: [...selected][0], ids: items.map((x) => x.id) } });
    }
  });

  const cols = width < 1100 ? 3 : width < 1440 ? 4 : 5;
  const rowCount = Math.ceil(items.length / cols);
  const gridW = (parent.current?.clientWidth ?? width - 400) - 4;
  const cell = Math.floor((gridW - (cols - 1) * 12) / cols);
  const v = useVirtualizer({ count: rowCount, getScrollElement: () => parent.current, estimateSize: () => cell + 12, overscan: 4 });
  useEffect(() => v.measure(), [cell, v]);
  const vRows = v.getVirtualItems();
  useEffect(() => {
    const last = vRows[vRows.length - 1];
    if (last && last.index >= rowCount - 6 && cursor !== null && !loading) void load(true, cursor);
  }, [vRows, rowCount, cursor, loading, load]);

  const ids = items.map((x) => x.id);
  const selAssets = items.filter((a) => selected.has(a.id));
  const selectedImages = selAssets.filter((a) => a.kind === "image" && !a.missing);
  const allImages = selAssets.length > 0 && selAssets.every((a) => a.kind === "image" && !a.missing);
  const runBatchEdit = async () => {
    if (!selectedImages.length || busyBatch) return;
    setBusyBatch(true);
    try {
      const r = await call<{ assets: Asset[]; failed: { assetId: string; error: string }[] }>("image.batchEdit", {
        assetIds: selectedImages.map((a) => a.id),
        width: batchWidth.trim() ? Number(batchWidth) : undefined,
        height: batchHeight.trim() ? Number(batchHeight) : undefined,
        format: batchFormat === "keep" ? undefined : batchFormat,
        quality: Number(batchQuality) || 90,
      });
      setBatchOpen(false);
      setSelected(new Set());
      const failed = r.failed?.length ?? 0;
      pushToast({
        tone: failed ? "attention" : "ok",
        title: failed ? t("{ok} image(s) traitée(s), {failed} en échec", { ok: r.assets?.length ?? 0, failed }) : t("{count} image(s) traitée(s) par lot", { count: r.assets?.length ?? 0 }),
      }, 4000);
      void load(false, null);
    } catch {
      /* toast */
    } finally {
      setBusyBatch(false);
    }
  };
  // AC-LIB-06: say exactly what to change instead of a silent disabled button.
  const videoBlock = selAssets.some((a) => a.kind === "video") ? t("Bỏ chọn video") : selAssets.some((a) => a.missing) ? t("Bỏ chọn tệp không còn trên máy") : caps && !caps["video.reference"] ? t("Muse chưa hỗ trợ video từ ảnh") : null;
  const videoFromImages = async () => {
    const b = await call<Batch>("batch.fromAssets", { assetIds: [...selected] }).catch(() => null);
    if (b) navigate(`/batch/${b.id}`);
  };
  const toggle = (id: string, e?: React.MouseEvent) => {
    setSelected((s) => {
      const n = new Set(s);
      if (e?.shiftKey && s.size) {
        const lastId = [...s][s.size - 1];
        const a = ids.indexOf(lastId);
        const b = ids.indexOf(id);
        for (let i = Math.min(a, b); i <= Math.max(a, b); i++) n.add(ids[i]);
      } else if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  };

  const openCompare = async () => {
    const ids = [...selected].slice(0, 2);
    const loaded: Asset[] = [];
    for (const id of ids) {
      const a = await call<Asset | null>("library.get", { assetId: id }, { quiet: true });
      if (a) loaded.push(a);
    }
    setCompareIds(ids);
    setCompareAssets(loaded);
  };
  const exportZip = async () => {
    setBusyZip(true);
    try {
      const r = await call<{ path: string; count: number; bytes: number }>("library.exportZip", { assetIds: [...selected] });
      pushToast({ tone: "ok", title: t("{count} média(s) exporté(s) en ZIP", { count: r.count }), body: r.path }, 6000);
    } catch {
      /* toast */
    } finally {
      setBusyZip(false);
    }
  };
  const moveToCollection = async (collectionId: string) => {
    await call("library.setMeta", { assetIds: [...selected], collectionId: collectionId || null }, { quiet: true }).catch(() => undefined);
    pushToast({ tone: "ok", title: t("Collection mise à jour") }, 2500);
    void load(false, null);
    void call<typeof facets>("library.facets", {}, { quiet: true }).then(setFacets, () => undefined);
  };
  const loadDuplicates = async () => {
    setDupOpen(true);
    setDups(null);
    const r = await call<{ groups: { sha256: string; count: number; items: Asset[] }[]; duplicateCount: number }>("library.duplicates", {}, { quiet: true }).catch(() => null);
    setDups(r ?? { groups: [], duplicateCount: 0 });
  };
  const cleanDuplicates = async () => {
    if (!dups) return;
    const trashIds = dups.groups.flatMap((g) => g.items.slice(1).map((a) => a.id));
    if (!trashIds.length) return;
    await call("library.trash", { assetIds: trashIds }).catch(() => undefined);
    pushToast({ tone: "ok", title: t("{count} doublon(s) déplacé(s) dans la corbeille", { count: trashIds.length }) }, 4000);
    void loadDuplicates();
    void load(false, null);
  };
  const createCollection = async () => {
    if (!newCollection.trim()) return;
    await call("library.collectionSave", { name: newCollection.trim() }).catch(() => undefined);
    setNewCollection("");
    void call<typeof facets>("library.facets", {}, { quiet: true }).then(setFacets, () => undefined);
  };
  const deleteCollection = async (id: string) => {
    await call("library.collectionDelete", { id }).catch(() => undefined);
    if (collection === id) setCollection("");
    void call<typeof facets>("library.facets", {}, { quiet: true }).then(setFacets, () => undefined);
    void load(false, null);
  };
  const applyBulkTag = async () => {
    if (bulkTag === null) return;
    const tagValue = bulkTag.trim().toLowerCase();
    if (!tagValue) { setBulkTag(null); return; }
    const sel = items.filter((a) => selected.has(a.id));
    for (const a of sel) {
      const next = Array.from(new Set([...(a.tags ?? []), tagValue]));
      await call("library.setMeta", { assetIds: [a.id], tags: next }, { quiet: true }).catch(() => undefined);
    }
    setBulkTag(null);
    pushToast({ tone: "ok", title: t("Tag ajouté à la sélection") }, 2500);
    void load(false, null);
    void call<typeof facets>("library.facets", {}, { quiet: true }).then(setFacets, () => undefined);
  };

  return (
    <div className="flex h-full flex-col px-8 pt-6">
      <SectionTitle
        sub={t("{total} tác phẩm", { total: formatNumber(total) })}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw className={cx("size-4", rescanning && "animate-spin")} />}
            onClick={async () => {
              setRescanning(true);
              const r = await call<{ missing: number; restored: number }>("library.rescan").catch(() => null);
              setRescanning(false);
              if (r) pushToast({ tone: "ok", title: t("Đã quét lại thư viện"), body: t("{missing} tệp không còn · {restored} tệp tìm lại được", { missing: r.missing, restored: r.restored }) }, 4000);
              void load(false, null);
            }}
          >
            {t("Quét lại")}
          </Button>
        }
      >
        {t("Thư viện")}
      </SectionTitle>
      <div className="mt-5 flex flex-wrap items-center gap-2">
        <div className="inline-flex h-9 items-center rounded-full bg-ink/5 p-1" role="radiogroup" aria-label={t("Loại")}>
          {(
            [
              ["all", t("Tất cả")],
              ["image", t("Ảnh")],
              ["video", t("Video")],
            ] as const
          ).map(([k, l]) => (
            <button key={k} type="button" role="radio" aria-checked={kind === k} onClick={() => setKind(k)} className={cx("h-full rounded-full px-3 text-sm font-medium", kind === k ? "bg-surface text-ink shadow-sm" : "text-ink-2 hover:text-ink")}>
              {l}
            </button>
          ))}
        </div>
        <Menu
          label={t("Lọc theo lô")}
          width={280}
          items={[{ label: t("Mọi lô"), checked: !batchId, onSelect: () => setBatchId("") }, { label: t("Lượt lẻ (Studio)"), checked: batchId === "__standalone", onSelect: () => setBatchId("__standalone") }, ...facets.batches.map((b) => ({ label: b.name, checked: batchId === b.id, onSelect: () => setBatchId(b.id) }))]}
          trigger={(p) => (
            <Button size="sm" {...p}>
              {batchId === "__standalone" ? t("Lượt lẻ") : batchId ? batches.find((b) => b.id === batchId)?.name ?? facets.batches.find((b) => b.id === batchId)?.name ?? t("Lô") : t("Mọi lô")}
            </Button>
          )}
        />
        <Menu
          label={t("Lọc theo tài khoản")}
          items={[{ label: t("Mọi tài khoản"), checked: !account, onSelect: () => setAccount("") }, ...facets.accounts.map((a) => ({ label: a, checked: account === a, onSelect: () => setAccount(a) }))]}
          trigger={(p) => (
            <Button size="sm" {...p}>
              {account || t("Mọi tài khoản")}
            </Button>
          )}
        />
        <Menu
          label={t("Filtrer par collection")}
          width={260}
          items={[
            { label: t("Toutes les collections"), checked: !collection, onSelect: () => setCollection("") },
            { label: t("Sans collection"), checked: collection === "__none", onSelect: () => setCollection("__none") },
            ...(facets.collections ?? []).map((c) => ({ label: `${c.name}${c.count != null ? ` (${c.count})` : ""}`, checked: collection === c.id, onSelect: () => setCollection(c.id) })),
            { label: "", separator: true },
            { label: t("Gérer les collections…"), onSelect: () => setCollectionDialog(true) },
          ]}
          trigger={(p) => <Button size="sm" {...p}>{collection === "__none" ? t("Sans collection") : (facets.collections ?? []).find((c) => c.id === collection)?.name ?? t("Collections")}</Button>}
        />
        <Menu
          label={t("Filtrer par tag")}
          width={240}
          items={[
            { label: t("Tous les tags"), checked: !tag, onSelect: () => setTag("") },
            ...(facets.tags ?? []).map((x) => ({ label: `#${x.tag} (${x.count})`, checked: tag === x.tag, onSelect: () => setTag(x.tag) })),
          ]}
          trigger={(p) => <Button size="sm" {...p}>{tag ? `#${tag}` : t("Tags")}</Button>}
        />
        <Button size="sm" variant="ghost" icon={<Columns2 className="size-4" />} onClick={() => void loadDuplicates()}>{t("Doublons")}</Button>
        <Button size="sm" variant={fav ? "primary" : "secondary"} icon={<Heart className="size-4" fill={fav ? "currentColor" : "none"} />} onClick={() => setFav((f) => !f)} aria-pressed={fav}>
          {t("Yêu thích")}
        </Button>
        <div className="relative ml-auto w-[280px]">
          <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-ink-3" aria-hidden />
          <input ref={searchRef} value={search} onChange={(e) => setSearch(e.target.value)} placeholder={t("Tìm theo prompt (Ctrl+F)")} aria-label={t("Tìm theo prompt")} className="glass-card h-9 w-full rounded-full pl-9 pr-3 text-sm text-ink placeholder:text-ink-3 focus:outline-none" />
        </div>
      </div>
      <div
        ref={parent}
        className="scroll-area relative mt-4 min-h-0 flex-1 pb-24"
        onScroll={(e) => {
          memory.scroll = e.currentTarget.scrollTop;
        }}
      >
        {items.length === 0 && !loading ? (
          <Empty icon={<Images className="size-6" />} title={total === 0 && !q && kind === "all" && !batchId && !fav ? t("Chưa có tác phẩm nào") : t("Không có tác phẩm khớp bộ lọc")} body={total === 0 && !q ? t("Tạo tác phẩm đầu tiên ở Studio — ảnh và video tải về sẽ hiện ở đây.") : undefined} action={<Button variant="primary" onClick={() => navigate("/studio")}>{t("Mở Studio")}</Button>} />
        ) : (
          <div style={{ height: v.getTotalSize(), position: "relative" }}>
            {vRows.map((vr) => (
              <div key={vr.index} className="absolute inset-x-0 flex gap-3" style={{ top: vr.start, height: cell }}>
                {items.slice(vr.index * cols, vr.index * cols + cols).map((a) => {
                  const sel = selected.has(a.id);
                  return (
                    <div key={a.id} className={cx("group relative overflow-hidden rounded-[16px] bg-canvas-deep ring-1 transition-all duration-200 hover:shadow-lg", sel ? "ring-2 ring-accent" : "ring-line hover:ring-line-strong")} style={{ width: cell, height: cell }}>
                      <button type="button" className="block size-full" onClick={(e) => (e.ctrlKey || e.shiftKey || selected.size ? toggle(a.id, e) : setState({ lightbox: { assetId: a.id, ids } }))} aria-label={`${a.kind === "video" ? t("Video") : t("Ảnh")}: ${a.prompt.slice(0, 80)}`}>
                        {a.missing ? (
                          <span className="flex size-full flex-col items-center justify-center gap-2 text-sm text-ink-2">
                            <AlertTriangle className="size-5 text-attention-ink" />{" "}{t("Không tìm thấy file")}
                          </span>
                        ) : (
                          <img src={thumbUrl(a.id)} alt="" loading="lazy" decoding="async" draggable={false} className="size-full object-cover transition-transform duration-300 group-hover:scale-[1.03]" />
                        )}
                      </button>
                      {a.kind === "video" && !a.missing && (
                        <span className="pointer-events-none absolute bottom-2 left-2 flex items-center gap-1 rounded-md bg-ink/70 px-1.5 py-0.5 text-xs text-on-ink">
                          <Play className="size-3" fill="currentColor" /> {a.durationMs ? formatElapsed(a.durationMs).replace(" s", "s") : ""}
                        </span>
                      )}
                      {a.favorite && <Heart className="pointer-events-none absolute right-2 top-2 size-4 text-danger-ink" fill="currentColor" aria-label={t("Yêu thích")} />}
                      {a.chainId && (
                        <span className={cx("pointer-events-none absolute bottom-2 right-2 flex items-center gap-1 rounded-md bg-ink/70 px-1.5 py-0.5 text-xs text-on-ink")}>
                          <Layers className="size-3" aria-hidden />{" "}{t("Chuỗi · {chainCount} bản", { chainCount: formatNumber(a.chainCount ?? 1) })}
                        </span>
                      )}
                      <label className={cx("absolute left-2 top-2 flex size-6 items-center justify-center rounded-full bg-surface/90 shadow transition-opacity", sel || selected.size ? "opacity-100" : "opacity-0 group-hover:opacity-100 focus-within:opacity-100")}>
                        <input type="checkbox" checked={sel} onChange={() => toggle(a.id)} aria-label={t("Chọn")} className="size-3.5 accent-[var(--color-accent)]" />
                      </label>
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
        )}
        {loading && (
          <div className="flex justify-center py-4">
            <Spinner label={t("Đang tải")} />
          </div>
        )}
      </div>
      {selected.size > 0 && (
        <div className="glass-strong fixed bottom-6 left-1/2 z-30 flex -translate-x-1/2 items-center gap-2 rounded-full px-4 py-2" role="toolbar" aria-label={t("Thao tác đã chọn")}>
          <span className="whitespace-nowrap px-1 text-sm font-medium text-ink">{t("Đã chọn {selectedCount}", { selectedCount: formatNumber(selected.size) })}</span>
          <Button size="sm" icon={<Film className="size-4" />} disabled={!allImages || !!videoBlock} aria-describedby={videoBlock ? "lib-video-block" : undefined} title={videoBlock ?? t("Mở lô nháp, mỗi ảnh một dòng")} onClick={() => void videoFromImages()}>
            {t("Tạo video")}
          </Button>
          {videoBlock && (
            <span id="lib-video-block" className="whitespace-nowrap text-sm text-ink-2">
              {videoBlock}
            </span>
          )}
          <Button
            size="sm"
            variant="secondary"
            icon={<Images className="size-4" />}
            disabled={!selectedImages.length}
            title={t("Redimensionner, convertir ou compresser toutes les images sélectionnées")}
            onClick={() => setBatchOpen(true)}
          >
            {t("Traiter par lot ({count})", { count: selectedImages.length })}
          </Button>
          <Button size="sm" variant="ghost" icon={<Columns2 className="size-4" />} disabled={selected.size < 2} onClick={() => void openCompare()}>
            {t("Comparer")}
          </Button>
          <Button size="sm" variant="ghost" icon={<Download className="size-4" />} loading={busyZip} onClick={() => void exportZip()}>
            {t("Exporter ZIP")}
          </Button>
          <Menu
            label={t("Déplacer vers une collection")}
            width={230}
            items={[
              { label: t("Sans collection"), onSelect: () => void moveToCollection("") },
              ...(facets.collections ?? []).map((c) => ({ label: c.name, onSelect: () => void moveToCollection(c.id) })),
            ]}
            trigger={(p) => <Button size="sm" variant="ghost" icon={<FolderPlus className="size-4" />} {...p}>{t("Collection")}</Button>}
          />
          <Button size="sm" variant="ghost" icon={<Tag className="size-4" />} onClick={() => setBulkTag("")}>
            {t("Tag")}
          </Button>
          <Button size="sm" icon={<Trash2 className="size-4" />} onClick={() => setConfirmTrash([...selected])}>
            {t("Thùng rác")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setSelected(new Set())}>
            {t("Bỏ chọn")}
          </Button>
        </div>
      )}
      {batchOpen && (
        <Dialog
          open
          onClose={() => setBatchOpen(false)}
          title={t("Traitement d'images par lot")}
          width={520}
          footer={<><Button variant="ghost" onClick={() => setBatchOpen(false)} disabled={busyBatch}>{t("Annuler")}</Button><Button variant="primary" loading={busyBatch} disabled={!selectedImages.length} onClick={() => void runBatchEdit()}>{t("Traiter {count} image(s)", { count: selectedImages.length })}</Button></>}
        >
          <div className="flex flex-col gap-3 text-sm">
            <p className="text-ink-2">{t("Les images sélectionnées sont redimensionnées (proportions conservées), converties et compressées dans la Bibliothèque sans modifier les originaux.")}</p>
            <div className="grid grid-cols-2 gap-3">
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Largeur max (px)")}<input type="number" min={1} max={16384} value={batchWidth} onChange={(e) => setBatchWidth(e.target.value)} placeholder="auto" className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Hauteur max (px)")}<input type="number" min={1} max={16384} value={batchHeight} onChange={(e) => setBatchHeight(e.target.value)} placeholder="auto" className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Format de sortie")}
                <select value={batchFormat} onChange={(e) => setBatchFormat(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                  <option value="keep">{t("Conserver le format")}</option><option value="png">PNG</option><option value="jpeg">JPEG</option><option value="webp">WebP</option>
                </select>
              </label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Qualité (10–100)")}<input type="number" min={10} max={100} value={batchQuality} onChange={(e) => setBatchQuality(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
            </div>
            <p className="text-xs text-ink-3">{t("Laissez largeur et hauteur vides pour conserver les dimensions d'origine.")}</p>
          </div>
        </Dialog>
      )}
      {collectionDialog && (
        <Dialog open onClose={() => setCollectionDialog(false)} title={t("Collections")} width={480} footer={<Button onClick={() => setCollectionDialog(false)}>{t("Fermer")}</Button>}>
          <div className="flex flex-col gap-3 text-sm">
            <div className="flex items-center gap-2">
              <input value={newCollection} onChange={(e) => setNewCollection(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") void createCollection(); }} placeholder={t("Nom de la nouvelle collection")} aria-label={t("Nom de la nouvelle collection")} className="h-9 min-w-0 flex-1 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
              <Button size="sm" icon={<FolderPlus className="size-4" />} disabled={!newCollection.trim()} onClick={() => void createCollection()}>{t("Créer")}</Button>
            </div>
            {(facets.collections ?? []).length === 0 && <p className="text-ink-3">{t("Aucune collection pour l'instant.")}</p>}
            {(facets.collections ?? []).map((c) => (
              <div key={c.id} className="flex items-center justify-between gap-2 rounded-[10px] border border-line/60 px-3 py-2">
                <span className="font-medium text-ink">{c.name}</span>
                <span className="flex items-center gap-2 text-xs text-ink-3">{c.count ?? 0} média(s) <Button size="sm" variant="ghost" onClick={() => void deleteCollection(c.id)}>{t("Supprimer")}</Button></span>
              </div>
            ))}
          </div>
        </Dialog>
      )}
      {bulkTag !== null && (
        <Dialog open onClose={() => setBulkTag(null)} title={t("Ajouter un tag à la sélection")} width={420} footer={<><Button variant="ghost" onClick={() => setBulkTag(null)}>{t("Annuler")}</Button><Button variant="primary" onClick={() => void applyBulkTag()}>{t("Ajouter")}</Button></>}>
          <input autoFocus value={bulkTag} onChange={(e) => setBulkTag(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") void applyBulkTag(); }} placeholder={t("ex. paysage, client, brouillon")} aria-label={t("Tag")} className="h-10 w-full rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
        </Dialog>
      )}
      {dupOpen && (
        <Dialog open onClose={() => setDupOpen(false)} title={t("Doublons dans la bibliothèque")} width={680} footer={<><Button variant="ghost" onClick={() => setDupOpen(false)}>{t("Fermer")}</Button>{dups && dups.duplicateCount > 0 && <Button variant="secondary" icon={<Trash2 className="size-4" />} onClick={() => void cleanDuplicates()}>{t("Nettoyer les doublons ({count})", { count: dups.duplicateCount })}</Button>}</>}>
          {!dups ? <Spinner label={t("Analyse…")} /> : dups.groups.length === 0 ? <p className="text-sm text-ink-3">{t("Aucun doublon détecté (empreinte SHA-256 identique).")}</p> : (
            <div className="flex max-h-[420px] flex-col gap-3 overflow-y-auto">
              {dups.groups.map((g) => (
                <div key={g.sha256} className="rounded-[12px] border border-line/60 p-3">
                  <div className="text-xs text-ink-3">{t("{count} copies · {sha}", { count: g.count, sha: g.sha256.slice(0, 16) })}</div>
                  <div className="mt-2 flex gap-2 overflow-x-auto">
                    {g.items.map((a, i) => (
                      <div key={a.id} className="w-32 shrink-0 text-xs">
                        <img src={thumbUrl(a.id)} alt="" className="h-20 w-32 rounded-[8px] object-cover" />
                        <div className="mt-1 truncate text-ink-2">{i === 0 ? t("Conservé") : t("Doublon")} · {a.kind}</div>
                      </div>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )}
        </Dialog>
      )}
      {compareIds.length >= 2 && (
        <Dialog open onClose={() => { setCompareIds([]); setCompareAssets([]); }} title={t("Comparaison côte à côte")} width={860} footer={<Button onClick={() => { setCompareIds([]); setCompareAssets([]); }}>{t("Fermer")}</Button>}>
          <div className="grid grid-cols-2 gap-3 text-xs">
            {compareAssets.map((a) => (
              <div key={a.id} className="flex flex-col gap-2 rounded-[12px] border border-line/60 p-3">
                {a.kind === "video" ? <video src={assetUrl(a.id)} controls className="h-52 w-full rounded-[8px] bg-black object-contain" /> : <img src={assetUrl(a.id)} alt={a.prompt} className="h-52 w-full rounded-[8px] object-contain" />}
                <div className="font-mono text-[11px] text-ink-3">{a.width}×{a.height} · {formatBytes(a.bytes)} · {a.sha256.slice(0, 12)}…</div>
                <p className="line-clamp-3 text-ink-2">{a.prompt}</p>
              </div>
            ))}
          </div>
        </Dialog>
      )}
      <Confirm
        open={!!confirmTrash}
        title={t("Chuyển {confirmTrashCount} tệp vào Thùng rác?", { confirmTrashCount: confirmTrash?.length ?? 0 })}
        body={!IS_WINDOWS ? t("Tệp được chuyển vào Thùng rác của máy, anh vẫn khôi phục được từ đó.") : t("Tệp được chuyển vào Thùng rác của Windows, anh vẫn khôi phục được từ đó.")}
        confirmLabel={t("Chuyển vào Thùng rác")}
        danger
        onCancel={() => setConfirmTrash(null)}
        onConfirm={async () => {
          const list = confirmTrash ?? [];
          setConfirmTrash(null);
          const r = await call<{ trashed: number; failed: number }>("library.trash", { assetIds: list }).catch(() => null);
          if (r) pushToast({ tone: r.failed ? "attention" : "ok", title: t("Đã chuyển {trashed} tệp vào Thùng rác{value}", { trashed: r.trashed, value: r.failed ? t(" · {failed} lỗi", { failed: r.failed }) : "" }) }, 3500);
          setSelected(new Set());
        }}
      />
    </div>
  );
}

// ------------------------------------------------------------------------------------------------ S06b
export function Lightbox() {
  const lb = useUi((s) => s.lightbox);
  const [asset, setAsset] = useState<Asset | null>(null);
  const [broken, setBroken] = useState(false);
  const [confirmTrash, setConfirmTrash] = useState(false);
  const [editOpen, setEditOpen] = useState(false);
  const [startS, setStartS] = useState(0);
  const [endS, setEndS] = useState(5);
  const [frameAt, setFrameAt] = useState(1);
  const [busyEdit, setBusyEdit] = useState(false);
  const [provOpen, setProvOpen] = useState(false);
  const [prov, setProv] = useState<{ manifest?: unknown; verified?: boolean; signed?: boolean; sidecarPath?: string } | null>(null);
  const [timelineOpen, setTimelineOpen] = useState(false);
  const [segments, setSegments] = useState<{ startS: number; endS: number }[]>([{ startS: 0, endS: 5 }]);
  const [transition, setTransition] = useState("fade");
  const [transitionS, setTransitionS] = useState(0.5);
  const [audioPaths, setAudioPaths] = useState("");
  const [keyTimes, setKeyTimes] = useState("0.5, 1, 2");
  const [busyTimeline, setBusyTimeline] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [wavePeaks, setWavePeaks] = useState<number[]>([]);
  const [undoStack, setUndoStack] = useState<{ startS: number; endS: number }[][]>([]);
  const [redoStack, setRedoStack] = useState<{ startS: number; endS: number }[][]>([]);
  const [keyframeAssets, setKeyframeAssets] = useState<Record<number, string>>({});
  const [imageEditOpen, setImageEditOpen] = useState(false);
  const [imgRotate, setImgRotate] = useState(0);
  const [imgFlipH, setImgFlipH] = useState(false);
  const [imgFlipV, setImgFlipV] = useState(false);
  const [imgCrop, setImgCrop] = useState({ x: 0, y: 0, w: 0, h: 0 });
  const [imgWidth, setImgWidth] = useState("");
  const [imgHeight, setImgHeight] = useState("");
  const [imgFormat, setImgFormat] = useState("png");
  const [imgQuality, setImgQuality] = useState("90");
  const [busyImageEdit, setBusyImageEdit] = useState(false);
  const [audioOpen, setAudioOpen] = useState(false);
  const [audioFormat, setAudioFormat] = useState("mp3");
  const [replacePath, setReplacePath] = useState("");
  const [audioVolume, setAudioVolume] = useState("1");
  const [audioFadeIn, setAudioFadeIn] = useState("0");
  const [audioFadeOut, setAudioFadeOut] = useState("0");
  const [busyAudio, setBusyAudio] = useState(false);
  const [subsOpen, setSubsOpen] = useState(false);
  const [subsLang, setSubsLang] = useState("auto");
  const [subsBurn, setSubsBurn] = useState(true);
  const [busySubs, setBusySubs] = useState(false);
  const [subsResult, setSubsResult] = useState<{ srt: string; srtPath: string; burned: boolean } | null>(null);
  const [metaOpen, setMetaOpen] = useState(false);
  const [metadata, setMetadata] = useState<{ file?: Record<string, unknown>; exif?: { tag: string; value: string }[] } | null>(null);
  const [tagsDraft, setTagsDraft] = useState("");
  const [collectionDraft, setCollectionDraft] = useState("");
  const [collections, setCollections] = useState<{ id: string; name: string }[]>([]);
  const previewVideoRef = useRef<HTMLVideoElement | null>(null);
  useEffect(() => {
    if (!lb) return;
    void call<{ items: { id: string; name: string }[] }>("library.collections", {}, { quiet: true }).then((r) => setCollections(r.items ?? []), () => setCollections([]));
  }, [lb]);
  useEffect(() => {
    if (!timelineOpen) return;
    const path = parseAudioLines(audioPaths)[0]?.path ?? "";
    if (!path) {
      setWavePeaks([]);
      return;
    }
    let live = true;
    const timer = setTimeout(() => {
      call<{ peaks: number[] }>("media.waveform", { path, buckets: 96 }, { quiet: true })
        .then((r) => { if (live) setWavePeaks(r.peaks ?? []); }, () => { if (live) setWavePeaks([]); });
    }, 350);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [timelineOpen, audioPaths]);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const ref = useFocusTrap(!!lb);
  const isTop = useLayer(!!lb);
  useOverlayPresence(!!lb, "side");
  const close = useCallback(() => setState({ lightbox: null }), []);
  const idx = lb ? lb.ids.indexOf(lb.assetId) : -1;
  const go = useCallback(
    (d: number) => {
      if (!lb) return;
      const n = lb.ids[idx + d];
      if (n) setState({ lightbox: { ...lb, assetId: n } });
    },
    [lb, idx],
  );
  useEffect(() => {
    if (!lb) return;
    setBroken(false);
    setEditOpen(false);
    setProvOpen(false);
    setProv(null);
    setAudioOpen(false);
    setSubsOpen(false);
    setSubsResult(null);
    void call<Asset | null>("library.get", { assetId: lb.assetId }, { quiet: true }).then(setAsset, () => setAsset(null));
  }, [lb]);
  const openVideoEditor = () => {
    if (!asset) return;
    setStartS(0);
    setEndS(Math.max(1, Math.round(((asset.durationMs ?? 5000) / 1000) * 10) / 10));
    setFrameAt(Math.min(1, Math.max(0, ((asset.durationMs ?? 5000) / 1000) / 2)));
    setEditOpen(true);
  };
  const followDerived = (derived: Asset | undefined) => {
    if (!derived || !lb) return;
    setState({ lightbox: { assetId: derived.id, ids: [...lb.ids, derived.id] } });
  };
  const runTrim = async () => {
    if (!asset || busyEdit) return;
    setBusyEdit(true);
    try {
      const r = await call<{ asset: Asset }>("video.trim", { assetId: asset.id, startS, endS });
      setEditOpen(false);
      followDerived(r.asset);
      pushToast({ tone: "ok", title: t("Vidéo découpée") }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusyEdit(false);
    }
  };
  const runFrame = async () => {
    if (!asset || busyEdit) return;
    setBusyEdit(true);
    try {
      const r = await call<{ asset: Asset }>("video.frame", { assetId: asset.id, atS: frameAt });
      setEditOpen(false);
      followDerived(r.asset);
      pushToast({ tone: "ok", title: t("Image clé extraite") }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusyEdit(false);
    }
  };
  const openTimeline = () => {
    if (!asset) return;
    setSegments([{ startS: 0, endS: Math.max(1, Math.round(((asset.durationMs ?? 5000) / 1000) * 10) / 10) }]);
    setUndoStack([]);
    setRedoStack([]);
    setKeyframeAssets({});
    setTimelineOpen(true);
  };
  const runTimeline = async () => {
    if (!asset || busyTimeline) return;
    setBusyTimeline(true);
    try {
      const lines = parseAudioLines(audioPaths);
      const advanced = lines.some((x) => x.volume !== 1 || x.fadeInS > 0 || x.fadeOutS > 0);
      const r = await call<{ asset: Asset }>("video.timeline", {
        segments: segments.map((s) => ({ assetId: asset.id, startS: s.startS, endS: s.endS })),
        transition,
        transitionS,
        audioPaths: !advanced && lines.length ? lines.map((x) => x.path) : undefined,
        audioTracks: advanced ? lines : undefined,
      });
      setTimelineOpen(false);
      followDerived(r.asset);
      pushToast({ tone: "ok", title: t("Montage timeline créé") }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusyTimeline(false);
    }
  };
  const runFrames = async () => {
    if (!asset || busyTimeline) return;
    const times = keyTimes.split(/[,;\s]+/).map((x) => Number(x)).filter((x) => Number.isFinite(x) && x >= 0).slice(0, 12);
    if (!times.length) return;
    setBusyTimeline(true);
    try {
      const r = await call<{ assets: Asset[] }>("video.frames", { assetId: asset.id, times });
      setTimelineOpen(false);
      followDerived(r.assets?.[0]);
      pushToast({ tone: "ok", title: t("{count} image(s) clé(s) extraite(s)", { count: r.assets?.length ?? 0 }) }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusyTimeline(false);
    }
  };
  const updateSegments = (updater: (cur: { startS: number; endS: number }[]) => { startS: number; endS: number }[]) => {
    setSegments((cur) => {
      const next = updater(cur);
      setUndoStack((stack) => [...stack.slice(-19), cur]);
      setRedoStack([]);
      return next;
    });
  };
  const undoSegments = () => {
    setUndoStack((stack) => {
      if (!stack.length) return stack;
      const prev = stack[stack.length - 1];
      setRedoStack((r) => [...r, segments]);
      setSegments(prev);
      return stack.slice(0, -1);
    });
  };
  const redoSegments = () => {
    setRedoStack((stack) => {
      if (!stack.length) return stack;
      const next = stack[stack.length - 1];
      setUndoStack((u) => [...u, segments]);
      setSegments(next);
      return stack.slice(0, -1);
    });
  };
  const snapTimelineTime = (time: number, dur: number, marks: number[], free: boolean) => {
    if (free) return Math.round(time * 10) / 10;
    let best = Math.round(time * 2) / 2;
    let bestDist = Math.abs(best - time);
    for (const m of marks) {
      const d = Math.abs(m - time);
      if (d < bestDist && d <= 0.35) {
        best = m;
        bestDist = d;
      }
    }
    return Math.max(0, Math.min(dur, Math.round(best * 10) / 10));
  };
  const dragSegment = (index: number, side: "startS" | "endS", event: React.PointerEvent<HTMLElement>) => {
    if (!asset) return;
    const track = (event.currentTarget as HTMLElement).closest("[data-timeline-track]") as HTMLElement | null;
    if (!track) return;
    event.preventDefault();
    event.stopPropagation();
    const rect = track.getBoundingClientRect();
    const dur = Math.max(1, (asset.durationMs ?? 5000) / 1000);
    const marks = keyTimes.split(/[,;\s]+/).map((x) => Number(x)).filter((x) => Number.isFinite(x) && x >= 0 && x <= dur);
    updateSegments((cur) => cur);
    const move = (ev: PointerEvent) => {
      const raw = Math.max(0, Math.min(dur, ((ev.clientX - rect.left) / Math.max(1, rect.width)) * dur));
      const time = snapTimelineTime(raw, dur, marks, ev.shiftKey);
      setSegments((cur) => cur.map((seg, j) => {
        if (j !== index) return seg;
        if (side === "startS") return { ...seg, startS: Math.min(time, Math.max(0, seg.endS - 0.1)) };
        return { ...seg, endS: Math.max(time, seg.startS + 0.1) };
      }));
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const loadKeyframeThumbnails = async () => {
    if (!asset) return;
    const dur = Math.max(1, (asset.durationMs ?? 5000) / 1000);
    const marks = keyTimes.split(/[,;\s]+/).map((x) => Number(x)).filter((x) => Number.isFinite(x) && x >= 0 && x <= dur).slice(0, 8);
    if (!marks.length) return;
    try {
      const r = await call<{ assets: Asset[] }>("video.frames", { assetId: asset.id, times: marks });
      const map: Record<number, string> = {};
      (r.assets ?? []).forEach((a, i) => { if (marks[i] !== undefined) map[i] = a.id; });
      setKeyframeAssets(map);
      pushToast({ tone: "ok", title: t("{count} vignette(s) de keyframes générée(s)", { count: r.assets?.length ?? 0 }) }, 3000);
    } catch {
      /* toast */
    }
  };
  const seekPreview = (event: React.MouseEvent<HTMLElement>) => {
    if (!asset || !previewVideoRef.current) return;
    const track = (event.currentTarget as HTMLElement).closest("[data-timeline-track]") as HTMLElement | null;
    if (!track) return;
    const rect = track.getBoundingClientRect();
    const dur = Math.max(1, (asset.durationMs ?? 5000) / 1000);
    previewVideoRef.current.currentTime = Math.max(0, Math.min(dur - 0.05, ((event.clientX - rect.left) / Math.max(1, rect.width)) * dur));
  };

  const openImageEditor = () => {
    if (!asset) return;
    setImgRotate(0);
    setImgFlipH(false);
    setImgFlipV(false);
    setImgCrop({ x: 0, y: 0, w: asset.width || 0, h: asset.height || 0 });
    setImgWidth("");
    setImgHeight("");
    setImgFormat(asset.mime === "image/png" ? "png" : asset.mime === "image/webp" ? "webp" : "jpeg");
    setImgQuality("90");
    setImageEditOpen(true);
  };
  const runImageEdit = async () => {
    if (!asset || busyImageEdit) return;
    setBusyImageEdit(true);
    try {
      const crop = imgCrop.w > 0 && imgCrop.h > 0 && (imgCrop.x !== 0 || imgCrop.y !== 0 || imgCrop.w !== (asset.width || 0) || imgCrop.h !== (asset.height || 0))
        ? { x: Math.max(0, imgCrop.x), y: Math.max(0, imgCrop.y), w: Math.max(1, imgCrop.w), h: Math.max(1, imgCrop.h) }
        : undefined;
      const r = await call<{ asset: Asset }>("image.edit", {
        assetId: asset.id,
        rotate: imgRotate,
        flipH: imgFlipH,
        flipV: imgFlipV,
        crop,
        width: imgWidth.trim() ? Number(imgWidth) : undefined,
        height: imgHeight.trim() ? Number(imgHeight) : undefined,
        format: imgFormat,
        quality: Number(imgQuality) || 90,
      });
      setImageEditOpen(false);
      followDerived(r.asset);
      pushToast({ tone: "ok", title: t("Image modifiée") }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusyImageEdit(false);
    }
  };
  const openAudioEditor = () => {
    setAudioFormat("mp3");
    setReplacePath("");
    setAudioVolume("1");
    setAudioFadeIn("0");
    setAudioFadeOut("0");
    setAudioOpen(true);
  };
  const runExtractAudio = async () => {
    if (!asset || busyAudio) return;
    setBusyAudio(true);
    try {
      const r = await call<{ path: string; bytes: number; durationMs?: number }>("video.extractAudio", { assetId: asset.id, format: audioFormat });
      setReplacePath(r.path);
      pushToast({ tone: "ok", title: t("Audio extrait dans le workspace"), body: r.path }, 6000);
    } catch {
      /* toast */
    } finally {
      setBusyAudio(false);
    }
  };
  const runReplaceAudio = async () => {
    if (!asset || busyAudio || !replacePath.trim()) return;
    setBusyAudio(true);
    try {
      const r = await call<{ asset: Asset }>("video.replaceAudio", {
        assetId: asset.id,
        audioPath: replacePath.trim(),
        volume: Number(audioVolume.replace(",", ".")) || 1,
        fadeInS: Number(audioFadeIn.replace(",", ".")) || 0,
        fadeOutS: Number(audioFadeOut.replace(",", ".")) || 0,
      });
      setAudioOpen(false);
      followDerived(r.asset);
      pushToast({ tone: "ok", title: t("Bande-son remplacée") }, 3000);
    } catch {
      /* toast */
    } finally {
      setBusyAudio(false);
    }
  };
  const openSubtitles = () => {
    setSubsLang("auto");
    setSubsBurn(true);
    setSubsResult(null);
    setSubsOpen(true);
  };
  const runSubtitles = async () => {
    if (!asset || busySubs) return;
    setBusySubs(true);
    try {
      const r = await call<{ srt: string; srtPath: string; burned: boolean; asset?: Asset | null }>("video.subtitles", { assetId: asset.id, language: subsLang, burn: subsBurn });
      if (r.burned && r.asset?.id) {
        setSubsOpen(false);
        followDerived(r.asset);
        pushToast({ tone: "ok", title: t("Sous-titres générés et incrustés"), body: r.srtPath }, 5000);
      } else {
        setSubsResult({ srt: r.srt, srtPath: r.srtPath, burned: false });
        pushToast({ tone: "ok", title: t("Sous-titres générés"), body: r.srtPath }, 5000);
      }
    } catch {
      /* toast */
    } finally {
      setBusySubs(false);
    }
  };
  const openMetadata = async () => {
    if (!asset) return;
    setTagsDraft((asset.tags ?? []).join(", "));
    setCollectionDraft(asset.collectionId ?? "");
    setMetadata(null);
    setMetaOpen(true);
    try {
      const m = await call<{ file?: Record<string, unknown>; exif?: { tag: string; value: string }[] }>("library.metadata", { assetId: asset.id }, { quiet: true });
      setMetadata(m);
    } catch {
      setMetadata({});
    }
  };
  const saveMeta = async () => {
    if (!asset) return;
    try {
      const r = await call<{ assets: Asset[] }>("library.setMeta", {
        assetIds: [asset.id],
        tags: tagsDraft.split(',').map((x) => x.trim()).filter(Boolean),
        collectionId: collectionDraft || null,
      });
      if (r.assets?.[0]) setAsset(r.assets[0]);
      setMetaOpen(false);
      pushToast({ tone: "ok", title: t("Métadonnées enregistrées") }, 2500);
    } catch {
      /* toast */
    }
  };

  const openProvenance = async () => {
    if (!asset) return;
    try {
      const r = await call<{ manifest?: unknown; verified?: boolean; signed?: boolean; sidecarPath?: string }>("asset.provenance", { assetId: asset.id }, { quiet: true });
      setProv(r);
      setProvOpen(true);
    } catch {
      /* toast */
    }
  };
  useEffect(() => {
    if (!lb) return;
    const on = (e: KeyboardEvent) => {
      if (confirmTrash || !isTop()) return;
      if (e.key === "Escape") {
        e.stopPropagation();
        close();
      } else if (e.key === "ArrowRight") go(1);
      else if (e.key === "ArrowLeft") go(-1);
      else if (e.key === " " && videoRef.current && !["BUTTON", "VIDEO", "INPUT", "TEXTAREA", "A"].includes((e.target as HTMLElement).tagName)) {
        e.preventDefault();
        if (videoRef.current.paused) void videoRef.current.play();
        else videoRef.current.pause();
      }
    };
    window.addEventListener("keydown", on, true);
    return () => window.removeEventListener("keydown", on, true);
  }, [lb, go, close, confirmTrash, isTop]);
  if (!lb) return null;
  const extend = asset && asset.kind === "video" ? { ok: !asset.trashedAt && !asset.missing, reason: null as string | null, waitNote: null as string | null } : null;
  return createPortal(
    <div ref={ref} role="dialog" aria-modal="true" aria-label={t("Xem lớn")} className="fixed inset-0 z-50 flex bg-canvas/95 backdrop-blur-sm">
      {/* The stage takes focus on open so ← → Space work at once (AC-LIB-05); buttons keep their own Space/Enter. */}
      <div
        data-autofocus
        tabIndex={0}
        aria-label={asset?.kind === "video" ? t("Video đang xem — Space để phát hoặc dừng, ← → để chuyển") : t("Ảnh đang xem — ← → để chuyển")}
        className={cx("relative flex min-w-0 flex-1 items-center justify-center p-10 pt-14 outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/60", asset?.chainId && "pb-32")}
      >
        {asset ? (
          broken || asset.missing ? (
            <div className="glass-card flex flex-col items-center gap-3 rounded-lg p-8 text-center">
              <AlertTriangle className="size-6 text-attention-ink" />
              <div className="text-base font-medium text-ink">{asset.missing ? t("Không tìm thấy file trên máy") : t("Không mở được tệp này")}</div>
              <Button icon={<FolderOpen className="size-4" />} onClick={() => void act("library.reveal", { assetId: asset.id })}>
                {t("Hiện trong thư mục")}
              </Button>
            </div>
          ) : asset.kind === "video" ? (
            <video ref={videoRef} key={asset.id} src={assetUrl(asset.id)} controls autoPlay loop className="max-h-full max-w-full rounded-md shadow-2xl" onError={() => setBroken(true)} />
          ) : (
            <img key={asset.id} src={assetUrl(asset.id)} alt={asset.prompt} className="max-h-full max-w-full rounded-md object-contain shadow-2xl" onError={() => setBroken(true)} />
          )
        ) : (
          <Spinner label={t("Đang mở")} />
        )}
        {asset?.chainId && (
          <div className="absolute inset-x-10 bottom-5 flex justify-center">
            <Lineage asset={asset} />
          </div>
        )}
        {idx > 0 && (
          <IconButton label={t("Trước (←)")} variant="secondary" size="lg" className="absolute left-5 top-1/2 -translate-y-1/2" onClick={() => go(-1)}>
            <ChevronLeft className="size-5" />
          </IconButton>
        )}
        {idx < lb.ids.length - 1 && (
          <IconButton label={t("Sau (→)")} variant="secondary" size="lg" className="absolute right-5 top-1/2 -translate-y-1/2" onClick={() => go(1)}>
            <ChevronRight className="size-5" />
          </IconButton>
        )}
      </div>
      <aside className="glass-strong m-3 mt-[52px] flex w-[320px] shrink-0 flex-col rounded-lg">
        <div className="flex items-center justify-between px-5 pt-4">
          <span className="text-sm text-ink-2">
            {idx + 1}/{lb.ids.length}
          </span>
          <IconButton label={t("Đóng (Esc)")} size="sm" onClick={close}>
            <X className="size-4" />
          </IconButton>
        </div>
        {asset && (
          <div className="scroll-area flex min-h-0 flex-1 flex-col gap-4 px-5 py-3">
            <p className="whitespace-pre-wrap text-base text-ink" data-selectable>
              {asset.prompt}
            </p>
            <dl className="grid grid-cols-[96px_1fr] gap-x-3 gap-y-1.5 text-sm">
              <dt className="text-ink-2">{t("Loại")}</dt>
              <dd className="flex items-center gap-1.5 text-ink">
                {asset.kind === "image" ? <><ImageIcon className="size-3.5" />{" "}{t("Ảnh")}</> : <><Film className="size-3.5" /> {t("Video")}</>}
                <SitePill site={asset.site} />
              </dd>
              {asset.stepIndex ? (
                <>
                  <dt className="text-ink-2">{t("Kéo dài")}</dt>
                  <dd className="text-ink">{t("Lần {stepIndex}", { stepIndex: asset.stepIndex })}</dd>
                </>
              ) : null}
              <dt className="text-ink-2">{t("Kích thước")}</dt>
              <dd className="font-mono text-xs leading-5 text-ink">
                {t("{width}×{height}{value} · {bytes}", { width: asset.width, height: asset.height, value: asset.durationMs ? ` · ${formatElapsed(asset.durationMs)}` : "", bytes: formatBytes(asset.bytes) })}
              </dd>
              <dt className="text-ink-2">{t("Tài khoản")}</dt>
              <dd className="text-ink">{asset.accountAlias ?? "—"}</dd>
              <dt className="text-ink-2">{t("Tạo lúc")}</dt>
              <dd className="font-mono text-xs leading-5 text-ink">{formatDateTime(asset.createdAt)}</dd>
            </dl>
            <div className="flex flex-col gap-2">
              {extend && (
                <>
                  <Button variant={extend.ok ? "primary" : "secondary"} icon={<ArrowRightToLine className="size-4" />} disabled={!extend.ok} aria-describedby={extend.ok ? undefined : "lb-extend-why"} onClick={() => openExtend(asset.id, asset)}>
                    {t("Kéo dài video")}
                  </Button>
                  {!extend.ok && (
                    <p id="lb-extend-why" className="-mt-1 text-xs text-ink-2">
                      {t(extend.reason)}
                    </p>
                  )}
                </>
              )}
              <Button icon={<ExternalLink className="size-4" />} onClick={() => void act("library.open", { assetId: asset.id })}>
                {t("Mở file")}
              </Button>
              <Button icon={<FolderOpen className="size-4" />} onClick={() => void act("library.reveal", { assetId: asset.id })}>
                {t("Hiện trong thư mục")}
              </Button>
              <Button icon={<Copy className="size-4" />} onClick={() => void act("library.copyFile", { assetId: asset.id }, t("Đã chép file"))}>
                {t("Chép file")}
              </Button>
              {asset.kind === "image" && <Button icon={<Wand2 className="size-4" />} onClick={openImageEditor}>{t("Modifier l'image (recadrer, redimensionner, convertir)")}</Button>}
              <Button icon={<Info className="size-4" />} onClick={() => void openMetadata()}>{t("Informations, EXIF & tags")}</Button>
              <Button icon={<Heart className="size-4" fill={asset.favorite ? "currentColor" : "none"} />} onClick={async () => setAsset((await act<Asset>("library.favorite", { assetId: asset.id, value: !asset.favorite })) ?? asset)}>
                {asset.favorite ? t("Bỏ yêu thích") : t("Yêu thích")}
              </Button>
              {asset.kind === "image" && (
                <>
                  <Button
                    icon={<Wand2 className="size-4" />}
                    onClick={() => {
                      close();
                      void useAsReference(asset, "image");
                    }}
                  >
                    {t("Dùng làm ảnh tham chiếu")}
                  </Button>
                  <Button
                    variant="primary"
                    icon={<Film className="size-4" />}
                    onClick={() => {
                      close();
                      void useAsReference(asset, "video");
                    }}
                  >
                    {t("Tạo video từ ảnh này")}
                  </Button>
                </>
              )}
              {asset.kind === "video" && <Button icon={<Scissors className="size-4" />} onClick={openVideoEditor}>{t("Découper / image clé")}</Button>}
              {asset.kind === "video" && <Button icon={<Film className="size-4" />} onClick={openTimeline}>{t("Timeline multi-scènes")}</Button>}
              {asset.kind === "video" && <Button icon={<Music className="size-4" />} onClick={openAudioEditor}>{t("Éditer l'audio (extraire / remplacer)")}</Button>}
              {asset.kind === "video" && <Button icon={<Captions className="size-4" />} onClick={openSubtitles}>{t("Sous-titres (Whisper)")}</Button>}
              {asset.kind === "video" && <Button icon={<Wand2 className="size-4" />} onClick={() => { close(); void useAsReference(asset, "video"); }}>{t("Sửa video")}</Button>}
              <Button icon={<ShieldCheck className="size-4" />} onClick={() => void openProvenance()}>{t("Provenance C2PA")}</Button>
              <Button variant="ghost" icon={<Trash2 className="size-4" />} onClick={() => setConfirmTrash(true)}>
                {t("Thùng rác")}
              </Button>
            </div>
          </div>
        )}
      </aside>
      {editOpen && asset && (
        <Dialog
          open
          onClose={() => setEditOpen(false)}
          title={t("Éditer la vidéo (keyframes / timestamp)")}
          width={520}
          footer={
            <>
              <Button variant="ghost" onClick={() => setEditOpen(false)} disabled={busyEdit}>{t("Annuler")}</Button>
              <Button variant="secondary" loading={busyEdit} onClick={() => void runFrame()}>{t("Extraire l'image clé")}</Button>
              <Button variant="primary" loading={busyEdit} onClick={() => void runTrim()}>{t("Découper la vidéo")}</Button>
            </>
          }
        >
          <div className="flex flex-col gap-3 text-sm">
            <p className="text-ink-2">{t("Découpez un segment (en secondes) ou extrayez une image clé à un timestamp précis.")}</p>
            <div className="grid grid-cols-3 gap-2">
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Début (s)")}<input type="number" min={0} step={0.1} value={startS} onChange={(e) => setStartS(Number(e.target.value))} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Fin (s)")}<input type="number" min={0} step={0.1} value={endS} onChange={(e) => setEndS(Number(e.target.value))} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Image clé à (s)")}<input type="number" min={0} step={0.1} value={frameAt} onChange={(e) => setFrameAt(Number(e.target.value))} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
            </div>
          </div>
        </Dialog>
      )}
      {imageEditOpen && asset && (
        <Dialog
          open
          onClose={() => setImageEditOpen(false)}
          title={t("Éditer l'image")}
          width={620}
          footer={<><Button variant="ghost" onClick={() => setImageEditOpen(false)} disabled={busyImageEdit}>{t("Annuler")}</Button><Button variant="primary" loading={busyImageEdit} onClick={() => void runImageEdit()}>{t("Appliquer")}</Button></>}
        >
          <div className="flex flex-col gap-3 text-sm">
            <div className="flex items-center justify-center rounded-[12px] bg-black/70 p-3">
              <img
                src={assetUrl(asset.id)}
                alt={t("Aperçu avant application")}
                style={{ transform: `rotate(${imgRotate}deg) scaleX(${imgFlipH ? -1 : 1}) scaleY(${imgFlipV ? -1 : 1})` }}
                className="max-h-52 rounded object-contain transition-transform"
              />
            </div>
            <p className="text-xs text-ink-3">{t("Aperçu des transformations géométriques (recadrage/redimensionnement appliqués à l'enregistrement).")}</p>
            <div className="flex flex-wrap gap-2">
              <Button size="sm" variant="secondary" icon={<RotateCw className="size-3.5" />} onClick={() => setImgRotate((r) => (r + 90) % 360)}>{t("Pivoter 90°")}</Button>
              <Button size="sm" variant={imgFlipH ? "primary" : "ghost"} icon={<FlipHorizontal className="size-3.5" />} onClick={() => setImgFlipH((v) => !v)}>{t("Miroir horizontal")}</Button>
              <Button size="sm" variant={imgFlipV ? "primary" : "ghost"} icon={<FlipVertical className="size-3.5" />} onClick={() => setImgFlipV((v) => !v)}>{t("Miroir vertical")}</Button>
            </div>
            <div className="grid grid-cols-4 gap-2">
              <label className="flex flex-col gap-1 text-xs text-ink-2">X<input type="number" min={0} value={imgCrop.x} onChange={(e) => setImgCrop({ ...imgCrop, x: Number(e.target.value) })} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">Y<input type="number" min={0} value={imgCrop.y} onChange={(e) => setImgCrop({ ...imgCrop, y: Number(e.target.value) })} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Largeur")}<input type="number" min={0} value={imgCrop.w} onChange={(e) => setImgCrop({ ...imgCrop, w: Number(e.target.value) })} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Hauteur")}<input type="number" min={0} value={imgCrop.h} onChange={(e) => setImgCrop({ ...imgCrop, h: Number(e.target.value) })} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
            </div>
            <div className="grid grid-cols-4 gap-2">
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Largeur max")}<input type="number" min={1} max={16384} value={imgWidth} onChange={(e) => setImgWidth(e.target.value)} placeholder="auto" className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Hauteur max")}<input type="number" min={1} max={16384} value={imgHeight} onChange={(e) => setImgHeight(e.target.value)} placeholder="auto" className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Format")}
                <select value={imgFormat} onChange={(e) => setImgFormat(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                  <option value="png">PNG</option><option value="jpeg">JPEG</option><option value="webp">WebP</option>
                </select>
              </label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Qualité")}<input type="number" min={10} max={100} value={imgQuality} onChange={(e) => setImgQuality(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
            </div>
          </div>
        </Dialog>
      )}
      {metaOpen && asset && (
        <Dialog open onClose={() => setMetaOpen(false)} title={t("Informations, EXIF & tags")} width={600} footer={<><Button variant="ghost" onClick={() => setMetaOpen(false)}>{t("Fermer")}</Button><Button variant="primary" onClick={() => void saveMeta()}>{t("Enregistrer")}</Button></>}>
          <div className="flex flex-col gap-3 text-sm">
            <div className="grid grid-cols-[140px_1fr] gap-1.5 text-xs">
              <span className="text-ink-3">{t("Fichier")}</span><span className="break-all font-mono text-ink-2">{String(metadata?.file?.filename ?? "—")}</span>
              <span className="text-ink-3">{t("Empreinte SHA-256")}</span><span className="break-all font-mono text-ink-2">{asset.sha256 || "—"}</span>
              <span className="text-ink-3">{t("Dimensions / octets")}</span><span className="font-mono text-ink-2">{asset.width}×{asset.height} · {formatBytes(asset.bytes)}</span>
            </div>
            <div>
              <div className="mb-1 text-xs font-medium text-ink-2">{t("Métadonnées EXIF")}</div>
              {(metadata?.exif ?? []).length === 0 ? <p className="text-xs text-ink-3">{t("Aucune métadonnée EXIF détectée.")}</p> : (
                <dl className="grid max-h-40 grid-cols-[160px_1fr] gap-1 overflow-y-auto rounded-[10px] bg-ink/5 p-2 text-xs">
                  {(metadata?.exif ?? []).map((x, i) => (<Fragment key={i}><dt className="text-ink-3">{x.tag}</dt><dd className="break-words text-ink-2">{x.value}</dd></Fragment>))}
                </dl>
              )}
            </div>
            <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Tags (séparés par des virgules)")}
              <input value={tagsDraft} onChange={(e) => setTagsDraft(e.target.value)} placeholder="paysage, client, brouillon" className="h-9 rounded-[10px] border border-line-strong bg-surface px-3 text-sm text-ink" />
            </label>
            <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Collection")}
              <select value={collectionDraft} onChange={(e) => setCollectionDraft(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                <option value="">{t("Sans collection")}</option>
                {collections.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
              </select>
            </label>
          </div>
        </Dialog>
      )}
      {timelineOpen && asset && (
        <Dialog
          open
          onClose={() => setTimelineOpen(false)}
          title={t("Timeline vidéo (segments, transitions, audio, images clés)")}
          width={700}
          footer={
            <>
              <Button variant="ghost" onClick={() => setTimelineOpen(false)} disabled={busyTimeline}>{t("Annuler")}</Button>
              <Button variant="secondary" loading={busyTimeline} onClick={() => void runFrames()}>{t("Extraire les images clés")}</Button>
              <Button variant="primary" loading={busyTimeline} onClick={() => void runTimeline()}>{t("Créer le montage")}</Button>
            </>
          }
        >
          <div className="flex flex-col gap-3 text-sm">
            {/* Graphical timeline: zoomable ruler, draggable segment handles, waveform, keyframe markers and preview. */}
            {(() => {
              const dur = Math.max(1, (asset.durationMs ?? 5000) / 1000);
              const marks = keyTimes.split(/[,;\s]+/).map((x) => Number(x)).filter((x) => Number.isFinite(x) && x >= 0 && x <= dur);
              const ticks = Math.max(2, Math.min(24, Math.round(dur)));
              return (
                <div className="flex flex-col gap-2">
                  <div className="flex flex-wrap items-center gap-3">
                    <label className="flex items-center gap-2 text-xs text-ink-2">{t("Zoom")}<input type="range" min={1} max={6} step={1} value={zoom} onChange={(e) => setZoom(Number(e.target.value))} aria-label={t("Zoom timeline")} /></label>
                    <span className="text-xs text-ink-3">{t("Durée source :")} {dur.toFixed(1)} s</span>
                    <Button size="sm" variant="ghost" disabled={!undoStack.length} onClick={undoSegments}>{t("Annuler")}</Button>
                    <Button size="sm" variant="ghost" disabled={!redoStack.length} onClick={redoSegments}>{t("Rétablir")}</Button>
                    <Button size="sm" variant="ghost" onClick={() => void loadKeyframeThumbnails()}>{t("Générer les vignettes")}</Button>
                    <Button size="sm" variant="ghost" onClick={() => asset && previewVideoRef.current && previewVideoRef.current.play().catch(() => undefined)}>{t("Lire l'aperçu")}</Button>
                    <span className="text-[11px] text-ink-3">{t("Magnétisme activé (Maj pour libre)")}</span>
                  </div>
                  <div className="overflow-x-auto rounded-[12px] border border-line bg-ink/5 p-2">
                    <div data-timeline-track onClick={seekPreview} className="relative h-32 select-none" style={{ width: `${zoom * 100}%`, minWidth: "100%" }}>
                      {Array.from({ length: ticks + 1 }).map((_, i) => {
                        const sec = (i / ticks) * dur;
                        return (
                          <div key={i} className="absolute inset-y-0 border-l border-line/50" style={{ left: `${(i / ticks) * 100}%` }}>
                            <span className="absolute -top-0.5 left-1 text-[10px] text-ink-3">{sec.toFixed(sec < 10 ? 1 : 0)}s</span>
                          </div>
                        );
                      })}
                      {wavePeaks.length > 0 && (
                        <div className="pointer-events-none absolute inset-x-0 bottom-0 flex h-10 items-end gap-[1px] px-0.5 opacity-60" aria-label={t("Waveform audio")}>
                          {wavePeaks.map((p, i) => <span key={i} className="flex-1 rounded-t bg-emerald-600" style={{ height: `${Math.max(4, p * 100)}%` }} />)}
                        </div>
                      )}
                      {segments.map((s, i) => {
                        const left = Math.max(0, Math.min(100, (s.startS / dur) * 100));
                        const width = Math.max(1.5, Math.min(100 - left, ((s.endS - s.startS) / dur) * 100));
                        return (
                          <div key={i} style={{ left: `${left}%`, width: `${width}%` }} className={cx("absolute top-4 flex h-14 items-center justify-center rounded-[8px] border border-white/40 text-xs font-semibold text-white shadow-sm", ["bg-accent/85", "bg-emerald-600/85", "bg-amber-600/85", "bg-purple-600/85"][i % 4])} title={`${s.startS.toFixed(1)}–${s.endS.toFixed(1)} s`}>
                            <span className="pointer-events-none">{i + 1} · {(s.endS - s.startS).toFixed(1)}s</span>
                            <span role="slider" aria-label={t("Début du segment {index}", { index: i + 1 })} tabIndex={0} onPointerDown={(e) => dragSegment(i, "startS", e)} className="absolute -left-1 top-0 h-full w-2.5 cursor-ew-resize rounded-l bg-white/85 shadow" />
                            <span role="slider" aria-label={t("Fin du segment {index}", { index: i + 1 })} tabIndex={0} onPointerDown={(e) => dragSegment(i, "endS", e)} className="absolute -right-1 top-0 h-full w-2.5 cursor-ew-resize rounded-r bg-white/85 shadow" />
                          </div>
                        );
                      })}
                      {marks.map((tmark, i) => (
                        <span key={i} style={{ left: `${Math.min(100, (tmark / dur) * 100)}%` }} className="pointer-events-none absolute top-1 flex -translate-x-1/2 flex-col items-center gap-0.5 text-[11px] text-attention-ink" title={`${tmark}s`}>
                          {keyframeAssets[i] ? <img src={assetUrl(keyframeAssets[i])} alt="" className="h-8 w-12 rounded border border-white/70 object-cover shadow" /> : <span>◆</span>}
                          <span>{tmark}s</span>
                        </span>
                      ))}
                    </div>
                  </div>
                  <video ref={previewVideoRef} src={assetUrl(asset.id)} muted className="h-28 w-full rounded-[10px] bg-black object-contain" />
                </div>
              );
            })()}
            <div className="flex max-h-[230px] flex-col gap-2 overflow-y-auto">
              {segments.map((s, i) => (
                <div key={i} className="flex flex-wrap items-end gap-2 rounded-[10px] bg-ink/5 p-2">
                  <span className="text-xs font-medium text-ink-2">{t("Segment {index}", { index: i + 1 })}</span>
                  <label className="flex flex-col gap-0.5 text-[11px] text-ink-2">{t("Début (s)")}<input type="number" min={0} step={0.1} value={s.startS} onChange={(e) => updateSegments((cur) => cur.map((x, j) => j === i ? { ...x, startS: Number(e.target.value) } : x))} className="h-8 w-20 rounded-[8px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
                  <label className="flex flex-col gap-0.5 text-[11px] text-ink-2">{t("Fin (s)")}<input type="number" min={0} step={0.1} value={s.endS} onChange={(e) => updateSegments((cur) => cur.map((x, j) => j === i ? { ...x, endS: Number(e.target.value) } : x))} className="h-8 w-20 rounded-[8px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
                  <Button size="sm" variant="ghost" disabled={i === 0} aria-label={t("Segment précédent")} onClick={() => updateSegments((cur) => { const next = [...cur]; [next[i - 1], next[i]] = [next[i], next[i - 1]]; return next; })}>←</Button>
                  <Button size="sm" variant="ghost" disabled={i === segments.length - 1} aria-label={t("Segment suivant")} onClick={() => updateSegments((cur) => { const next = [...cur]; [next[i + 1], next[i]] = [next[i], next[i + 1]]; return next; })}>→</Button>
                  {segments.length > 1 && <Button size="sm" variant="ghost" onClick={() => updateSegments((cur) => cur.filter((_, j) => j !== i))}>{t("Retirer")}</Button>}
                </div>
              ))}
            </div>
            <div className="flex flex-wrap items-end gap-2">
              <Button size="sm" variant="secondary" onClick={() => updateSegments((cur) => [...cur, { startS: 0, endS: cur[0]?.endS ?? 5 }])} disabled={segments.length >= 12}>{t("Ajouter un segment")}</Button>
              <label className="flex flex-col gap-0.5 text-[11px] text-ink-2">{t("Transition")}
                <select value={transition} onChange={(e) => setTransition(e.target.value)} className="h-8 rounded-[8px] border border-line-strong bg-surface px-2 text-sm text-ink">
                  <option value="fade">{t("Fondu")}</option>
                  <option value="dissolve">{t("Dissolution")}</option>
                  <option value="wipeleft">{t("Voile vers la gauche")}</option>
                  <option value="slideleft">{t("Glissement vers la gauche")}</option>
                  <option value="cut">{t("Coupe franche")}</option>
                </select>
              </label>
              <label className="flex flex-col gap-0.5 text-[11px] text-ink-2">{t("Durée transition (s)")}<input type="number" min={0.1} max={2} step={0.1} value={transitionS} onChange={(e) => setTransitionS(Number(e.target.value))} className="h-8 w-20 rounded-[8px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              <label className="flex min-w-[220px] flex-1 flex-col gap-0.5 text-[11px] text-ink-2">{t("Pistes audio du workspace (une par ligne ; options : volume=0.8 | fadeIn=1 | fadeOut=2)")}<textarea value={audioPaths} onChange={(e) => setAudioPaths(e.target.value)} rows={2} placeholder="uploads/musique.mp3 | volume=0.8 | fadeIn=1 | fadeOut=2" className="w-full rounded-[8px] border border-line-strong bg-surface px-2 py-1 text-sm text-ink" /></label>
            </div>
            <label className="flex flex-col gap-0.5 text-[11px] text-ink-2">{t("Timestamps des images clés (séparés par des virgules)")}
              <input value={keyTimes} onChange={(e) => setKeyTimes(e.target.value)} placeholder="0.5, 1, 2" className="h-8 w-full rounded-[8px] border border-line-strong bg-surface px-2 text-sm text-ink" />
            </label>
          </div>
        </Dialog>
      )}
      {audioOpen && asset && (
        <Dialog open onClose={() => setAudioOpen(false)} title={t("Éditer l'audio de la vidéo")} width={560}>
          <div className="flex flex-col gap-4 text-sm">
            <section className="flex flex-col gap-2 rounded-[12px] border border-line/70 p-3">
              <div className="text-sm font-semibold text-ink">{t("1. Extraire une piste audio")}</div>
              <div className="flex flex-wrap items-end gap-2">
                <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Format")}
                  <select value={audioFormat} onChange={(e) => setAudioFormat(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                    <option value="mp3">MP3</option><option value="wav">WAV</option><option value="m4a">M4A (AAC)</option>
                  </select>
                </label>
                <Button size="sm" variant="secondary" loading={busyAudio} icon={<Download className="size-3.5" />} onClick={() => void runExtractAudio()}>{t("Extraire l'audio")}</Button>
              </div>
              <p className="text-xs text-ink-3">{t("Le fichier extrait est enregistré dans le workspace (uploads/) et préremplit le champ ci-dessous.")}</p>
            </section>
            <section className="flex flex-col gap-2 rounded-[12px] border border-line/70 p-3">
              <div className="text-sm font-semibold text-ink">{t("2. Remplacer la bande-son")}</div>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Piste audio du workspace (chemin relatif)")}
                <input value={replacePath} onChange={(e) => setReplacePath(e.target.value)} placeholder="uploads/audio.mp3" className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 font-mono text-xs text-ink" />
              </label>
              <div className="grid grid-cols-3 gap-2">
                <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Volume (0–2)")}<input type="number" min={0} max={2} step={0.05} value={audioVolume} onChange={(e) => setAudioVolume(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
                <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Fondu entrée (s)")}<input type="number" min={0} max={60} step={0.1} value={audioFadeIn} onChange={(e) => setAudioFadeIn(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
                <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Fondu sortie (s)")}<input type="number" min={0} max={60} step={0.1} value={audioFadeOut} onChange={(e) => setAudioFadeOut(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink" /></label>
              </div>
              <div className="flex justify-end">
                <Button variant="primary" loading={busyAudio} disabled={!replacePath.trim()} onClick={() => void runReplaceAudio()}>{t("Remplacer la bande-son")}</Button>
              </div>
            </section>
          </div>
        </Dialog>
      )}
      {subsOpen && asset && (
        <Dialog
          open
          onClose={() => setSubsOpen(false)}
          title={t("Sous-titres automatiques (Whisper local)")}
          width={600}
          footer={
            <>
              <Button variant="ghost" onClick={() => setSubsOpen(false)} disabled={busySubs}>{t("Fermer")}</Button>
              <Button variant="primary" loading={busySubs} disabled={!!subsResult && !subsBurn} onClick={() => void runSubtitles()}>{subsBurn ? t("Générer et incruster") : t("Générer le fichier SRT")}</Button>
            </>
          }
        >
          <div className="flex flex-col gap-3 text-sm">
            <p className="text-ink-2">{t("La transcription utilise whisper-cli installé sur cette machine et le modèle configuré dans Réglages voix. Aucune donnée ne quitte l'appareil.")}</p>
            <div className="grid grid-cols-2 gap-2">
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Langue")}
                <select value={subsLang} onChange={(e) => setSubsLang(e.target.value)} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                  <option value="auto">{t("Détection automatique")}</option><option value="fr">Français</option><option value="en">English</option><option value="es">Español</option><option value="de">Deutsch</option><option value="vi">Tiếng Việt</option>
                </select>
              </label>
              <label className="flex flex-col gap-1 text-xs text-ink-2">{t("Sortie")}
                <select value={subsBurn ? "burn" : "srt"} onChange={(e) => setSubsBurn(e.target.value === "burn")} className="h-9 rounded-[10px] border border-line-strong bg-surface px-2 text-sm text-ink">
                  <option value="burn">{t("Fichier SRT + incrustation vidéo")}</option>
                  <option value="srt">{t("Fichier SRT seul")}</option>
                </select>
              </label>
            </div>
            {subsResult && (
              <div className="flex flex-col gap-2 rounded-[12px] border border-line/70 p-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-medium text-ok-ink">{t("Sous-titres générés :")} {subsResult.srtPath}</span>
                  <Button size="sm" variant="ghost" icon={<Copy className="size-3.5" />} onClick={() => void navigator.clipboard?.writeText(subsResult.srt)}>{t("Copier le SRT")}</Button>
                </div>
                <pre className="max-h-56 overflow-auto whitespace-pre-wrap rounded-[10px] bg-ink/5 p-2 font-mono text-xs text-ink-2" data-selectable>{subsResult.srt}</pre>
              </div>
            )}
          </div>
        </Dialog>
      )}
      {provOpen && (
        <Dialog open onClose={() => setProvOpen(false)} title={t("Provenance C2PA (manifeste local)")} width={620} footer={<Button onClick={() => setProvOpen(false)}>{t("Fermer")}</Button>}>
          <div className="flex flex-col gap-2 text-sm">
            <p className={prov?.verified ? "text-ok-ink" : "text-attention-ink"}>
              {prov?.verified ? t("Empreinte SHA-256 vérifiée : manifeste cohérent avec le fichier.") : t("Empreinte non vérifiée ou fichier modifié.")}
            </p>
            <p className="text-xs text-ink-3">{prov?.signed ? t("Signé") : t("Manifeste local non signé (aucun certificat C2PA configuré).")} {prov?.sidecarPath ? `· ${prov.sidecarPath}` : ""}</p>
            <pre className="max-h-[380px] overflow-auto whitespace-pre-wrap break-words rounded-[12px] bg-ink/5 p-3 font-mono text-xs text-ink-2">{JSON.stringify(prov?.manifest ?? {}, null, 2)}</pre>
          </div>
        </Dialog>
      )}
      <Confirm
        open={confirmTrash}
        title={t("Chuyển tệp này vào Thùng rác?")}
        body={!IS_WINDOWS ? t("Anh vẫn khôi phục được từ Thùng rác của máy.") : t("Anh vẫn khôi phục được từ Thùng rác của Windows.")}
        confirmLabel={t("Chuyển vào Thùng rác")}
        danger
        onCancel={() => setConfirmTrash(false)}
        onConfirm={async () => {
          setConfirmTrash(false);
          if (!asset) return;
          const r = await call<{ trashed: number }>("library.trash", { assetIds: [asset.id] }).catch(() => null);
          if (r?.trashed) {
            const next = lb.ids[idx + 1] ?? lb.ids[idx - 1];
            const ids = lb.ids.filter((x) => x !== asset.id);
            setState({ lightbox: next ? { assetId: next, ids } : null });
          }
        }}
      />
    </div>,
    document.body,
  );
}
