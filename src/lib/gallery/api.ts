import { invoke } from "@tauri-apps/api/core";

export type MediaKind = "video" | "audio" | "image" | "page" | "site";

export interface LibraryItem {
  id: number;
  kind: MediaKind;
  title: string;
  description: string;
  source_site: string;
  source_url: string;
  file_path: string;
  thumb_path: string;
  duration_secs: number | null;
  size_bytes: number;
  width: number | null;
  height: number | null;
  format: string;
  category_id: number | null;
  category_name: string | null;
  category_locked: boolean;
  transcript: string;
  is_clip: boolean;
  is_live: boolean;
  tags: string[];
  created_at: number;
  updated_at: number;
}

export interface LibraryCategory {
  id: number;
  name: string;
  color: string;
  count: number;
  created_at: number;
}

export interface CategoriesSummary {
  categories: LibraryCategory[];
  uncategorized_count: number;
  total_count: number;
}

export interface LibraryQuery {
  q?: string;
  kind?: string;
  site?: string;
  category_id?: number;
  uncategorized?: boolean;
  tag?: string;
  days?: number;
  limit?: number;
  offset?: number;
}

export interface LibraryPage {
  items: LibraryItem[];
  total: number;
}

export interface AiAssignment {
  item_id: number;
  category: string;
  tags: string[];
}

export interface AiOrganizePlan {
  categories: string[];
  assignments: AiAssignment[];
}

export interface AiApplyResult {
  categories_created: number;
  items_updated: number;
  tags_added: number;
}

export interface ShareBundle {
  bundle_dir: string;
  markdown_path: string;
  markdown: string;
  frames: string[];
  frame_timestamps: number[];
  transcript_source: string | null;
  copied_to_clipboard: boolean;
}

export function formatDuration(secs: number | null): string {
  if (secs == null || !Number.isFinite(secs) || secs <= 0) return "";
  const total = Math.floor(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h > 0
    ? `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`
    : `${m}:${String(s).padStart(2, "0")}`;
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx += 1;
  }
  return `${value >= 10 || idx === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[idx]}`;
}

export async function queryLibrary(query: LibraryQuery): Promise<LibraryPage> {
  return invoke<LibraryPage>("library_query", { query });
}

export async function listCategories(): Promise<CategoriesSummary> {
  return invoke<CategoriesSummary>("library_categories");
}

export async function createCategory(name: string, color = ""): Promise<LibraryCategory> {
  return invoke<LibraryCategory>("library_category_create", { name, color });
}

export async function renameCategory(id: number, newName: string): Promise<LibraryCategory> {
  return invoke<LibraryCategory>("library_category_rename", { id, newName });
}

export async function mergeCategories(fromId: number, intoId: number): Promise<number> {
  return invoke<number>("library_category_merge", { fromId, intoId });
}

export async function deleteCategory(id: number): Promise<void> {
  return invoke<void>("library_category_delete", { id });
}

export async function setItemCategory(
  itemId: number,
  categoryId: number | null,
  categoryName?: string
): Promise<void> {
  return invoke<void>("library_set_category", {
    itemId,
    categoryId,
    categoryName: categoryName ?? null,
  });
}

export async function addItemTag(itemId: number, tag: string): Promise<void> {
  return invoke<void>("library_add_tag", { itemId, tag });
}

export async function removeItemTag(itemId: number, tag: string): Promise<void> {
  return invoke<void>("library_remove_tag", { itemId, tag });
}

export async function deleteLibraryItem(id: number, trashFile = false): Promise<void> {
  return invoke<void>("library_delete", { id, trashFile });
}

export async function proposeAiOrganization(): Promise<AiOrganizePlan> {
  return invoke<AiOrganizePlan>("library_ai_propose");
}

export async function applyAiOrganization(plan: AiOrganizePlan): Promise<AiApplyResult> {
  return invoke<AiApplyResult>("library_ai_apply", { plan });
}

export async function shareItemToAi(itemId: number, maxFrames = 8): Promise<ShareBundle> {
  return invoke<ShareBundle>("library_share_ai", {
    itemId,
    filePath: null,
    maxFrames,
    copyToClipboard: true,
  });
}

export async function getReplayUrl(itemId: number): Promise<string> {
  return invoke<string>("library_replay_url", { itemId });
}

export async function convertLibraryItem(filePath: string, action: string): Promise<{ output_path: string }> {
  return invoke<{ output_path: string }>("video_op_preset", {
    input: filePath,
    action,
    start: null,
    end: null,
  });
}
