export function downloadDialogFocus(dialog: HTMLDialogElement, onClose: () => void) {
  const trigger = document.activeElement;
  dialog.showModal();
  dialog.querySelector("button")?.focus();

  function onKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) return;
    const active = document.activeElement;
    if (active !== document.body && !dialog.contains(active)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (event.key === "Tab") {
      const controls = dialog.querySelectorAll<HTMLElement>(
        "button:enabled, input:enabled:not([type=hidden]), textarea:enabled, select:enabled, a[href]",
      );
      const first = controls[0];
      const last = controls[controls.length - 1];
      if (active === document.body || active === dialog || active === (event.shiftKey ? first : last)) {
        event.preventDefault();
        (event.shiftKey ? last : first)?.focus();
      }
    }
  }

  window.addEventListener("keydown", onKeydown);
  return {
    destroy() {
      window.removeEventListener("keydown", onKeydown);
      dialog.close();
      const active = document.activeElement;
      if (active !== document.body && !dialog.contains(active)) return;
      const current = trigger?.id ? document.getElementById(trigger.id) : null;
      (current ?? document.querySelector<HTMLElement>(".queue-search, .downloads-empty a"))?.focus();
    },
  };
}
