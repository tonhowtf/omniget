// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { radioKeydown, radioStep, rovingIndex } from "./radio-group";

describe("radio groups", () => {
  it("wraps with arrows and jumps with Home and End", () => {
    expect(radioStep("ArrowRight", 2, 3)).toBe(0);
    expect(radioStep("ArrowLeft", 0, 3)).toBe(2);
    expect(radioStep("ArrowDown", 0, 3)).toBe(1);
    expect(radioStep("ArrowUp", 1, 3)).toBe(0);
    expect(radioStep("Home", 2, 3)).toBe(0);
    expect(radioStep("End", 0, 3)).toBe(2);
    expect(radioStep("a", 0, 3)).toBeNull();
    expect(radioStep("ArrowRight", -1, 3)).toBe(1);
  });

  it("keeps one stop in the tab order", () => {
    expect(rovingIndex(["a", "b"], "b")).toBe(1);
    expect(rovingIndex(["a", "b"], "z")).toBe(0);
  });
});

describe("radio keyboard focus", () => {
  afterEach(() => document.body.replaceChildren());

  function press(key: string, options: KeyboardEventInit = {}, direction = "ltr") {
    const group = document.createElement("div");
    group.setAttribute("role", "radiogroup");
    document.body.append(group);
    const values = ["a", "b", "c"];
    let selected = "b";
    const buttons = values.map((value) => {
      const button = document.createElement("button");
      button.setAttribute("role", "radio");
      button.style.direction = direction;
      button.addEventListener("keydown", (e) => radioKeydown(e, values, value, (next) => { selected = next; }));
      group.append(button);
      return button;
    });
    buttons[1].focus();
    const event = new KeyboardEvent("keydown", { key, cancelable: true, ...options });
    buttons[1].dispatchEvent(event);
    expect(document.activeElement).toBe(buttons[values.indexOf(selected)]);
    return [selected, event.defaultPrevented];
  }

  it("moves focus with selection and follows the horizontal writing direction", () => {
    expect(press("ArrowRight")).toEqual(["c", true]);
    expect(press("ArrowRight", {}, "rtl")).toEqual(["a", true]);
    expect(press("ArrowLeft", {}, "rtl")).toEqual(["c", true]);
    expect(press("ArrowDown", {}, "rtl")).toEqual(["c", true]);
  });

  it("leaves modifier shortcuts, composing and Tab alone", () => {
    expect(press("Tab")).toEqual(["b", false]);
    for (const options of [{ ctrlKey: true }, { altKey: true }, { metaKey: true }, { isComposing: true }]) {
      expect(press("ArrowLeft", options)).toEqual(["b", false]);
    }
  });
});
