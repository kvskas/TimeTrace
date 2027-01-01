import { sanitizeHexColor, sanitizeImageDataUrl } from "../utils/html";

interface AppIconProps {
  iconBase64?: string | null;
  name: string;
  color?: string;
  size?: number;
}

export function AppIcon({ iconBase64, name, color = "#6366f1", size = 24 }: AppIconProps) {
  const safeSrc = sanitizeImageDataUrl(iconBase64);
  if (safeSrc) {
    return (
      <img
        src={safeSrc}
        alt={name}
        width={size}
        height={size}
        className="shrink-0 rounded-md object-contain"
        style={{ width: size, height: size }}
      />
    );
  }

  const safeColor = sanitizeHexColor(color, "#6366f1");
  const initial = (name.trim()[0] || "?").toUpperCase();
  return (
    <span
      className="inline-flex shrink-0 items-center justify-center rounded-md font-semibold text-white select-none"
      style={{
        width: size,
        height: size,
        backgroundColor: safeColor,
        fontSize: Math.max(10, Math.round(size * 0.48)),
      }}
    >
      {initial}
    </span>
  );
}
