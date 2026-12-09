// Theme preference: "system" follows the OS, "light" / "dark" are explicit. Stored under "department-theme"
// (values saved before "system" existed were only "light" or "dark", so they stay valid). public/theme-init.js applies it before first paint.
export type ThemePref = "light" | "dark" | "system";
export type Theme = "light" | "dark";
export const THEME_KEY = "department-theme";
export const themePrefs: readonly ThemePref[] = ["system", "light", "dark"];

/** Anything unknown (or nothing saved) means "system". */
export function parseThemePref(value: string | null | undefined): ThemePref {
  return value === "light" || value === "dark" ? value : "system";
}
export function resolveTheme(pref: ThemePref, systemDark: boolean): Theme {
  return pref === "system" ? (systemDark ? "dark" : "light") : pref;
}
/** The quick toggle always sets an explicit choice: the opposite of what is on screen now. */
export function toggledPref(current: Theme): Theme {
  return current === "dark" ? "light" : "dark";
}
