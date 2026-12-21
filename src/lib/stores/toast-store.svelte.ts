import { addLog } from "./debug-store.svelte";

export type ToastType = "success" | "error" | "info" | "warning";

export type ToastAction = {
  label: string;
  primary?: boolean;
  onClick: () => void | Promise<void>;
};

export type ToastOptions = {
  title?: string;
  duration?: number;
  thumbnail?: string | null;
  actions?: ToastAction[];
  persistent?: boolean;
};

export type ToastItem = {
  id: number;
  type: ToastType;
  title?: string;
  message: string;
  thumbnail?: string | null;
  actions?: ToastAction[];
  durationMs: number;
  createdAt: number;
  closing: boolean;
  paused: boolean;
  remainingMs: number;
  startedAt: number;
};

export type NotificationHistoryEntry = {
  id: number;
  type: ToastType;
  title?: string;
  message: string;
  thumbnail?: string | null;
  actions?: ToastAction[];
  createdAt: number;
  read: boolean;
};

const MAX_VISIBLE = 3;
const MAX_HISTORY = 30;
const DEFAULT_DURATION = 5200;
const ERROR_DURATION = 8500;
const WARNING_DURATION = 6800;

let nextId = 1;
let toasts: ToastItem[] = $state([]);
let modalHosts = $state<symbol[]>([]);
let history: NotificationHistoryEntry[] = $state([]);
let notificationCenterOpen = $state(false);
const timers = new Map<number, ReturnType<typeof setTimeout>>();

export function getToasts(host?: symbol): ToastItem[] {
  return host === modalHosts[modalHosts.length - 1] ? toasts : [];
}

function setModalHosts(next: symbol[]): void {
  const changed = modalHosts[modalHosts.length - 1] !== next[next.length - 1];
  modalHosts = next;
  if (!changed || notificationCenterOpen) return;
  // WHY: Moving the notification can remove a focused button without firing focusout.
  for (const item of toasts) {
    if (item.paused) resumeToast(item.id);
  }
}

export function registerModalToastHost(host: symbol): () => void {
  setModalHosts([...modalHosts, host]);
  return () => setModalHosts(modalHosts.filter((entry) => entry !== host));
}

export function isNotificationCenterOpen(): boolean {
  return notificationCenterOpen;
}

export function setNotificationCenterOpen(open: boolean): void {
  if (notificationCenterOpen === open) return;
  notificationCenterOpen = open;
  if (open) {
    markAllNotificationsRead();
    for (const item of toasts) {
      if (!item.closing && !item.paused) pauseToast(item.id);
    }
  } else {
    for (const item of toasts) {
      if (!item.closing && item.paused) resumeToast(item.id);
    }
  }
}

export function getNotificationHistory(): NotificationHistoryEntry[] {
  return history;
}

export function getUnreadNotificationCount(): number {
  let count = 0;
  for (const item of history) {
    if (!item.read) count++;
  }
  return count;
}

export function markAllNotificationsRead(): void {
  if (!history.some((item) => !item.read)) return;
  history = history.map((item) => (item.read ? item : { ...item, read: true }));
}

export function removeNotificationHistoryItem(id: number): void {
  history = history.filter((item) => item.id !== id);
}

export function clearNotificationHistory(): void {
  history = [];
  dismissAllToasts();
}

function defaultDuration(type: ToastType): number {
  if (type === "error") return ERROR_DURATION;
  if (type === "warning") return WARNING_DURATION;
  return DEFAULT_DURATION;
}

function scheduleDismiss(id: number, ms: number): void {
  const existing = timers.get(id);
  if (existing) clearTimeout(existing);
  if (ms <= 0) return;
  timers.set(
    id,
    setTimeout(() => dismissToast(id), ms),
  );
}

export function showToast(
  type: ToastType,
  message: string,
  durationOrOptions?: number | ToastOptions,
): number {
  const id = nextId++;
  const opts: ToastOptions =
    typeof durationOrOptions === "number"
      ? { duration: durationOrOptions }
      : (durationOrOptions ?? {});
  const durationMs = opts.persistent ? 0 : (opts.duration ?? defaultDuration(type));
  const now = Date.now();

  const logLine = opts.title ? `${opts.title}: ${message}` : message;
  addLog(type === "error" ? "error" : "info", "system", logLine);

  const item: ToastItem = {
    id,
    type,
    title: opts.title,
    message,
    thumbnail: opts.thumbnail ?? null,
    actions: opts.actions,
    durationMs,
    createdAt: now,
    closing: false,
    paused: false,
    remainingMs: durationMs,
    startedAt: now,
  };

  toasts = [...toasts, item];
  history = [
    {
      id,
      type,
      title: opts.title,
      message,
      thumbnail: opts.thumbnail ?? null,
      actions: opts.actions,
      createdAt: now,
      read: false,
    },
    ...history,
  ].slice(0, MAX_HISTORY);

  while (toasts.filter((t) => !t.closing).length > MAX_VISIBLE) {
    const oldest = toasts.find((t) => !t.closing);
    if (oldest) dismissToast(oldest.id);
  }

  if (durationMs > 0) {
    scheduleDismiss(id, durationMs);
  }

  return id;
}

export function pauseToast(id: number): void {
  const target = toasts.find((t) => t.id === id);
  if (!target || target.closing || target.paused || target.durationMs <= 0) return;
  const timer = timers.get(id);
  if (timer) {
    clearTimeout(timer);
    timers.delete(id);
  }
  const elapsed = Date.now() - target.startedAt;
  const remainingMs = Math.max(400, target.remainingMs - elapsed);
  toasts = toasts.map((t) => (t.id === id ? { ...t, paused: true, remainingMs } : t));
}

export function resumeToast(id: number): void {
  const target = toasts.find((t) => t.id === id);
  if (!target || target.closing || !target.paused || target.durationMs <= 0) return;
  const now = Date.now();
  toasts = toasts.map((t) => (t.id === id ? { ...t, paused: false, startedAt: now } : t));
  scheduleDismiss(id, target.remainingMs);
}

export function dismissToast(id: number): void {
  const timer = timers.get(id);
  if (timer) {
    clearTimeout(timer);
    timers.delete(id);
  }

  toasts = toasts.map((t) => (t.id === id ? { ...t, closing: true } : t));

  setTimeout(() => {
    toasts = toasts.filter((t) => t.id !== id);
  }, 220);
}

export function dismissAllToasts(): void {
  for (const t of toasts) {
    if (!t.closing) dismissToast(t.id);
  }
}

export function resetToastsForTest(): void {
  for (const timer of timers.values()) clearTimeout(timer);
  timers.clear();
  toasts = [];
  modalHosts = [];
  history = [];
  notificationCenterOpen = false;
}
