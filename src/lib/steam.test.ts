// Run with `npm run test:ui`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { parseSteamAppId, searchSteamRows, steamAppOf, steamImportItems, steamLabel, steamRows, tickRows } from "./steam.ts";
import type { SteamFound } from "./types.ts";

test("Steam app IDs from numbers and links (same cases as the backend's parse_app_id)", () => {
  assert.equal(parseSteamAppId("812560"), 812560);
  assert.equal(parseSteamAppId("  427980 "), 427980);
  assert.equal(parseSteamAppId("https://store.steampowered.com/app/812560/CROSSCHANNEL_Steam_Edition/"), 812560);
  assert.equal(parseSteamAppId("https://store.steampowered.com/app/812560"), 812560);
  assert.equal(parseSteamAppId("http://steamcommunity.com/app/427980?l=english"), 427980);
  assert.equal(parseSteamAppId("https://steamdb.info/app/628730/"), 628730);
  assert.equal(parseSteamAppId("steam://rungameid/812560"), 812560);
  assert.equal(parseSteamAppId("steam://run/812560//"), 812560);
  for (const bad of ["", "0", "-5", "abc", "12 34", "99999999999", "https://example.com/app/812560", "https://store.steampowered.com/sub/1234", "v812560"])
    assert.equal(parseSteamAppId(bad), null, bad);
});

test("a release's Steam app comes from its steam store link only", () => {
  const link = (name: string, url: string) => ({ name, url, label: name });
  assert.equal(steamAppOf([link("jastusa", "https://jastusa.com/games/x"), link("steam", "https://store.steampowered.com/app/812560")]), 812560);
  assert.equal(steamAppOf([link("jastusa", "https://store.steampowered.com/app/1")]), null, "only links VNDB calls steam");
  assert.equal(steamAppOf([link("steam", "https://store.steampowered.com/bundle/55")]), null);
  assert.equal(steamAppOf([]), null);
  assert.equal(steamLabel(812560), "Steam · app 812560");
});

const found = (over: Partial<SteamFound>): SteamFound => ({
  appId: 1, name: "A", installDir: "/lib/steamapps/common/A", installed: true, platform: "win", addedGameId: null, matches: [], ...over,
});
const match = (gameId: number, releaseId: string) => ({ gameId, gameTitle: "G", releaseId, releaseTitle: "R" });

test("found Steam games go to their release, else become new games", () => {
  const rows = steamRows([
    found({ appId: 812560, name: "Paper Lanterns: Steam Edition", matches: [match(3, "r2"), match(3, "r3")] }),
    found({ appId: 427980, name: "Amber Harbor", platform: "lin" }),
    found({ appId: 628730, name: "Zenith", installed: false }),
    found({ appId: 5, name: "Have it", addedGameId: 9, matches: [match(9, "r7")] }),
  ]);
  assert.deepEqual(rows.map((r) => [r.checked, r.target]), [[true, "r:3:r2"], [false, "new"], [false, "new"], [false, "r:9:r7"]]);
  rows[1].checked = true;
  assert.deepEqual(steamImportItems(rows), [
    { appId: 812560, title: "Paper Lanterns: Steam Edition", gameId: 3, releaseId: "r2", platform: "win" },
    { appId: 427980, title: "Amber Harbor", gameId: null, releaseId: null, platform: "lin" },
  ]);
  // Changed by hand: another release, an existing game without a release.
  rows[0].target = "r:3:r3";
  rows[1].target = "g:4";
  rows[2].checked = true;
  rows[3].checked = true;
  assert.deepEqual(steamImportItems(rows), [
    { appId: 812560, title: "Paper Lanterns: Steam Edition", gameId: 3, releaseId: "r3", platform: "win" },
    { appId: 427980, title: "Amber Harbor", gameId: 4, releaseId: null, platform: "lin" },
  ], "a game that's already added or not fully installed is never sent");
  rows[1].target = "new";
  rows[1].title = "  ";
  assert.equal(steamImportItems(rows)[1].title, "Amber Harbor", "an emptied title falls back to Steam's name");
});

// A matched game, two unmatched ones, one still downloading (matched) and one already added.
const mixedRows = () =>
  steamRows([
    found({ appId: 10, name: "Paper Lanterns", matches: [match(3, "r2")] }),
    found({ appId: 20, name: "Space Tractor" }),
    found({ appId: 30, name: "Tractor Racing" }),
    found({ appId: 40, name: "Zenith", installed: false, matches: [match(4, "r4")] }),
    found({ appId: 50, name: "Have it", addedGameId: 9, matches: [match(9, "r7")] }),
  ]);
const ticked = (rows: { appId: number; checked: boolean }[]) => rows.filter((r) => r.checked).map((r) => r.appId);

test("only Steam games matched to a release start ticked", () => {
  assert.deepEqual(ticked(mixedRows()), [10], "not unmatched, still downloading or already added ones");
});

test("Select all and Select none only change rows that can be ticked", () => {
  const rows = mixedRows();
  tickRows(rows, true);
  assert.deepEqual(ticked(rows), [10, 20, 30]);
  assert.deepEqual(steamImportItems(rows).map((i) => i.appId), [10, 20, 30]);
  tickRows(rows, false);
  assert.deepEqual(ticked(rows), []);
  // Rows that can't be ticked are left as they are, whichever way they stand.
  rows[3].checked = rows[4].checked = true;
  tickRows(rows, false);
  assert.deepEqual(ticked(rows), [40, 50]);
  assert.deepEqual(steamImportItems(rows), []);
});

test("searching Steam games by name keeps the selection", () => {
  const rows = mixedRows();
  assert.deepEqual(searchSteamRows(rows, "  TRACTOR ").map((r) => r.appId), [20, 30]);
  assert.deepEqual(searchSteamRows(rows, "nothing like it"), []);
  assert.equal(searchSteamRows(rows, " ").length, 5);
  // With a search, the buttons act on the rows it shows.
  tickRows(searchSteamRows(rows, "racing"), true);
  assert.deepEqual(ticked(searchSteamRows(rows, "")), [10, 30], "the hidden row kept its tick");
  tickRows(searchSteamRows(rows, "tractor"), false);
  assert.deepEqual(ticked(rows), [10]);
  assert.deepEqual(steamImportItems(rows).map((i) => i.appId), [10]);
});
