export function trackFocusReplacement(trigger?: EventTarget | null) {
  if (!(trigger instanceof HTMLButtonElement) || trigger !== document.activeElement) return;
  let moved = false;
  const onFocus = () => { moved = true; };
  document.addEventListener("focusin", onFocus, { once: true });
  return (replacement: HTMLElement | null) => {
    document.removeEventListener("focusin", onFocus);
    if (!moved && !trigger.isConnected && document.activeElement === document.body) replacement?.focus();
  };
}
