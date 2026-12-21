// @vitest-environment jsdom
import { afterEach, expect, it } from "vitest";
import { trackFocusReplacement } from "./focus-replacement";

afterEach(() => document.body.replaceChildren());

function submit() {
  const button = document.createElement("button");
  const link = document.createElement("a");
  link.href = "/downloads";
  document.body.append(button, link);
  button.focus();
  const finish = trackFocusReplacement(button);
  button.remove();
  return { link, finish };
}

it("focuses the confirmation when the focused submit button disappears", () => {
  const { link, finish } = submit();
  finish?.(link);
  expect(document.activeElement).toBe(link);
});

it("keeps focus on a retry action until it is replaced by the confirmation", () => {
  const { link, finish } = submit();
  const retry = document.createElement("button");
  document.body.append(retry);
  finish?.(retry);
  expect(document.activeElement).toBe(retry);
  const cancel = trackFocusReplacement(retry);
  cancel?.(link);
  expect(document.activeElement).toBe(retry);
  const sent = trackFocusReplacement(retry);
  retry.remove();
  sent?.(link);
  expect(document.activeElement).toBe(link);
});

it("does not steal focus after the user has moved on, even if the next control also disappeared", () => {
  const { link, finish } = submit();
  const other = document.createElement("input");
  document.body.append(other);
  other.focus();
  other.remove();
  finish?.(link);
  expect(document.activeElement).toBe(document.body);
  expect(trackFocusReplacement()).toBeUndefined();
});
