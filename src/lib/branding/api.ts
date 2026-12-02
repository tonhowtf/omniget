import { invoke } from "@tauri-apps/api/core";

export type ColorRole = "fundo" | "texto" | "destaque" | "secundaria" | "neutra";
export const COLOR_ROLES: ColorRole[] = ["fundo", "texto", "destaque", "secundaria", "neutra"];
export type FontRole = "titulo" | "corpo" | "detalhe";
export const FONT_ROLES: FontRole[] = ["titulo", "corpo", "detalhe"];

export type Brand = {
  id: string;
  slug: string;
  nome: string;
  subtitulo: string;
  grupo: string;
  padrao: boolean;
  chaveMcp?: string;
  estrategia: {
    proposito: string;
    visao: string;
    valores: string[];
    posicionamento: string;
    territorio: string;
    inimigoComum: string;
    icp: string;
    propostaValor: string;
    concorrentes: string[];
  };
  verbal: {
    tagline: string;
    pitch: string;
    bio: string;
    tomDeVoz: string;
    pilares: string[];
    palavrasUsar: string[];
    palavrasEvitar: string[];
    manifesto: string;
  };
  visual: {
    arroba: string;
    direitos: string;
    cores: Record<ColorRole, string>;
    fontes: Record<FontRole, string>;
    logo?: string;
    avatar?: string;
    verificado: boolean;
    direcaoArte: string;
    [key: string]: unknown;
  };
  criado: string;
  alterado: string;
  [key: string]: unknown;
};

export type BrandFile = { version: number; brands: Brand[] };
export type LoadOutcome = { data: BrandFile; moved_aside: string | null };
export type SyncStatus = { connected: boolean; url: string; user: string; lastSync: string | null; lastError: string | null };
export type SyncReport = { pulled: number; pushed: number; deletedRemote: number; droppedLocal: number; failed: string[]; at: string };

export const load = () => invoke<LoadOutcome>("branding_load");
export const save = (brand: Partial<Brand>) => invoke<Brand>("branding_save", { brand });
export const remove = (id: string) => invoke<void>("branding_delete", { id });
export const status = () => invoke<SyncStatus>("branding_status");
export const connect = (url: string, user: string, password: string) => invoke<SyncStatus>("branding_connect", { url, user, password });
export const disconnect = () => invoke<SyncStatus>("branding_disconnect");
export const sync = () => invoke<SyncReport>("branding_sync");

export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (error && typeof error === "object" && "message" in error) return String((error as { message: unknown }).message);
  return String(error);
}

export const MAX_IMAGE_BYTES = 600 * 1024;

// blueperiod renders data: URLs as they are, so the logo travels inside the brand.
export function readImage(file: File): Promise<string> {
  if (file.size > MAX_IMAGE_BYTES) return Promise.reject(new Error("too_big"));
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject(r.error ?? new Error("read"));
    r.readAsDataURL(file);
  });
}

export function splitList(text: string): string[] {
  return text
    .split(/[\n,;]/)
    .map((s) => s.trim())
    .filter(Boolean)
    .slice(0, 40);
}

// Local images only show up in the browser that holds them, so they are shown as empty here.
export function imageSrc(ref: string | undefined): string | null {
  if (!ref || ref.startsWith("midia:")) return null;
  return ref;
}
