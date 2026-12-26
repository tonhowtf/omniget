const COMPUTER_WINDOW_ROUTES = [
  "/computer",
  "/computer-files",
  "/computer-guests",
  "/computer-ink",
] as const;

const BARE_WINDOW_ROUTES = [
  "/pet",
  "/limits-strip",
  "/usage-panel",
  "/quick-panel",
  "/omni",
  ...COMPUTER_WINDOW_ROUTES,
] as const;

function among(routes: readonly string[], pathname: string): boolean {
  const path = pathname.length > 1 ? pathname.replace(/\/+$/, "") : pathname;
  return routes.includes(path);
}

export function isBareWindow(pathname: string): boolean {
  return among(BARE_WINDOW_ROUTES, pathname);
}

export function isComputerWindow(pathname: string): boolean {
  return among(COMPUTER_WINDOW_ROUTES, pathname);
}
