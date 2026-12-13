// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { confirmationFocus } from "./confirmation-focus";

function openConfirmation() {
  const trigger = document.createElement("button");
  const dialog = document.createElement("div");
  const cancel = document.createElement("button");
  const confirm = document.createElement("button");
  dialog.append(cancel, confirm);
  document.body.append(trigger, dialog);
  trigger.focus();
  const action = confirmationFocus(dialog, trigger);
  return { trigger, cancel, confirm, close: action.destroy };
}

function tab(shiftKey = false) {
  const event = new KeyboardEvent("keydown", { key: "Tab", shiftKey, bubbles: true, cancelable: true });
  document.activeElement?.dispatchEvent(event);
  return event.defaultPrevented;
}

describe("confirmation dialog focus", () => {
  afterEach(() => document.body.replaceChildren());

  it("starts on cancel, wraps Tab in both directions and restores the invoking button", () => {
    const { trigger, cancel, confirm, close } = openConfirmation();
    expect(document.activeElement).toBe(cancel);
    expect(tab(true)).toBe(true);
    expect(document.activeElement).toBe(confirm);
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(cancel);
    close();
    expect(document.activeElement).toBe(trigger);
    expect(tab()).toBe(false);
  });

  it("does not let Tab reach the page while both buttons are disabled", () => {
    const { cancel, confirm, close } = openConfirmation();
    cancel.disabled = true;
    confirm.disabled = true;
    cancel.blur();
    expect(tab()).toBe(true);
    close();
    expect(tab()).toBe(false);
  });

  it("does not take focus away from a new dialog", () => {
    const { close } = openConfirmation();
    const next = document.createElement("button");
    document.body.append(next);
    next.focus();
    close();
    expect(document.activeElement).toBe(next);
  });
});
