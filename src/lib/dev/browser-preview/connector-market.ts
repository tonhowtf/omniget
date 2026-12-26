import type { GdTreeNode } from "$lib/global/platform-visuals";
type Args = Record<string, unknown>;
type Entry = Record<string, unknown> & { id: string };

const base = {
  min_omniget: "1.0.0",
  sha256: "0".repeat(64),
  category: "courses",
  installed_version: null,
  dev: false,
  in_catalog: true,
  compatible: true,
  has_options: false,
};

let entries: Entry[] = [
  {
    ...base,
    id: "hotmart",
    name: "Hotmart",
    description: "Hotmart Club courses you bought: videos, audio, attachments and lesson texts, by module. Locked lessons are marked. DRM protected items are listed and skipped.",
    version: "0.1.4",
    author: "tonhowtf",
    match: ["https://*.club.hotmart.com/**"],
    domains: ["hotmart.com", "pandavideo.com.br"],
    login: { url: "https://consumer.hotmart.com/" },
    package: "https://getomniget.com/connectors/packages/hotmart-0.1.4.omniconnector",
    permissions: ["page_eval"],
    state: "installed",
    installed_version: "0.1.4",
    has_options: true,
  },
  {
    ...base,
    id: "udemy",
    name: "Udemy",
    description: "Courses you are enrolled in: videos, captions, articles, files, attachments, quizzes and practice tests. DRM lectures are listed and skipped.",
    description_i18n: {
      ru: "Курсы, на которые вы записаны: видео, субтитры, статьи, файлы, вложения, тесты и практические задания. Лекции с DRM показываются и пропускаются.",
    },
    version: "0.3.0",
    author: "tonhowtf",
    match: ["https://*.udemy.com/course/**"],
    domains: ["udemy.com", "udemycdn.com"],
    login: { url: "https://www.udemy.com/join/passwordless-auth/" },
    package: "https://getomniget.com/connectors/packages/udemy-0.3.0.omniconnector",
    permissions: ["cookies", "page_eval"],
    state: "update_available",
    installed_version: "0.2.0",
    has_options: true,
  },
  {
    ...base,
    id: "branas",
    name: "Branas",
    description: "Courses you are enrolled in at branas.io and other LaunchLab schools: videos, PDFs, audio, files and text lessons, by module.",
    version: "0.1.0",
    author: "tonhowtf",
    match: ["https://branas.io/**"],
    domains: ["branas.io", "launchlab.app"],
    login: { url: "https://app.branas.io/public/login" },
    package: "https://getomniget.com/connectors/packages/branas-0.1.0.omniconnector",
    permissions: ["cookies", "page_eval"],
    state: "not_installed",
  },
  {
    ...base,
    id: "100tasks",
    name: "100 Tasks",
    description: "What your account can open at 100tasks.com: the 100 tasks and overviews as Markdown, plus unlocked course lessons.",
    version: "0.1.0",
    author: "tonhowtf",
    match: ["https://www.100tasks.com/dashboard"],
    domains: ["100tasks.com", "wistia.com"],
    login: { url: "https://www.100tasks.com/login" },
    package: "https://getomniget.com/connectors/packages/100tasks-0.1.0.omniconnector",
    permissions: ["page_eval"],
    state: "not_installed",
  },
  {
    ...base,
    id: "entregadigital",
    name: "Entrega Digital",
    description: "Member areas on *.entregadigital.app.br: videos, transcripts, PDFs, spreadsheets and links, by product and module.",
    version: "0.1.0",
    author: "tonhowtf",
    match: ["https://*.entregadigital.app.br/**"],
    domains: ["entregadigital.app.br", "pandavideo.com.br"],
    login: { url: "https://reservatoriodedopamina.entregadigital.app.br/login" },
    package: "https://getomniget.com/connectors/packages/entregadigital-0.1.0.omniconnector",
    permissions: ["page_eval"],
    state: "not_installed",
  },
  {
    ...base,
    id: "fisicacomrenatobrito",
    name: "Física com Renato Brito",
    description: "Courses you are enrolled in at app.fisicacomrenatobrito.com.br: videos, module PDFs and descriptions, by section and module.",
    version: "0.1.0",
    author: "tonhowtf",
    match: ["https://app.fisicacomrenatobrito.com.br/**"],
    domains: ["fisicacomrenatobrito.com.br"],
    login: { url: "https://app.fisicacomrenatobrito.com.br/perfil/" },
    package: "https://getomniget.com/connectors/packages/fisicacomrenatobrito-0.1.0.omniconnector",
    permissions: ["page_eval"],
    state: "not_installed",
  },
  {
    ...base,
    id: "ggcheckout",
    name: "ggCheckout",
    description: "Members areas you have access to at ggcheckout.app: lessons, texts, files and attachments, by module and section.",
    version: "0.1.0",
    author: "tonhowtf",
    match: ["https://ggcheckout.app/**"],
    domains: ["ggcheckout.app"],
    login: { url: "https://ggcheckout.app/my-purchases" },
    package: "https://getomniget.com/connectors/packages/ggcheckout-0.1.0.omniconnector",
    permissions: ["page_eval"],
    state: "not_installed",
  },
  {
    ...base,
    id: "tle-eliminators",
    name: "TLE Eliminators",
    description: "Your TLE Eliminators course dashboard: modules, subtitles, slides, code, editorials and problem lists.",
    version: "0.3.0",
    author: "tonhowtf",
    match: ["https://dashboard.tle-eliminators.com/**"],
    domains: ["tle-eliminators.com"],
    login: { url: "https://dashboard.tle-eliminators.com/" },
    package: "https://getomniget.com/connectors/packages/tle-eliminators-0.3.0.omniconnector",
    permissions: ["page_eval"],
    state: "not_installed",
  },
  {
    ...base,
    id: "courseflix",
    name: "CourseFlix",
    description: "Downloads a CourseFlix course: every lesson video, optional subtitles, and course attachments.",
    version: "0.1.1",
    author: "tonhowtf",
    match: ["https://courseflix.net/course/**"],
    domains: ["courseflix.net"],
    login: { url: "https://courseflix.net/login" },
    package: "https://getomniget.com/connectors/packages/courseflix-0.1.1.omniconnector",
    permissions: [],
    state: "not_installed",
  },
  {
    ...base,
    id: "bunkr",
    name: "Bunkr",
    description: "Whole Bunkr albums (every page) or single files at original quality.",
    version: "0.1.0",
    author: "tonhowtf",
    match: ["https://bunkr.si/**"],
    domains: ["bunkr.cr", "bunkr.si", "bunkr.su"],
    package: "https://getomniget.com/connectors/packages/bunkr-0.1.0.omniconnector",
    category: "files",
    permissions: [],
    state: "installed",
    installed_version: "0.1.0",
  },
];

function scenario() {
  return new URLSearchParams(location.search).get("market") ?? "";
}

function wait(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function list() {
  const mode = scenario();
  await wait(mode === "loading" ? 60_000 : 120);
  const shared = { invalid: [], rejected: [], fetched_at: 1793800000 };
  if (mode === "empty") return { ...shared, entries: [], source: "network", error: null };
  if (mode === "error") return { ...shared, entries: [], source: "none", fetched_at: null, error: "signature: the catalog signature is not valid: preview" };
  if (mode === "offline") return { ...shared, entries, source: "cache", error: "network: https://getomniget.com/connectors/catalog.json: preview" };
  if (mode === "invalid") return { ...shared, entries, source: "network", error: null, invalid: [{ id: "broken", dir: "/preview/connectors/broken", dev: false, error: "this helper needs OmniGet 9.0.0 or newer (this is 1.0.0)" }] };
  return { ...shared, entries, source: "network", error: null };
}

async function install(args: Args) {
  await wait(600);
  if (scenario() === "install-fails") throw "hash: the package does not match the catalog (expected abc, got def)";
  entries = entries.map((e) => (e.id === args.id ? { ...e, state: "installed", installed_version: e.version } : e));
  return { id: args.id };
}

function lookup(args: Args) {
  const url = String(args.url ?? "");
  if (/kiwify/.test(url)) return { opted_out: true, installed: null, catalog: null };
  const id = /hotmart\.com/.test(url) ? "hotmart" : /udemy\.com/.test(url) ? "udemy" : /bunkr/.test(url) ? "bunkr" : /branas\.io/.test(url) ? "branas" : null;
  const entry = entries.find((e) => e.id === id) ?? null;
  const installed = entry && entry.state !== "not_installed"
    ? { id: entry.id, name: entry.name, login_url: (entry.login as { url: string } | undefined)?.url ?? null, dev: false }
    : null;
  return { opted_out: false, installed, catalog: entry };
}

export const previewJobs: ReturnType<typeof finishedJob>[] = [];

function finishedJob(id: number, tree: GdTreeNode, chosen: GdTreeNode[], outDir: string) {
  const drm = chosen.filter((n) => n.drm).length;
  return {
    id,
    title: tree.title,
    out_dir: `${outDir}/${tree.title}`,
    status: "done",
    total: chosen.length,
    done: chosen.length - drm,
    skipped: 0,
    drm,
    failed: 0,
    handed_off: 0,
    cancelled: 0,
    bytes: 0,
    items: chosen.map((n) => ({ id: n.id, title: n.title, path: "", status: n.drm ? "drm" : "done", bytes: 0, error: null })),
  };
}

function startPreviewJob(tree: GdTreeNode, selected: string[] | null, outDir: string) {
  const leaves = (n: GdTreeNode): GdTreeNode[] => (n.children?.length ? n.children.flatMap(leaves) : [n]);
  const chosen = leaves(tree).filter((n) => !selected || selected.includes(n.id));
  if (!chosen.length) throw "nothing selected to download";
  const job = finishedJob(previewJobs.length + 1, tree, chosen, outDir);
  previewJobs.push(job);
  return job;
}

export const marketFixtures: Record<string, (args: Args) => unknown> = {
  gd_market_list: list,
  gd_find: (args) => {
    const url = String(args.url ?? "");
    if (scenario() === "auth-error") {
      throw `resolve: Error: Not signed in. Sign in in the browser, then try again. (${url})`;
    }
    const connector = /udemy/i.test(url) ? "udemy" : /branas/i.test(url) ? "branas" : "hotmart";
    return {
      connector,
      ms: 420,
      items: 8,
      drm: 5,
      logs: [`preview: resolved ${url}`],
      tree: {
        id: "library",
        title: connector === "udemy" ? "Udemy" : connector === "branas" ? "Branas" : "Hotmart Club",
        kind: "folder",
        children: [
          {
            id: "course-1",
            title: "Rust & Tauri Desktop Engineering",
            kind: "folder",
            children: [
              {
                id: "c1-m1",
                title: "01. Architecture & IPC",
                kind: "folder",
                children: [
                  { id: "c1-l1", title: "01. Project structure & workspace crates", kind: "video", source: { format: "hls", url: "https://example.com/1.m3u8" } },
                  { id: "c1-l2", title: "02. Tauri commands & event streams", kind: "video", source: { format: "hls", url: "https://example.com/2.m3u8" } },
                  { id: "c1-l3", title: "Architecture cheatsheet.pdf", kind: "document", source: { format: "direct", url: "https://example.com/cheat.pdf" } },
                ],
              },
              {
                id: "c1-m2",
                title: "02. Performance & Packaging",
                kind: "folder",
                children: [
                  { id: "c1-l4", title: "03. Memory profiling & async streams", kind: "video", source: { format: "hls", url: "https://example.com/3.m3u8" } },
                  { id: "c1-l5", title: "04. Protected bonus session", kind: "video", drm: true },
                ],
              },
            ],
          },
          {
            id: "course-2",
            title: "Design Systems & Modern Svelte 5",
            kind: "folder",
            children: [
              {
                id: "c2-m1",
                title: "01. Runes & Fine-grained Reactivity",
                kind: "folder",
                children: [
                  { id: "c2-l1", title: "01. $state, $derived and $effect", kind: "video", source: { format: "hls", url: "https://example.com/4.m3u8" } },
                  { id: "c2-l2", title: "02. Building accessible Spotlight Cards", kind: "video", source: { format: "hls", url: "https://example.com/5.m3u8" } },
                  { id: "c2-l3", title: "03. Snippets and slots", kind: "video", source: { format: "hls", url: "https://example.com/7.m3u8" } },
                  { id: "c2-l4", title: "04. Protected live review", kind: "video", drm: true },
                  { id: "c2-l5", title: "05. Protected closing session", kind: "video", drm: true },
                ],
              },
            ],
          },
          {
            id: "course-3",
            title: "Local-First AI Agents with MCP",
            kind: "folder",
            children: [
              {
                id: "c3-m1",
                title: "01. Designing Dense Agent Tools",
                kind: "folder",
                children: [
                  { id: "c3-l1", title: "01. Tool schemas & structured outputs", kind: "video", source: { format: "hls", url: "https://example.com/6.m3u8" } },
                ],
              },
            ],
          },
          {
            id: "course-4",
            title: "Fully Protected Masterclass",
            kind: "folder",
            children: [
              {
                id: "c4-m1",
                title: "01. Sessions",
                kind: "folder",
                children: [
                  { id: "c4-l1", title: "01. Protected session one", kind: "video", drm: true },
                  { id: "c4-l2", title: "02. Protected session two", kind: "video", drm: true },
                ],
              },
            ],
          },
        ],
      },
    };
  },
  gd_download: ({ tree, selected, outDir }) => startPreviewJob(tree as GdTreeNode, selected as string[] | null, String(outDir ?? "")),
  gd_jobs_clear: () => {
    previewJobs.length = 0;
    return null;
  },
  gd_market_install: install,
  gd_market_update: install,
  gd_connector_for_url: lookup,
  gd_connector_remove: (args) => {
    entries = entries.map((e) => (e.id === args.id ? { ...e, state: "not_installed", installed_version: null } : e));
    return null;
  },
  gd_connector_options: () => ({
    defs: [{ id: "captions", label: "Caption languages", type: "string", default: "auto", help: "auto, all, none, or a list like en,pt" }],
    values: { captions: "auto" },
  }),
  gd_connector_options_set: () => ({}),
  gd_browser_show: () => ({ tabs: [], mode: "window" }),
};
