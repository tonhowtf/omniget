export type PhonePairing = { expiresAt: number; attemptsLeft: number; voided: boolean };

export type PairOutcome = "open" | "paired" | "expired" | "voided";

export function countdownText(expiresAt: number, now: number): string {
  const total = Math.max(0, Math.ceil((expiresAt - now) / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

export function pairOutcome(pairing: PhonePairing | null, deviceAdded: boolean, now: number): PairOutcome {
  if (!pairing) return deviceAdded ? "paired" : "expired";
  if (pairing.voided) return "voided";
  return now >= pairing.expiresAt ? "expired" : "open";
}

export function qrDataUrl(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}
