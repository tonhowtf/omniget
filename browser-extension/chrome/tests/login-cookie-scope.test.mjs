import test from "node:test";
import assert from "node:assert/strict";

import { isInLoginScope, loginCookieBases, toBridgeCookie } from "../src/login-cookie-scope.js";

test("a login on a two-label public suffix stays on its own site", () => {
  const sent = [{ domain: ".example.co.uk" }, { domain: "example.co.uk" }];
  const bases = loginCookieBases([], "https://example.co.uk/login", sent);

  assert.deepEqual(bases, ["example.co.uk"]);
  assert.equal(isInLoginScope(".example.co.uk", bases), true);
  assert.equal(isInLoginScope("www.example.co.uk", bases), true);
  assert.equal(isInLoginScope(".other.co.uk", bases), false);
  assert.equal(isInLoginScope("co.uk", bases), false);
  assert.equal(isInLoginScope("notexample.co.uk", bases), false);
});

test("a parent cookie the browser already sends widens the scope to sibling hosts", () => {
  const sent = [{ domain: "accounts.example.com" }, { domain: ".example.com" }];
  const bases = loginCookieBases([], "https://accounts.example.com/signin", sent);

  assert.deepEqual(bases, ["example.com"]);
  assert.equal(isInLoginScope("www.example.com", bases), true);
  assert.equal(isInLoginScope("evil.com", bases), false);
});

test("without a parent cookie the scope is the login host", () => {
  const bases = loginCookieBases([], "https://accounts.example.com/", [{ domain: "accounts.example.com" }]);

  assert.deepEqual(bases, ["accounts.example.com"]);
  assert.equal(isInLoginScope("www.example.com", bases), false);
});

test("session domains are normalized and single labels are dropped", () => {
  const bases = loginCookieBases([".X.com", "twitter.com", "uk", ""], "https://x.com/i/flow/login", []);

  assert.deepEqual(bases, ["x.com", "twitter.com"]);
  assert.equal(isInLoginScope(".twitter.com", bases), true);
  assert.equal(isInLoginScope("", bases), false);
});

test("toBridgeCookie sends the fields the desktop expects", () => {
  const cookie = toBridgeCookie({
    domain: ".example.com",
    path: "/",
    name: "sid",
    value: "abc",
    secure: true,
    httpOnly: true,
    hostOnly: false,
    sameSite: "lax",
    expirationDate: 1900000000.75,
  });

  assert.deepEqual(cookie, {
    domain: ".example.com",
    httpOnly: true,
    path: "/",
    secure: true,
    expires: 1900000000,
    name: "sid",
    value: "abc",
    hostOnly: false,
    sameSite: "lax",
  });
  assert.equal(toBridgeCookie({ domain: "a.b", path: "/", name: "n", value: "v" }).expires, 0);
});
