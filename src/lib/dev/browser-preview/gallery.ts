import type { LibraryCategory, LibraryItem } from "$lib/gallery/api";

const now = Math.floor(Date.now() / 1000);

const previewCategories: LibraryCategory[] = [
  { id: 1, name: "Engineering", color: "#3b82f6", count: 1, created_at: now - 86400 },
  { id: 2, name: "Web Archives", color: "#10b981", count: 1, created_at: now - 43200 },
];

const previewItems: LibraryItem[] = [
  {
    id: 1,
    kind: "video",
    title: "Rust Async Deep Dive",
    description: "Lock-free channels and structured concurrency",
    source_site: "YouTube",
    source_url: "https://www.youtube.com/watch?v=demo1",
    file_path: "/preview/Downloads/rust-async.mp4",
    thumb_path: "",
    duration_secs: 842,
    size_bytes: 94_000_000,
    width: 1920,
    height: 1080,
    format: "mp4",
    category_id: 1,
    category_name: "Engineering",
    category_locked: false,
    transcript: "[0:00] Today we explore lock-free channels and structured concurrency in Rust.",
    is_clip: false,
    is_live: false,
    tags: ["rust", "async"],
    created_at: now - 3600,
    updated_at: now - 3600,
  },
  {
    id: 2,
    kind: "site",
    title: "Offline Docs Snapshot",
    description: "24 archived resources",
    source_site: "example.com",
    source_url: "https://example.com/docs",
    file_path: "/preview/library/sites/example-docs",
    thumb_path: "",
    duration_secs: null,
    size_bytes: 4_200_000,
    width: null,
    height: null,
    format: "site",
    category_id: 2,
    category_name: "Web Archives",
    category_locked: true,
    transcript: "",
    is_clip: false,
    is_live: false,
    tags: ["site-clone", "docs"],
    created_at: now - 1800,
    updated_at: now - 1800,
  },
];

export const galleryFixtures = {
  library_query: () => ({ items: previewItems, total: previewItems.length }),
  library_get: ({ id }: Record<string, unknown>) =>
    previewItems.find((i) => i.id === Number(id)) ?? previewItems[0],
  library_categories: () => ({
    categories: previewCategories,
    uncategorized_count: 0,
    total_count: previewItems.length,
  }),
  library_category_create: ({ name }: Record<string, unknown>) => ({
    id: 99,
    name: String(name ?? "New"),
    color: "",
    count: 0,
    created_at: now,
  }),
  library_category_rename: ({ id, newName }: Record<string, unknown>) => ({
    id: Number(id ?? 1),
    name: String(newName ?? "Renamed"),
    color: "",
    count: 1,
    created_at: now,
  }),
  library_category_merge: () => 1,
  library_category_delete: () => null,
  library_set_category: () => null,
  library_add_tag: () => null,
  library_remove_tag: () => null,
  library_delete: () => null,
  library_ai_propose: () => ({
    categories: ["Engineering", "Web Archives"],
    assignments: [
      { item_id: 1, category: "Engineering", tags: ["rust", "concurrency"] },
    ],
  }),
  library_ai_apply: () => ({ categories_created: 0, items_updated: 1, tags_added: 2 }),
  library_share_ai: () => ({
    bundle_dir: "/preview/share_ai/demo",
    markdown_path: "/preview/share_ai/demo/context.md",
    markdown: "# Rust Async Deep Dive\n\n[0:00] Demo transcript",
    frames: ["/preview/share_ai/demo/frames/frame_01.jpg"],
    frame_timestamps: [12.0],
    transcript_source: "library",
    copied_to_clipboard: true,
  }),
  library_replay_url: ({ itemId }: Record<string, unknown>) =>
    `http://127.0.0.1:47720/v1/replay/${String(itemId ?? 2)}?token=preview`,
};
