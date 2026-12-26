const GIVES_UP = new Set([
  "LINK_REFUSED",
  "LINK_NOT_ALLOWED",
  "LINK_WRONG_DEVICE",
  "LINK_NOT_PRIVATE",
  "LINK_VERSION",
  "LINK_INVALID",
]);

export const WAIT_FOR_NETWORK = 180_000;
export const WAIT_FOR_RESTART = 300_000;

export function retryIn(tries: number, waitedMs: number, limitMs: number): number | null {
  if (waitedMs >= limitMs) return null;
  return Math.min(500 * 2 ** tries, 8_000);
}

export function mayReturn(code: string | undefined): boolean {
  return !GIVES_UP.has(code ?? "");
}
