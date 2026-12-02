import * as api from "./api";
import type { Brand, SyncReport, SyncStatus } from "./api";

export type Tab = "visual" | "voice" | "strategy";
export const TABS: Tab[] = ["visual", "voice", "strategy"];

type Phase = "loading" | "ready" | "error";
type SaveState = "idle" | "saving" | "saved" | "error";
type SyncState = "idle" | "syncing" | "done" | "error";

const SAVE_DELAY = 450;
const SYNC_DELAY = 2500;

const OFFLINE: SyncStatus = { connected: false, url: "", user: "", lastSync: null, lastError: null };

class BrandingWorkspace {
  phase = $state<Phase>("loading");
  loadError = $state<string | null>(null);
  movedAside = $state<string | null>(null);
  brands = $state<Brand[]>([]);
  activeId = $state<string | null>(null);
  tab = $state<Tab>("visual");
  saveState = $state<SaveState>("idle");
  saveError = $state<string | null>(null);
  status = $state<SyncStatus>(OFFLINE);
  syncState = $state<SyncState>("idle");
  syncError = $state<string | null>(null);
  report = $state<SyncReport | null>(null);
  private saveTimer: ReturnType<typeof setTimeout> | null = null;
  private syncTimer: ReturnType<typeof setTimeout> | null = null;
  private saving: Promise<void> = Promise.resolve();
  private dirty = new Set<string>();

  active = $derived(this.brands.find((b) => b.id === this.activeId) ?? null);

  async load() {
    this.phase = "loading";
    this.loadError = null;
    try {
      const [out, st] = await Promise.all([api.load(), api.status().catch(() => OFFLINE)]);
      this.apply(out.data.brands ?? []);
      this.movedAside = out.moved_aside;
      this.status = st;
      this.phase = "ready";
      if (st.connected) void this.syncNow();
    } catch (e) {
      this.loadError = api.errorText(e);
      this.phase = "error";
    }
  }

  private apply(list: Brand[]) {
    this.brands = list;
    if (!list.some((b) => b.id === this.activeId)) this.activeId = list.find((b) => b.padrao)?.id ?? list[0]?.id ?? null;
  }

  select(id: string) {
    void this.flush();
    this.activeId = id;
  }

  async create(name: string) {
    await this.flush();
    try {
      const b = await api.save({ nome: name });
      this.brands = [b, ...this.brands.map((x) => (b.padrao ? { ...x, padrao: false } : x))];
      this.activeId = b.id;
      this.tab = "visual";
      this.scheduleSync();
    } catch (e) {
      this.saveState = "error";
      this.saveError = api.errorText(e);
    }
  }

  touch() {
    const b = this.active;
    if (!b) return;
    this.dirty.add(b.id);
    this.saveState = "saving";
    if (this.saveTimer) clearTimeout(this.saveTimer);
    this.saveTimer = setTimeout(() => void this.flush(), SAVE_DELAY);
  }

  flush(): Promise<void> {
    if (this.saveTimer) {
      clearTimeout(this.saveTimer);
      this.saveTimer = null;
    }
    this.saving = this.saving.then(() => this.saveDirty());
    return this.saving;
  }

  private async saveDirty() {
    const ids = [...this.dirty];
    this.dirty.clear();
    if (!ids.length) return;
    for (const id of ids) {
      const b = this.brands.find((x) => x.id === id);
      if (!b) continue;
      try {
        const saved = await api.save($state.snapshot(b) as Brand);
        // WHY: keep what the person typed while the save ran; only take the fields the core decides.
        const live = this.brands.find((x) => x.id === id);
        if (live) {
          live.slug = saved.slug;
          live.alterado = saved.alterado;
          live.padrao = saved.padrao;
        }
        if (saved.padrao) for (const o of this.brands) if (o.id !== id) o.padrao = false;
        this.saveState = "saved";
        this.saveError = null;
      } catch (e) {
        this.dirty.add(id);
        this.saveState = "error";
        this.saveError = api.errorText(e);
        return;
      }
    }
    this.scheduleSync();
  }

  makeDefault(id: string) {
    for (const b of this.brands) b.padrao = b.id === id;
    this.dirty.add(id);
    void this.flush();
  }

  async remove(id: string) {
    await this.flush();
    try {
      await api.remove(id);
      const left = this.brands.filter((b) => b.id !== id);
      if (left.length && !left.some((b) => b.padrao)) left[0].padrao = true;
      this.apply(left);
      this.scheduleSync();
    } catch (e) {
      this.saveState = "error";
      this.saveError = api.errorText(e);
    }
  }

  private scheduleSync() {
    if (!this.status.connected) return;
    if (this.syncTimer) clearTimeout(this.syncTimer);
    this.syncTimer = setTimeout(() => void this.syncNow(), SYNC_DELAY);
  }

  async syncNow() {
    if (this.syncState === "syncing") return;
    if (this.syncTimer) clearTimeout(this.syncTimer);
    await this.flush();
    this.syncState = "syncing";
    this.syncError = null;
    try {
      this.report = await api.sync();
      if (!this.dirty.size) {
        const out = await api.load();
        this.apply(out.data.brands ?? []);
      }
      this.syncState = "done";
    } catch (e) {
      this.syncError = api.errorText(e);
      this.syncState = "error";
    }
    this.status = await api.status().catch(() => this.status);
  }

  async connect(url: string, user: string, password: string): Promise<string | null> {
    try {
      this.status = await api.connect(url, user, password);
      void this.syncNow();
      return null;
    } catch (e) {
      return api.errorText(e);
    }
  }

  async disconnect() {
    try {
      this.status = await api.disconnect();
      this.syncState = "idle";
      this.report = null;
    } catch (e) {
      this.syncError = api.errorText(e);
    }
  }

  dispose() {
    if (this.syncTimer) clearTimeout(this.syncTimer);
    void this.flush();
  }
}

export const branding = new BrandingWorkspace();
