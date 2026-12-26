import { useEffect } from "react";
import type { ThemeSettings } from "../types/launcher";

function hexToRgbTriplet(hex: string): string {
  const clean = hex.replace("#", "");
  if (clean.length !== 6) {
    return "59 130 246";
  }
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  if ([r, g, b].some(Number.isNaN)) {
    return "59 130 246";
  }
  return `${r} ${g} ${b}`;
}

export function useTheme(theme: ThemeSettings | undefined) {
  useEffect(() => {
    const root = document.documentElement;
    const mode = theme?.mode ?? "dark";
    const accent = theme?.accentColor ?? "#3b82f6";
    const reducedMotion = theme?.reducedMotion ?? false;

    const applyDarkClass = (isDark: boolean) => {
      root.classList.toggle("dark", isDark);
    };

    if (mode === "system") {
      const mq = window.matchMedia("(prefers-color-scheme: dark)");
      applyDarkClass(mq.matches);
      const onChange = (e: MediaQueryListEvent) => applyDarkClass(e.matches);
      mq.addEventListener("change", onChange);
      root.style.setProperty("--accent-rgb", hexToRgbTriplet(accent));
      root.classList.toggle("reduced-motion", reducedMotion);
      return () => mq.removeEventListener("change", onChange);
    }

    applyDarkClass(mode === "dark");
    root.style.setProperty("--accent-rgb", hexToRgbTriplet(accent));
    root.classList.toggle("reduced-motion", reducedMotion);
  }, [theme?.mode, theme?.accentColor, theme?.reducedMotion]);
}
