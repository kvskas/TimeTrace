export function escapeHtml(raw: unknown): string {
  return String(raw ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

const HEX_COLOR_RE = /^#[0-9a-fA-F]{3,8}$/;

export function sanitizeHexColor(raw: unknown, fallback = "#94a3b8"): string {
  const s = typeof raw === "string" ? raw.trim() : "";
  return HEX_COLOR_RE.test(s) ? s : fallback;
}

const IMAGE_DATA_URL_RE =
  /^data:image\/(?:png|jpe?g|webp|gif|bmp|x-icon|vnd\.microsoft\.icon);base64,[A-Za-z0-9+/=\s]+$/i;
const RAW_BASE64_RE = /^[A-Za-z0-9+/=\s]+$/;

export function sanitizeImageDataUrl(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const s = raw.trim();
  if (!s) return null;
  if (s.toLowerCase().startsWith("data:")) {
    return IMAGE_DATA_URL_RE.test(s) ? s : null;
  }
  return RAW_BASE64_RE.test(s) ? `data:image/png;base64,${s}` : null;
}
