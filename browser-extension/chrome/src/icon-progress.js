export function renderProgressIconData(percent, size = 32, accent = "#F04E23") {
  if (typeof OffscreenCanvas === "undefined") return null;
  const canvas = new OffscreenCanvas(size, size);
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  const cx = size / 2;
  const cy = size / 2;
  const radius = size * 0.4;
  const lineWidth = Math.max(2, size * 0.12);

  ctx.clearRect(0, 0, size, size);

  ctx.beginPath();
  ctx.arc(cx, cy, radius, 0, Math.PI * 2);
  ctx.fillStyle = "#18181b";
  ctx.fill();

  ctx.beginPath();
  ctx.arc(cx, cy, radius, 0, Math.PI * 2);
  ctx.strokeStyle = "rgba(255,255,255,0.22)";
  ctx.lineWidth = lineWidth;
  ctx.stroke();

  const clamped = Math.max(0, Math.min(100, Number(percent) || 0));
  const startAngle = -Math.PI / 2;
  const endAngle = startAngle + (Math.PI * 2 * clamped) / 100;

  ctx.beginPath();
  ctx.arc(cx, cy, radius, startAngle, endAngle);
  ctx.strokeStyle = accent;
  ctx.lineWidth = lineWidth;
  ctx.lineCap = "round";
  ctx.stroke();

  const arrowH = size * 0.28;
  ctx.strokeStyle = "#ffffff";
  ctx.lineWidth = Math.max(1.5, size * 0.08);
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.beginPath();
  ctx.moveTo(cx, cy - arrowH * 0.65);
  ctx.lineTo(cx, cy + arrowH * 0.55);
  ctx.moveTo(cx - arrowH * 0.55, cy + arrowH * 0.05);
  ctx.lineTo(cx, cy + arrowH * 0.6);
  ctx.lineTo(cx + arrowH * 0.55, cy + arrowH * 0.05);
  ctx.stroke();

  return ctx.getImageData(0, 0, size, size);
}

export async function updateActionProgressRing(activePercent) {
  if (typeof chrome === "undefined" || !chrome.action?.setIcon) return false;
  if (activePercent === null || activePercent === undefined) return false;
  const img16 = renderProgressIconData(activePercent, 16);
  const img32 = renderProgressIconData(activePercent, 32);
  if (!img16 || !img32) return false;
  try {
    await chrome.action.setIcon({ imageData: { 16: img16, 32: img32 } });
    return true;
  } catch {
    return false;
  }
}
