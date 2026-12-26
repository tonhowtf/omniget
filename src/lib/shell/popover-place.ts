const WIDTH = 368;
const MAX_HEIGHT = 460;
const MARGIN = 12;
const GAP = 8;

type Rect = { left: number; right: number; top: number; bottom: number };
type Viewport = { width: number; height: number };

export function popoverAbove(anchor: Rect, viewport: Viewport, rtl: boolean): string {
  const width = Math.min(WIDTH, viewport.width - MARGIN * 2);
  const wanted = rtl ? anchor.right - width : anchor.left;
  const left = Math.max(MARGIN, Math.min(wanted, viewport.width - width - MARGIN));
  const above = anchor.top - GAP - MARGIN;
  const below = viewport.height - anchor.bottom - GAP - MARGIN;
  const side = above >= below
    ? `bottom: ${viewport.height - anchor.top + GAP}px`
    : `top: ${anchor.bottom + GAP}px`;
  return `left: ${left}px; ${side}; max-height: ${Math.min(MAX_HEIGHT, Math.max(above, below))}px`;
}
