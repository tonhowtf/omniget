export interface VisibleIntervalOptions {
  runOnVisible?: boolean;
}

export function visibleInterval(
  fn: () => void,
  ms: number,
  options: VisibleIntervalOptions = {},
): () => void {
  const { runOnVisible = false } = options;
  let timer: ReturnType<typeof setInterval> | null = null;

  function start() {
    if (timer !== null) return;
    timer = setInterval(fn, ms);
  }

  function stop() {
    if (timer === null) return;
    clearInterval(timer);
    timer = null;
  }

  function onVisibilityChange() {
    if (document.hidden) {
      stop();
    } else {
      if (runOnVisible) fn();
      start();
    }
  }

  if (typeof document !== "undefined") {
    if (!document.hidden) start();
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      stop();
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }

  start();
  return stop;
}

export function syncDocumentHiddenClass(): () => void {
  if (typeof document === "undefined") return () => {};
  const apply = () => {
    document.documentElement.classList.toggle("app-hidden", document.hidden);
  };
  apply();
  document.addEventListener("visibilitychange", apply);
  return () => {
    document.removeEventListener("visibilitychange", apply);
    document.documentElement.classList.remove("app-hidden");
  };
}
