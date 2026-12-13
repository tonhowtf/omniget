export function confirmationFocus(dialog: HTMLElement, trigger: HTMLButtonElement) {
  const buttons = dialog.querySelectorAll("button");
  buttons[0]?.focus();

  function onKeydown(event: KeyboardEvent) {
    if (event.key !== "Tab" || event.defaultPrevented) return;
    const active = document.activeElement;
    if (active !== document.body && !dialog.contains(active)) return;
    const enabled = Array.from(buttons).filter((button) => !button.disabled);
    const first = enabled[0];
    const last = enabled.at(-1);
    if (!first || !last) {
      event.preventDefault();
    } else if (active === document.body || active === (event.shiftKey ? first : last)) {
      event.preventDefault();
      (event.shiftKey ? last : first).focus();
    }
  }

  window.addEventListener("keydown", onKeydown);
  return {
    destroy() {
      window.removeEventListener("keydown", onKeydown);
      const active = document.activeElement;
      if (trigger.isConnected && (active === document.body || dialog.contains(active))) trigger.focus();
    },
  };
}
