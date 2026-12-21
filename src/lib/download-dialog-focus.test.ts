// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { downloadDialogFocus } from "./download-dialog-focus";

function openDetails() {
  const trigger = document.createElement("button");
  trigger.id = "download-details-1";
  const dialog = document.createElement("dialog");
  dialog.showModal = () => { dialog.open = true; };
  dialog.close = () => { dialog.open = false; };
  const close = document.createElement("button");
  const field = document.createElement("textarea");
  dialog.append(close, field);
  document.body.append(trigger, dialog);
  trigger.focus();
  const action = downloadDialogFocus(dialog, () => action.destroy());
  return { trigger, dialog, close, field };
}

function press(key: string, shiftKey = false) {
  const event = new KeyboardEvent("keydown", { key, shiftKey, bubbles: true, cancelable: true });
  document.activeElement?.dispatchEvent(event);
  return event.defaultPrevented;
}

describe("download dialog focus", () => {
  afterEach(() => document.body.replaceChildren());

  it("keeps keyboard navigation inside the current controls and returns to the trigger on Escape", () => {
    const { trigger, dialog, close, field } = openDetails();
    expect(document.activeElement).toBe(close);
    expect(press("Tab", true)).toBe(true);
    expect(document.activeElement).toBe(field);
    field.disabled = true;
    const save = document.createElement("button");
    dialog.append(save);
    save.focus();
    expect(press("Tab")).toBe(true);
    expect(document.activeElement).toBe(close);
    press("Escape");
    expect(dialog.open).toBe(false);
    expect(document.activeElement).toBe(trigger);
    expect(press("Tab")).toBe(false);
  });

  it("returns to the queue when the item was removed", () => {
    const { trigger } = openDetails();
    const search = document.createElement("input");
    search.className = "queue-search";
    trigger.replaceWith(search);
    press("Escape");
    expect(document.activeElement).toBe(search);
  });
});
