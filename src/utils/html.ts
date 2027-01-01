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
