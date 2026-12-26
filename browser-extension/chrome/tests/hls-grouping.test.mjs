import test from "node:test";
import assert from "node:assert/strict";

import { dropLooseTracks, getHlsGroupKey, getHlsVariantToken, playlistTracks } from "../src/hls-grouping.js";

test("variant token collapses master-like names to 'master'", () => {
  assert.equal(getHlsVariantToken("master.m3u8"), "master");
  assert.equal(getHlsVariantToken("playlist.m3u8"), "master");
  assert.equal(getHlsVariantToken("index.m3u8"), "master");
  assert.equal(getHlsVariantToken("main.m3u8"), "master");
  assert.equal(getHlsVariantToken("manifest.m3u8"), "master");
});

test("variant token collapses pure resolution names to 'master'", () => {
  assert.equal(getHlsVariantToken("1080.m3u8"), "master");
  assert.equal(getHlsVariantToken("1080p.m3u8"), "master");
  assert.equal(getHlsVariantToken("720p.m3u8"), "master");
  assert.equal(getHlsVariantToken("480.m3u8"), "master");
});

test("variant token collapses quality labels to 'master'", () => {
  assert.equal(getHlsVariantToken("high.m3u8"), "master");
  assert.equal(getHlsVariantToken("hd.m3u8"), "master");
  assert.equal(getHlsVariantToken("auto.m3u8"), "master");
});

test("variant token preserves distinct video identifiers", () => {
  assert.equal(getHlsVariantToken("moviea_master.m3u8"), "moviea_master");
  assert.equal(getHlsVariantToken("movieb_master.m3u8"), "movieb_master");
  assert.equal(getHlsVariantToken("session-abc123.m3u8"), "session-abc123");
});

test("variant token is case-insensitive", () => {
  assert.equal(getHlsVariantToken("MASTER.M3U8"), "master");
  assert.equal(getHlsVariantToken("Playlist.M3U8"), "master");
});

test("variant token strips query string before matching", () => {
  assert.equal(getHlsVariantToken("master.m3u8?token=abc"), "master");
  assert.equal(getHlsVariantToken("moviea.m3u8?sig=xyz"), "moviea");
});

test("group key keeps distinct videos in the same directory separate", () => {
  const keyA = getHlsGroupKey("https://cdn.example.com/videos/moviea_master.m3u8");
  const keyB = getHlsGroupKey("https://cdn.example.com/videos/movieb_master.m3u8");
  assert.notEqual(keyA, keyB);
});

test("group key groups master with its numeric variants in the same directory", () => {
  const master = getHlsGroupKey("https://cdn.example.com/video1/master.m3u8");
  const v1080 = getHlsGroupKey("https://cdn.example.com/video1/1080p.m3u8");
  const v720 = getHlsGroupKey("https://cdn.example.com/video1/720.m3u8");
  assert.equal(master, v1080);
  assert.equal(master, v720);
});

test("group key differentiates different directories", () => {
  const keyA = getHlsGroupKey("https://cdn.example.com/videoA/master.m3u8");
  const keyB = getHlsGroupKey("https://cdn.example.com/videoB/master.m3u8");
  assert.notEqual(keyA, keyB);
});

test("group key differentiates different origins", () => {
  const keyA = getHlsGroupKey("https://cdn1.example.com/videos/master.m3u8");
  const keyB = getHlsGroupKey("https://cdn2.example.com/videos/master.m3u8");
  assert.notEqual(keyA, keyB);
});

test("group key falls back to raw url for invalid input", () => {
  assert.equal(getHlsGroupKey("not-a-url"), "not-a-url");
});

const urls = (items) => items.map((i) => i.url);
const list = (...all) => all.map((url) => ({ url }));

test("video and audio kept in separate folders leave only the main playlist", () => {
  const main = "https://b-vz-1.tv.example.com/lesson/playlist.m3u8?t=1";
  const items = list(main, "https://b-vz-1.tv.example.com/lesson/1920x1080/video.m3u8", "https://b-vz-1.tv.example.com/lesson/audio/por/audio.m3u8");
  assert.deepEqual(urls(dropLooseTracks(items)), [main]);
});

test("tracks named by the main playlist are hidden wherever they live", () => {
  const main = "https://cdn.example.com/a/master.m3u8";
  const text = [
    "#EXTM3U",
    '#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",NAME="pt",URI="https://audio.example.com/x/audio.m3u8"',
    "#EXT-X-STREAM-INF:BANDWIDTH=1",
    "../video/720.m3u8?sig=2",
  ].join("\n");
  assert.deepEqual(playlistTracks(text, main), ["https://audio.example.com/x/audio.m3u8", "https://cdn.example.com/video/720.m3u8"]);
  const other = "https://cdn.example.com/b/master.m3u8";
  const items = list(main, "https://audio.example.com/x/audio.m3u8?t=1", "https://cdn.example.com/video/720.m3u8", other);
  assert.deepEqual(urls(dropLooseTracks(items, new Map([[main, text]]))), [main, other]);
});

test("separate videos stay separate when no main playlist covers them", () => {
  const items = list(
    "https://cdn.example.com/videoA/master.m3u8",
    "https://cdn.example.com/videoB/master.m3u8",
    "https://cdn.example.com/index.m3u8",
  );
  assert.equal(dropLooseTracks(items).length, 3);
  assert.deepEqual(playlistTracks("<html>", "https://a.test/x.m3u8"), []);
  assert.deepEqual(playlistTracks("#EXTM3U\n#EXTINF:1,\nseg.ts", "https://a.test/x.m3u8"), []);
});
