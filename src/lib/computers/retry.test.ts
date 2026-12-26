import { describe, expect, it } from "vitest";
import { mayReturn, retryIn } from "./retry";

describe("coming back after a lost connection", () => {
  it("tries quickly at first and then every few seconds", () => {
    expect([0, 1, 2, 3, 4, 9].map((n) => retryIn(n, 0, 1000))).toEqual([500, 1000, 2000, 4000, 8000, 8000]);
  });

  it("stops when it took too long", () => {
    expect(retryIn(3, 180_000, 180_000)).toBeNull();
  });

  it("does not insist when the owner said no", () => {
    expect(mayReturn("LINK_REFUSED")).toBe(false);
    expect(mayReturn("LINK_WRONG_DEVICE")).toBe(false);
    expect(mayReturn("LINK_UNREACHABLE")).toBe(true);
    expect(mayReturn(undefined)).toBe(true);
  });
});
