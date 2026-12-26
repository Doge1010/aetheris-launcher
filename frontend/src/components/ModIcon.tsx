import { useEffect, useState } from "react";

interface ModIconProps {
  /** Resolved project icon URL, when the backend found one. */
  src?: string | null;
  /** Used for the letter fallback and as the tooltip. */
  name: string;
  size?: "sm" | "md";
  className?: string;
}

/**
 * Mod thumbnail for installed-mod rows: shows the project icon when known and
 * falls back to the mod's initial when there is no icon or it fails to load.
 */
export function ModIcon({ src, name, size = "sm", className = "" }: ModIconProps) {
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    setFailed(false);
  }, [src]);

  const dims =
    size === "md"
      ? "h-9 w-9 rounded-lg text-sm"
      : "h-7 w-7 rounded-md text-[11px]";

  if (src && !failed) {
    return (
      <img
        src={src}
        alt=""
        loading="lazy"
        onError={() => setFailed(true)}
        title={name}
        className={`${dims} shrink-0 object-cover ${className}`}
      />
    );
  }
  return (
    <span
      aria-hidden="true"
      title={name}
      className={`${dims} flex shrink-0 items-center justify-center bg-accent/15 font-bold text-accent ${className}`}
    >
      {name.slice(0, 1).toUpperCase()}
    </span>
  );
}
