export function radioStep(key: string, index: number, length: number): number | null {
  if (length <= 0) return null;
  const from = index < 0 ? 0 : index;
  switch (key) {
    case "ArrowRight":
    case "ArrowDown":
      return (from + 1) % length;
    case "ArrowLeft":
    case "ArrowUp":
      return (from - 1 + length) % length;
    case "Home":
      return 0;
    case "End":
      return length - 1;
    default:
      return null;
  }
}

export function rovingIndex<T>(values: readonly T[], current: T): number {
  return Math.max(0, values.indexOf(current));
}

export function radioKeydown<T>(e: KeyboardEvent, values: readonly T[], current: T, pick: (value: T) => void): void {
  if (e.defaultPrevented || e.isComposing || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
  const target = e.currentTarget as HTMLElement | null;
  let key = e.key;
  if (target && (key === "ArrowLeft" || key === "ArrowRight") && getComputedStyle(target).direction === "rtl") {
    key = key === "ArrowLeft" ? "ArrowRight" : "ArrowLeft";
  }
  const next = radioStep(key, values.indexOf(current), values.length);
  if (next === null) return;
  e.preventDefault();
  pick(values[next]);
  const group = target?.closest('[role="radiogroup"]');
  group?.querySelectorAll<HTMLElement>('[role="radio"]')[next]?.focus();
}
