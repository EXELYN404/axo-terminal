import { BRAND_ICONS } from "../lib/brand-icons";

/**
 * The official mark for a provider, drawn from the icon set's path data.
 * Monochrome marks inherit the surrounding text colour so they stay legible on
 * both themes; the rest carry their own brand colour.
 */
export function BrandMark({
  id,
  size = 22,
  className,
}: {
  id: string;
  size?: number;
  className?: string;
}) {
  const icon = BRAND_ICONS[id];
  if (!icon) return null;
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      role="img"
      aria-label={icon.title}
      className={className}
      fill="currentColor"
      style={icon.color ? { color: icon.color } : undefined}
      dangerouslySetInnerHTML={{ __html: icon.body }}
    />
  );
}
