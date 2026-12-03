import { describe, expect, it } from "vitest";
import { countdownText, pairOutcome, qrDataUrl } from "./phone-app";

describe("phone app pairing helpers", () => {
  it("formats the time left as minutes and seconds", () => {
    expect(countdownText(300_000, 0)).toBe("5:00");
    expect(countdownText(300_000, 235_500)).toBe("1:05");
    expect(countdownText(1_000, 5_000)).toBe("0:00");
  });

  it("tells an open round from a finished one", () => {
    const open = { expiresAt: 10_000, attemptsLeft: 3, voided: false };
    expect(pairOutcome(open, false, 5_000)).toBe("open");
    expect(pairOutcome(open, false, 10_000)).toBe("expired");
    expect(pairOutcome({ ...open, attemptsLeft: 0, voided: true }, false, 5_000)).toBe("voided");
    expect(pairOutcome(null, true, 5_000)).toBe("paired");
    expect(pairOutcome(null, false, 5_000)).toBe("expired");
  });

  it("wraps the QR markup so it can only load as an image", () => {
    const url = qrDataUrl('<svg xmlns="http://www.w3.org/2000/svg"><script>x</script></svg>');
    expect(url.startsWith("data:image/svg+xml;charset=utf-8,")).toBe(true);
    expect(url).not.toContain("<");
  });
});
