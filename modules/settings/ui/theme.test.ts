// Run: node --experimental-strip-types --test modules/settings/ui/theme.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {parseThemePref,resolveTheme,toggledPref} from "./theme.ts";

test("a missing or unknown saved value means system", () => {
  assert.equal(parseThemePref(null), "system");
  assert.equal(parseThemePref(undefined), "system");
  assert.equal(parseThemePref("purple"), "system");
  assert.equal(parseThemePref("system"), "system");
});
test("themes saved before the system option keep working", () => {
  assert.equal(parseThemePref("light"), "light");
  assert.equal(parseThemePref("dark"), "dark");
});
test("system follows the OS and explicit choices ignore it", () => {
  assert.equal(resolveTheme("system", true), "dark");
  assert.equal(resolveTheme("system", false), "light");
  assert.equal(resolveTheme("light", true), "light");
  assert.equal(resolveTheme("dark", false), "dark");
});
test("the quick toggle flips what is on screen", () => {
  assert.equal(toggledPref("dark"), "light");
  assert.equal(toggledPref("light"), "dark");
});
