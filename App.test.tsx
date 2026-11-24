// The Rust root tested from TypeScript: `nsh test` runs this file headless
// in a runner it builds with the crate, and `nsh test --target web` runs the
// same steps in a headless browser against the web build. `open(".")` starts
// the root (`nsh.json` "root").
import { expect, open, test } from "nsh/test";

const HERO = "All your music. Every source. One player.";

test("a desktop-sized window has the sidebar", async () => {
  const app = await open(".", { width: 1280, height: 820 });
  await app.waitFor(HERO);
  await app.waitFor("label:Show or hide the sidebar");
  expect(app.count("id:tab-bar")).toBe(0);
  await app.press("label:Library");
  await app.waitFor("Nothing here yet");
});

test("a phone-sized window has tabs, and More for the other pages", async () => {
  const app = await open(".", { width: 390, height: 844 });
  await app.waitFor(HERO);
  expect(app.count("label:Show or hide the sidebar")).toBe(0);
  await app.press("id:tab-bar >> label:Library");
  await app.waitFor("Nothing here yet");

  await app.press("id:tab-bar >> label:More");
  await app.waitFor("id:more-sheet");
  await app.press("id:more-sheet >> label:Recently played");
  await app.waitFor("Nothing played yet");
  await app.waitUntil(() => !app.shows("id:more-sheet"));

  await app.press("id:tab-bar >> label:More");
  await app.press("id:more-sheet >> label:Settings");
  await app.waitFor("Black iron and blood red.");
});

test("the layout follows the window from desktop to phone", async () => {
  const app = await open(".", { width: 1280, height: 820 });
  await app.waitFor("label:Show or hide the sidebar");
  await app.setViewport(390, 844);
  await app.waitFor("id:tab-bar");
  expect(app.count("label:Show or hide the sidebar")).toBe(0);
});
