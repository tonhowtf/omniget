import * as api from "./api";
import type { Brand } from "./api";

export type Tab = "visual" | "voice" | "strategy";
export const TABS: Tab[] = ["visual", "voice", "strategy"];

type Phase = "loading" | "ready" | "error";
type SaveState = "idle" | "saving" | "saved" | "error";

const SAVE_DELAY = 450;

class BrandingWorkspace {
  phase = $state<Phase>("loading");
  loadError = $state<string | null>(null);
  movedAside = $state<string | null>(null);
  brands = $state<Brand[]>([]);
  activeId = $state<string | null>(null);
  tab = $state<Tab>("visual");
  saveState = $state<SaveState>("idle");
  saveError = $state<string | null>(null);
  private saveTimer: ReturnType<typeof setTimeout> | null = null;
  private saving: Promise<void> = Promise.resolve();
  private dirty = new Set<string>();

  active = $derived(this.brands.find((b) => b.id === this.activeId) ?? null);

  async load() {
    this.phase = "loading";
    this.loadError = null;
    try {
      const out = await api.load();
      this.apply(out.data.brands ?? []);
      this.movedAside = out.moved_aside;
      this.phase = "ready";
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
    } catch (e) {
      this.saveState = "error";
      this.saveError = api.errorText(e);
    }
  }

  dispose() {
    void this.flush();
  }
}

export const branding = new BrandingWorkspace();
