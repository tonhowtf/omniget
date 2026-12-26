import { describe, expect, it } from "vitest";
import { isBareWindow, isComputerWindow } from "./bare-window";

describe("windows without the app around them", () => {
  it("tells a remote control window from the page that lists the computers", () => {
    for (const path of ["/computer", "/computer/", "/computer-files", "/computer-guests", "/computer-ink"]) {
      expect(isBareWindow(path), path).toBe(true);
      expect(isComputerWindow(path), path).toBe(true);
    }
    for (const path of ["/", "/computers", "/computers/projects"]) {
      expect(isBareWindow(path), path).toBe(false);
      expect(isComputerWindow(path), path).toBe(false);
    }
    expect(isBareWindow("/pet")).toBe(true);
    expect(isComputerWindow("/pet")).toBe(false);
  });
});
