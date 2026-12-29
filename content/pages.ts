import type { JsonLdKind, L } from "./types";

export interface StaticPage {
  id: string;
  path: string;
  title: L;
  description: L;
  jsonLd: JsonLdKind[];
  ogImage: boolean;
  /** Shown in the footer "Product"/"Project" columns and breadcrumbs. */
  label: L;
}

/** Fixed pages of the website (screens §3). Titles ≤ 60, descriptions 70–160 characters (AC-WEB-SEO-01). */
export const STATIC_PAGES: StaticPage[] = [
  {
    id: "home",
    path: "/",
    label: { en: "Home", vi: "Trang chủ" },
    title: { en: "Wroom — One Founder. An Entire AI Workforce.", vi: "Wroom — Một nhà sáng lập. Cả một đội ngũ AI." },
    description: {
      en: "Free, open-source desktop app that turns each of your Muse accounts into a named AI employee with identity, memory and skills, managed by your AI agents.",
      vi: "App máy tính miễn phí, mã nguồn mở, biến mỗi tài khoản Muse của bạn thành một nhân viên AI có danh tính, trí nhớ, kỹ năng, do AI agent của bạn quản lý.",
    },
    jsonLd: ["WebSite", "SoftwareApplication"],
    ogImage: true,
  },
  {
    id: "workforce",
    path: "/workforce",
    label: { en: "AI workforce", vi: "Đội ngũ AI" },
    title: { en: "AI Workforce — Build a Team of AI Employees | Wroom", vi: "Đội ngũ AI — Tự xây đội nhân viên AI | Wroom" },
    description: {
      en: "What a Wroom employee is, how tasks and task codes work, what moves when you switch accounts, and how Claude, ChatGPT or Cursor manage the team.",
      vi: "Nhân viên Wroom là gì, giao việc và mã việc ra sao, đổi tài khoản thì giữ được gì, và cách Claude, ChatGPT hay Cursor quản lý cả đội.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "features",
    path: "/features",
    label: { en: "Features", vi: "Tính năng" },
    title: { en: "Features — AI Employees, Tasks, Studio and Agents | Wroom", vi: "Tính năng — Nhân viên AI, việc, Studio, agent | Wroom" },
    description: {
      en: "Everything Wroom does: AI employees with memory, tasks with codes, account switching, backups, Studio, a visual Queue, Batches, and MCP, REST and CLI.",
      vi: "Mọi thứ Wroom làm: nhân viên AI có trí nhớ, việc có mã, đổi tài khoản, sao lưu, Studio, Hàng chờ có hình, Hàng loạt, cùng MCP, REST và dòng lệnh.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "how-it-works",
    path: "/how-it-works",
    label: { en: "How it works", vi: "Cách hoạt động" },
    title: { en: "How Wroom Works — Agent, Your PC, Your Muse", vi: "Wroom hoạt động thế nào — Agent, máy bạn, Muse" },
    description: {
      en: "A plain-language picture: your AI agent sends a task or a request, Wroom on your computer runs it in your own Muse account, and the result comes back.",
      vi: "Giải thích dễ hiểu: AI agent gửi một việc hay một yêu cầu, Wroom trên máy bạn chạy bằng tài khoản Muse của chính bạn, rồi trả kết quả về.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "agents",
    path: "/agents",
    label: { en: "AI agents", vi: "AI agent" },
    title: { en: "Connect Your AI Agent to Muse — MCP Guides | Wroom", vi: "Kết nối AI agent với Muse — Hướng dẫn MCP | Wroom" },
    description: {
      en: "Step-by-step MCP setup for Claude Code, Claude, Cursor, Codex, VS Code, Antigravity, Lovable and more, with what was tested and what still needs work.",
      vi: "Hướng dẫn kết nối MCP từng bước cho Claude Code, Claude, Cursor, Codex, VS Code, Antigravity, Lovable và nhiều agent khác, ghi rõ phần đã kiểm.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "use-cases",
    path: "/use-cases",
    label: { en: "Use cases", vi: "Tình huống" },
    title: { en: "Use Cases — Videos and Images with Muse via AI Agents", vi: "Tình huống — Tạo video, ảnh bằng Muse qua AI agent" },
    description: {
      en: "Affiliate and sales videos, lesson clips for teachers, short ads, storyboards, Remotion B-roll and data-report videos — workflows with honest limits.",
      vi: "Video affiliate và bán hàng, clip bài giảng cho giáo viên, quảng cáo ngắn, storyboard, B-roll cho Remotion, video báo cáo số liệu — kèm giới hạn rõ ràng.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "docs",
    path: "/docs",
    label: { en: "Docs", vi: "Tài liệu" },
    title: { en: "Wroom Guide — From Install to Connecting Agents", vi: "Hướng dẫn Wroom — Từ cài đặt tới kết nối agent" },
    description: {
      en: "The complete Wroom guide in plain language, with real screenshots: install, add a Muse account, create in Studio, Queue, Batches, Library and AI agents.",
      vi: "Hướng dẫn Wroom đầy đủ, dễ hiểu, có ảnh chụp thật: cài đặt, thêm tài khoản Muse, tạo trong Studio, Hàng chờ, Hàng loạt, Thư viện và AI agent.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "download",
    path: "/download",
    label: { en: "Download", vi: "Tải về" },
    title: { en: "Download Wroom for Windows", vi: "Tải Wroom cho Windows" },
    description: {
      en: "Current Wroom version, Windows requirements, file checksum, and how to install, update and remove the app while keeping your data safe.",
      vi: "Phiên bản Wroom hiện tại, yêu cầu Windows, mã kiểm tra tệp, cách cài, cập nhật và gỡ ứng dụng mà vẫn giữ an toàn dữ liệu của bạn.",
    },
    jsonLd: ["SoftwareApplication", "BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "open-source",
    path: "/open-source",
    label: { en: "Open source", vi: "Mã mở" },
    title: { en: "Open Source & Credits — Projects Behind Wroom", vi: "Mã mở & ghi nguồn — Các dự án phía sau Wroom" },
    description: {
      en: "Wroom's own source code is public on GitHub under MIT, plus the muse2api projects it learned from and every library, font and tool behind it.",
      vi: "Mã nguồn Wroom công khai trên GitHub theo giấy phép MIT, cùng các dự án muse2api nó học hỏi và mọi thư viện, font, công cụ phía sau.",
    },

    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "about",
    path: "/about",
    label: { en: "Action Azero", vi: "Action Azero" },
    title: { en: "About Action Azero — Maker of Wroom", vi: "Về Action Azero — Người làm Wroom" },
    description: {
      en: "Wroom is a free, non-commercial portfolio project designed and built by Action Azero. Why it exists and how it is made.",
      vi: "Wroom là dự án portfolio miễn phí, phi thương mại do Action Azero thiết kế và xây dựng. Vì sao có dự án này và nó được làm thế nào.",
    },
    jsonLd: ["Person", "BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "disclaimer",
    path: "/legal/disclaimer",
    label: { en: "Disclaimer & trademarks", vi: "Miễn trừ & nhãn hiệu" },
    title: { en: "Disclaimer & Trademarks | Wroom", vi: "Miễn trừ trách nhiệm & nhãn hiệu | Wroom" },
    description: {
      en: "Wroom is an independent app, not affiliated with or endorsed by Meta or any AI agent maker. What that means for you and your Muse account.",
      vi: "Wroom là ứng dụng độc lập, không liên kết và không được Meta hay hãng AI agent nào chứng thực. Điều đó có nghĩa gì với bạn và tài khoản Muse.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "privacy",
    path: "/legal/privacy",
    label: { en: "Privacy", vi: "Quyền riêng tư" },
    title: { en: "Privacy — Your Data Stays on Your PC | Wroom", vi: "Quyền riêng tư — Dữ liệu ở trên máy bạn | Wroom" },
    description: {
      en: "This website sets no cookies and loads no trackers. The Wroom app keeps your jobs, files and keys on your own Windows PC.",
      vi: "Website này không đặt cookie, không tải công cụ theo dõi. Ứng dụng Wroom giữ việc, tệp và khoá của bạn ngay trên máy Windows của bạn.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
  {
    id: "changelog",
    path: "/changelog",
    label: { en: "What's new", vi: "Có gì mới" },
    title: { en: "What's New in Wroom — Release Notes", vi: "Có gì mới trong Wroom — Ghi chú phát hành" },
    description: {
      en: "Release notes for every Wroom version in plain words: new features, fixes and anything you should know before you update.",
      vi: "Ghi chú từng phiên bản Wroom bằng lời dễ hiểu: tính năng mới, lỗi đã sửa và những điều nên biết trước khi cập nhật.",
    },
    jsonLd: ["BreadcrumbList"],
    ogImage: true,
  },
];

export function staticPage(id: string): StaticPage {
  const page = STATIC_PAGES.find((p) => p.id === id);
  if (!page) throw new Error(`Unknown static page ${id}`);
  return page;
}
