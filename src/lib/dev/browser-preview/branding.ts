type Args = Record<string, unknown>;
type Brand = Record<string, any>;

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const now = () => new Date().toISOString();

function make(nome: string, cores: Record<string, string>, extra: Brand = {}): Brand {
  return {
    id: crypto.randomUUID(),
    slug: nome.toLowerCase().replace(/[^a-z0-9]+/g, "-"),
    nome,
    subtitulo: "",
    grupo: "Própria",
    padrao: false,
    estrategia: { proposito: "", visao: "", valores: [], posicionamento: "", territorio: "", inimigoComum: "", icp: "", propostaValor: "", concorrentes: [] },
    verbal: { tagline: "", pitch: "", bio: "", tomDeVoz: "", pilares: [], palavrasUsar: [], palavrasEvitar: [], manifesto: "" },
    visual: { arroba: "", direitos: "© 2026", cores, fontes: { titulo: "Bricolage Grotesque", corpo: "Geist", detalhe: "Geist Mono" }, verificado: false, direcaoArte: "" },
    personalidades: [],
    salvos: [],
    criado: now(),
    alterado: now(),
    ...extra,
  };
}

let brands: Brand[] = [
  make("Verde Norte", { fundo: "#f4f1ea", texto: "#1d2b22", destaque: "#2f7d4f", secundaria: "#c9a227", neutra: "#6b7a70" }, {
    padrao: true,
    chaveMcp: "bkb_3f9a0c1d2e4b5a6978c0d1e2",
    subtitulo: "Consultoria ambiental",
    verbal: { tagline: "Licença ambiental sem susto", pitch: "Cuidamos do licenciamento do começo ao fim, com prazo claro.", bio: "", tomDeVoz: "Técnico e direto", pilares: ["Licenciamento", "Prazos"], palavrasUsar: [], palavrasEvitar: [], manifesto: "" },
  }),
  make("Studio Norte", { fundo: "#111111", texto: "#f5f5f5", destaque: "#ff7a1a", secundaria: "#3b7ff0", neutra: "#8a8a8a" }, { visual: { arroba: "@studionorte", direitos: "© 2026", cores: { fundo: "#111111", texto: "#f5f5f5", destaque: "#ff7a1a", secundaria: "#3b7ff0", neutra: "#8a8a8a" }, fontes: { titulo: "Anton", corpo: "Inter Tight", detalhe: "Geist Mono" }, verificado: false, direcaoArte: "" } }),
];
let status = { connected: false, url: "", user: "", lastSync: null as string | null, lastError: null as string | null };

export const brandingFixtures: Record<string, (args: Args) => unknown> = {
  branding_load: async () => {
    await sleep(120);
    return { data: { version: 1, brands: structuredClone(brands) }, moved_aside: null };
  },
  branding_save: async ({ brand }) => {
    await sleep(60);
    const b = brand as Brand;
    const i = brands.findIndex((x) => x.id === b.id);
    const saved = i >= 0 ? { ...brands[i], ...b, alterado: now() } : make(String(b.nome ?? "Nova marca"), { fundo: "#f5f5f7", texto: "#17181c", destaque: "#0a66ff", secundaria: "#ff5a3c", neutra: "#5a5f6b" });
    if (saved.padrao) brands = brands.map((x) => ({ ...x, padrao: false }));
    if (i >= 0) brands[i] = saved;
    else brands.unshift(saved);
    return structuredClone(saved);
  },
  branding_delete: async ({ id }) => {
    brands = brands.filter((b) => b.id !== id);
    return null;
  },
  branding_status: async () => status,
  branding_connect: async ({ url, user, password }) => {
    await sleep(500);
    if (password !== "preview") throw "Usuário ou senha incorretos.";
    status = { connected: true, url: String(url), user: String(user), lastSync: null, lastError: null };
    return status;
  },
  branding_disconnect: async () => {
    status = { ...status, connected: false };
    return status;
  },
  branding_sync: async () => {
    await sleep(700);
    status = { ...status, lastSync: now() };
    return { pulled: 1, pushed: 1, deletedRemote: 0, droppedLocal: 0, failed: [], at: now() };
  },
};
