/** @type {NonNullable<NonNullable<NonNullable<Parameters<typeof import('@sveltejs/kit/vite').sveltekit>[0]>['csp']>['directives']>} */
export const contentPolicy = {
  "script-src": ["self", "wasm-unsafe-eval"],
  "worker-src": ["self", "blob:"],
  "object-src": ["none"],
  "base-uri": ["self"],
};
