// Hotmart connector for the OmniGet Global Downloader.
//
// resolve(url, ctx)      -> course tree: modules -> lessons -> files. Media and
//                           attachments are lazy items (key), so signed links are
//                           fetched when they download.
// resolveItem(key, ctx)  -> fresh source for one lazy item.
//
// Hotmart keeps the session in the localStorage of consumer.hotmart.com under
// oidc.user:https://sso.hotmart.com/oidc:<client>. localStorage is per origin, so
// a tab on a club page cannot read it: the token is read through a tab of
// consumer.hotmart.com, opened in the background when none exists.
//
// OmniGet does not defeat DRM. Items protected by DRM are listed with drm: true
// and skipped; their license or decryption endpoints are never called.

var CLIENT = "0fff6c2a-971c-4f7a-b0b3-3032b7a26319";
var CONSUMER = "https://consumer.hotmart.com/";
var PROFILE = "https://sso.hotmart.com/oidc/profile";
var GATEWAY = "https://api-club-course-consumption-gateway-ga.cb.hotmart.com";
var ATTACHMENT = "https://api-club-hot-club-api.cb.hotmart.com/rest/v3/attachment/";
var PURCHASES = [
  "https://api-hub.cb.hotmart.com/club-drive-api/rest/v2/purchase/",
  "https://api-hub.cb.hotmart.com/club-drive-api/rest/v1/purchase/free/",
];
var PLAYER_REFERER = "https://cf-embed.play.hotmart.com/";
var MAX_PAGES = 20;
var NOT_SIGNED_IN =
  "Not signed in to Hotmart. Sign in at consumer.hotmart.com in the browser, then try again.";
var REFUSED =
  "Hotmart refused this connection (HTTP %s). Hotmart blocks some internet addresses, shared CGNAT ones included: connect through a VPN, then try again.";
var DRM_MARKERS = /widevine|fairplay|playready|drm|licen[sc]e_?url|key_?system/i;
var HLS_DRM_MARKERS = /SAMPLE-AES|com\.widevine|com\.apple\.streamingkeydelivery|com\.microsoft\.playready|skd:\/\//i;

var READ_TOKEN_NOW =
  "(() => { const pick = (s) => { const keys = []; for (let i = 0; i < s.length; i++) keys.push(s.key(i));" +
  " const all = keys.filter((k) => k.startsWith('oidc.user:'));" +
  " const k = all.find((x) => x.endsWith(':" + CLIENT + "')) || all[0];" +
  " return k ? s.getItem(k) : null; };" +
  " return pick(localStorage) || pick(sessionStorage); })()";

var READ_TOKEN_WAITING =
  "(async () => { for (let i = 0; i < 32; i++) { const v = " + READ_TOKEN_NOW + ";" +
  " if (v) return v; await new Promise((r) => setTimeout(r, 250)); } return null; })()";

// ── helpers ──────────────────────────────────────────────────────────

function pad(n) {
  return n < 10 ? "0" + n : String(n);
}

function esc(s) {
  return String(s == null ? "" : s)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function page(title, body) {
  return (
    "<!doctype html><html><head><meta charset=utf-8><title>" + esc(title) + "</title>" +
    "<style>body{font:16px/1.5 system-ui,sans-serif;max-width:820px;margin:2rem auto;padding:0 1rem}img{max-width:100%}</style>" +
    "</head><body><h1>" + esc(title) + "</h1>\n" + body + "\n</body></html>"
  );
}

function safeName(name) {
  return String(name || "file").replace(/[\/\\:*?"<>|]+/g, "_").trim() || "file";
}

function usable(raw) {
  if (!raw) return null;
  var entry;
  try {
    entry = JSON.parse(raw);
  } catch (e) {
    return null;
  }
  if (!entry || !entry.access_token) return null;
  if (entry.expires_at && entry.expires_at * 1000 <= Date.now() + 60000) return null;
  return entry.access_token;
}

function readToken(ctx) {
  var refused = 0;
  function alive(token) {
    var status = ctx.fetch(PROFILE, { headers: { Authorization: "Bearer " + token, Accept: "application/json" } }).status;
    if (status === 200) return true;
    if (status !== 401) refused = status;
    return false;
  }
  var fromTab = null;
  try {
    fromTab = usable(ctx.page.eval(READ_TOKEN_NOW));
  } catch (e) {
    ctx.log("this tab has no Hotmart session:", String(e));
  }
  if (fromTab && alive(fromTab)) return fromTab;
  var fromConsumer = null;
  try {
    fromConsumer = usable(ctx.page.evalAt(CONSUMER, READ_TOKEN_WAITING, { keep: true }));
  } catch (e) {
    ctx.log("could not read consumer.hotmart.com:", String(e));
  }
  if (fromConsumer && alive(fromConsumer)) return fromConsumer;
  if (refused) throw new Error(REFUSED.replace("%s", refused));
  throw new Error(NOT_SIGNED_IN);
}

function clubHeaders(token, slug, productId) {
  return {
    Accept: "application/json, text/plain, */*",
    Authorization: "Bearer " + token,
    Origin: "https://hotmart.com",
    Referer: "https://hotmart.com",
    "cache-control": "no-cache",
    Pragma: "no-cache",
    slug: slug,
    "x-product-id": String(productId),
  };
}

function apiHeaders(token) {
  return {
    Accept: "application/json, text/plain, */*",
    Authorization: "Bearer " + token,
    Origin: "https://consumer.hotmart.com",
    Referer: "https://consumer.hotmart.com",
  };
}

function parseUrl(url) {
  var m = /^https:\/\/([a-z0-9-]+)\.club\.hotmart\.com/i.exec(url);
  if (m) return { slug: m[1].toLowerCase(), productId: null };
  m = /^https:\/\/(?:www\.)?hotmart\.com\/(?:[a-z-]+\/)?club\/([^\/?#]+)(?:\/products\/(\d+))?/i.exec(url);
  if (m) return { slug: m[1], productId: m[2] || null };
  if (/^https:\/\/consumer\.hotmart\.com/i.test(url)) return { slug: null, productId: null };
  throw new Error("open a Hotmart course (hotmart.com/club/<course>/products/<id>) or your purchases at consumer.hotmart.com");
}

function slugOf(product) {
  var club = product.hotmartClub || {};
  if (club.slug) return club.slug;
  var inLink = /\/club\/([^\/?#]+)/.exec(club.link || "");
  if (inLink) return inLink[1];
  return (product.club && (product.club.slug || product.club.subdomain)) || product.slug || product.subdomain || null;
}

function outsideSite(product) {
  var link = (product.hotmartClub && product.hotmartClub.link) || (product.club && product.club.link) || product.link || "";
  return /^https?:\/\//i.test(link) ? link : null;
}

function outsideNote(course) {
  return "Hotmart does not say where this course is hosted. " +
    (course.site ? "Open " + course.site + " in the browser" : "Open it from your purchases at consumer.hotmart.com") +
    " and paste the address of the course page here.";
}

function purchasePage(body) {
  if (!body || typeof body !== "object") return null;
  var rows, size = body.size;
  if (Array.isArray(body)) rows = body;
  else if (Array.isArray(body.data)) rows = body.data;
  else if (Array.isArray(body.purchases)) rows = body.purchases;
  else if (body.data && Array.isArray(body.data.purchases)) {
    rows = body.data.purchases;
    size = body.data.size || size;
  } else if (body.page > 0 && body.size > 0 && Object.keys(body).every(function (k) { return k === "page" || k === "size"; })) {
    // Empty purchase pages can omit the array entirely.
    rows = [];
  } else return null;

  var products = rows.map(function (row) { return row && (row.product || row); });
  if (products.some(function (p) { return !p || !p.id; })) return null;
  return { products: products, size: size > 0 ? Number(size) : Infinity };
}

function purchases(ctx, token, productId) {
  var out = [], warning = "";
  PURCHASES.forEach(function (base) {
    for (var n = 1; n <= MAX_PAGES; n++) {
      var r = ctx.fetch(base + "?archived=UNARCHIVED&page=" + n, { headers: apiHeaders(token) });
      if (r.status === 401 || r.status === 403) throw new Error(NOT_SIGNED_IN);
      if (!r.ok) {
        ctx.log("purchases", base, "HTTP", r.status);
        warning = "Hotmart could not load all purchases (HTTP " + r.status + "). Try again or open a direct course link.";
        break;
      }
      var body;
      try { body = r.json(); } catch (_) { body = null; }
      var page = purchasePage(body);
      if (!page) {
        // A direct product link can still use authenticated course navigation without a listing.
        if (productId) break;
        throw new Error("Hotmart answered the purchase list in an unknown format. Try a direct course link with its product ID.");
      }
      page.products.forEach(function (p) {
        if (out.some(function (x) { return String(x.id) === String(p.id); })) return;
        var thumb = p.cover || p.image || p.thumbnail || (p.hotmartClub && p.hotmartClub.cover) || undefined;
        out.push({ id: p.id, name: p.name || "Course " + p.id, slug: slugOf(p), site: outsideSite(p), thumbnail: thumb });
      });
      if (page.products.length < page.size) break;
      if (n === MAX_PAGES) warning = "The purchase list reached the page limit. Open a direct course link if your course is missing.";
    }
  });
  return { products: out, warning: warning };
}

// ── lessons, read in one go ──────────────────────────────────────────
//
// ctx.fetch is synchronous: one lesson after the other, two requests each, makes
// a course of thirty lessons time out before the tree exists. A tab of
// hotmart.com can ask for all of them at once, so resolve() does that first and
// lessonOf/complementaryOf read from what came back. Any lesson the tab could not
// read, or no tab at all, falls back to ctx.fetch.

var CLUB_ORIGIN = "https://hotmart.com/";
var BATCH_WORKERS = 6;
var prefetched = null;

function batchScript(token, slug, productId, hashes) {
  var p = JSON.stringify({ g: GATEWAY, t: token, s: slug, p: String(productId), h: hashes, w: BATCH_WORKERS });
  return (
    "(async function(){var P=" + p + ";var out={};var i=0;" +
    "var H={Accept:'application/json, text/plain, */*',Authorization:'Bearer '+P.t,slug:P.s,'x-product-id':P.p};" +
    "async function get(u){try{var r=await fetch(u,{headers:H});return [r.status,await r.text()]}catch(e){return [0,'']}}" +
    "async function one(h){var l=await get(P.g+'/v2/web/lessons/'+h);var c=await get(P.g+'/v1/pages/'+h+'/complementary-content');" +
    "out[h]={ls:l[0],lb:l[1],cs:c[0],cb:c[1]}}" +
    "async function worker(){while(i<P.h.length){await one(P.h[i++])}}" +
    "var ws=[];for(var n=0;n<P.w;n++)ws.push(worker());await Promise.all(ws);return JSON.stringify(out)})()"
  );
}

function usableBatch(raw, hashes) {
  var map;
  try {
    map = typeof raw === "string" ? JSON.parse(raw) : raw;
  } catch (e) {
    return null;
  }
  if (!map || typeof map !== "object") return null;
  var seen = hashes.filter(function (h) {
    return map[h] && typeof map[h].ls === "number";
  }).length;
  return seen ? map : null;
}

function prefetchLessons(ctx, token, slug, productId, hashes) {
  prefetched = null;
  if (hashes.length < 2) return;
  var js = batchScript(token, slug, productId, hashes);
  var map = null;
  // A course tab that is already open does the reading; another tab is opened
  // only when there is none to ask.
  var asked = false;
  if (/^https:\/\/(www\.)?hotmart\.com\//i.test(ctx.url || "")) {
    try {
      map = usableBatch(ctx.page.eval(js), hashes);
      asked = true;
    } catch (e) {
      ctx.log("this tab could not read the lessons:", String(e));
    }
  }
  if (!map && !asked) {
    try {
      map = usableBatch(ctx.page.evalAt(CLUB_ORIGIN, js, { keep: true }), hashes);
    } catch (e) {
      ctx.log("no hotmart.com tab to read the lessons at once:", String(e));
    }
  }
  if (map) ctx.log("lessons read at once:", hashes.length);
  prefetched = map;
}

function answerOf(ctx, token, slug, productId, url, status, text) {
  if (status) {
    return {
      status: status,
      ok: status >= 200 && status < 300,
      json: function () {
        return JSON.parse(text);
      },
    };
  }
  return ctx.fetch(url, { headers: clubHeaders(token, slug, productId) });
}

function lessonOf(ctx, token, slug, productId, hash) {
  var hit = prefetched && prefetched[hash];
  var r = answerOf(ctx, token, slug, productId, GATEWAY + "/v2/web/lessons/" + hash, hit && hit.ls, hit && hit.lb);
  if (r.status === 401 || r.status === 403 || r.status === 423) return { locked: true, name: "" };
  if (!r.ok) throw new Error("lesson " + hash + ": HTTP " + r.status);
  var body = r.json();
  if (body.message) return { locked: true, name: body.name || "", reason: body.message };
  return body;
}

// The lesson answer stopped carrying attachments and further reading: the
// player reads them from this second endpoint when the Materials tab opens.
function complementaryOf(ctx, token, slug, productId, hash) {
  try {
    var hit = prefetched && prefetched[hash];
    var r = answerOf(ctx, token, slug, productId, GATEWAY + "/v1/pages/" + hash + "/complementary-content", hit && hit.cs, hit && hit.cb);
    if (!r.ok) return null;
    return r.json();
  } catch (e) {
    ctx.log("complementary content " + hash + ":", String(e));
    return null;
  }
}

function mediasOf(lesson) {
  return lesson.medias || lesson.mediasSrc || [];
}

function mediaUrl(m) {
  return m.url || m.mediaSrcUrl || "";
}

function mediaType(m) {
  return String(m.type || m.mediaType || "").toUpperCase();
}

// ── embedded players ─────────────────────────────────────────────────

function iframes(html) {
  var out = [];
  var re = /<iframe\b[^>]*\bsrc=["']([^"']+)["']/gi;
  var m;
  while ((m = re.exec(html || ""))) out.push(m[1].replace(/&amp;/g, "&").replace(/^\/\//, "https://"));
  return out;
}

// ── files kept on Google ─────────────────────────────────────────────
//
// Producers often keep a prompt, a worksheet or a whole kit on Google Docs or
// Drive and only link it from the lesson. resolveItem checks the file before it
// downloads: Google answers a private link with its sign-in page, which would
// otherwise be saved under the file's name.

var GOOGLE_DOCS = /^https?:\/\/docs\.google\.com\/(?:a\/[^\/]+\/)?(document|spreadsheets|presentation)\/(?:u\/\d+\/)?d\/([A-Za-z0-9_-]{20,})/i;
var GOOGLE_DRIVE = /^https?:\/\/drive\.google\.com\/(?:a\/[^\/]+\/)?(?:file\/(?:u\/\d+\/)?d\/([A-Za-z0-9_-]{20,})|(?:open|uc)\?(?:[^#]*&)?id=([A-Za-z0-9_-]{20,}))/i;
var GOOGLE_EXT = { doc: ".docx", sheet: ".xlsx", slides: ".pptx", file: "" };
var GOOGLE_NAME = { doc: "Google Docs", sheet: "Google Sheets", slides: "Google Slides", file: "Google Drive" };

function googleFile(url) {
  var m = GOOGLE_DOCS.exec(url || "");
  if (m) return { kind: { document: "doc", spreadsheets: "sheet", presentation: "slides" }[m[1].toLowerCase()], id: m[2] };
  m = GOOGLE_DRIVE.exec(url || "");
  if (m) return { kind: "file", id: m[1] || m[2] };
  return null;
}

function googleUrl(kind, id) {
  if (kind === "doc") return "https://docs.google.com/document/d/" + id + "/export?format=docx";
  if (kind === "sheet") return "https://docs.google.com/spreadsheets/d/" + id + "/export?format=xlsx";
  if (kind === "slides") return "https://docs.google.com/presentation/d/" + id + "/export/pptx";
  if (kind === "file") return "https://drive.usercontent.google.com/download?id=" + id + "&export=download&confirm=t";
  throw new Error("unknown Google file kind " + kind);
}

function plainText(html) {
  return String(html || "")
    .replace(/<[^>]+>/g, " ")
    .replace(/&nbsp;/g, " ")
    .replace(/&quot;/g, '"')
    .replace(/&#0?39;/g, "'")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&")
    .replace(/\s+/g, " ")
    .trim();
}

function lessonLinks(lesson) {
  var out = [];
  var re = /<a\b[^>]*\bhref=["']([^"']+)["'][^>]*>([\s\S]*?)<\/a>/gi;
  var m;
  while ((m = re.exec(lesson.content || ""))) out.push({ url: m[1].replace(/&amp;/g, "&"), text: plainText(m[2]) });
  (lesson.complementaryReadings || []).forEach(function (r) {
    out.push({ url: r.articleUrl || r.url || "", text: plainText(r.articleName || r.title || "") });
  });
  return out;
}

function header(r, name) {
  var h = (r && r.headers) || {};
  var lower = name.toLowerCase();
  for (var k in h) {
    if (k.toLowerCase() === lower) return String(h[k]);
  }
  return "";
}

function dispositionName(value) {
  var m = /filename\*=UTF-8''([^;]+)/i.exec(value || "");
  if (m) {
    try {
      return decodeURIComponent(m[1]);
    } catch (e) {
      m = null;
    }
  }
  m = /filename="?([^";]+)"?/i.exec(value || "");
  return m ? m[1].trim() : "";
}

// Drive answers a file too large to scan for viruses with a page whose form
// carries the extra fields (uuid) the real download needs.
function confirmedDriveUrl(page) {
  var form = /<form\b[^>]*\bid=["']download-form["'][^>]*>([\s\S]*?)<\/form>/i.exec(page || "");
  var action = form && /\baction=["']([^"']+)["']/i.exec(form[0]);
  if (!action) return null;
  var fields = [];
  var re = /<input\b[^>]*\btype=["']hidden["'][^>]*>/gi;
  var m;
  while ((m = re.exec(form[1]))) {
    var name = /\bname=["']([^"']+)["']/i.exec(m[0]);
    var value = /\bvalue=["']([^"']*)["']/i.exec(m[0]);
    if (name) fields.push(encodeURIComponent(name[1]) + "=" + encodeURIComponent(value ? value[1] : ""));
  }
  return fields.length ? action[1].replace(/&amp;/g, "&") + "?" + fields.join("&") : null;
}

function googleSource(ctx, kind, id) {
  var url = googleUrl(kind, id);
  var r = ctx.fetch(url, { headers: { Range: "bytes=0-0" } });
  if (kind === "file" && r.ok && /text\/html/i.test(header(r, "content-type"))) {
    var confirmed = confirmedDriveUrl(r.text());
    if (confirmed) {
      url = confirmed;
      r = ctx.fetch(url, { headers: { Range: "bytes=0-0" } });
    }
  }
  if (r.status === 404) throw new Error("This " + GOOGLE_NAME[kind] + " file no longer exists or is not shared");
  if (!r.ok || /text\/html/i.test(header(r, "content-type"))) {
    throw new Error("This " + GOOGLE_NAME[kind] + " file is not public (HTTP " + r.status + ", " + (header(r, "content-type") || "no type") + "): open it in the browser with an account that can see it, then try again");
  }
  var out = { format: "direct", url: url };
  var name = dispositionName(header(r, "content-disposition")).replace(/^[#\s]+/, "");
  if (name) out.filename = safeName(name);
  return out;
}

function pandaPlaylist(src) {
  var id = /[?&]v=([^&#]+)/.exec(src);
  var base = src.replace("player-vz-", "b-vz-").split("/embed/")[0];
  return id && base ? base + "/" + id[1] + "/playlist.m3u8" : null;
}

function pandaCaptions(playlist) {
  var m = /^https:\/\/b-(vz-[^.\/]+)\.tv\.pandavideo\.com\.br\/([^\/]+)\//.exec(playlist);
  return m ? [{ lang: "pt-BR", url: "https://subtitles.tv.pandavideo.com.br/" + m[1] + "/" + m[2] + "/pt-BR.vtt" }] : null;
}

function youtubeId(src) {
  var m = /(?:youtube(?:-nocookie)?\.com\/(?:watch\?v=|embed\/|v\/|shorts\/)|youtu\.be\/)([a-zA-Z0-9_-]{11})/.exec(src);
  return m ? m[1] : null;
}

function originOf(url) {
  var m = /^https?:\/\/[^\/]+/.exec(url);
  return m ? m[0] : "";
}

function hlsIsDrm(ctx, url, headers) {
  try {
    var master = ctx.fetch(url, { headers: headers }).text();
    if (HLS_DRM_MARKERS.test(master)) return true;
    var variant = /^(?!#)\S+/m.exec(master);
    if (!variant || !/#EXT-X-STREAM-INF/.test(master)) return false;
    var next = /^https?:/.test(variant[0]) ? variant[0] : url.replace(/[^\/?#]*(\?.*)?$/, "") + variant[0];
    return HLS_DRM_MARKERS.test(ctx.fetch(next, { headers: headers }).text());
  } catch (e) {
    ctx.log("could not inspect the playlist:", String(e));
    return false;
  }
}

function embedKind(src) {
  if (/vimeo\.com/.test(src)) return "vimeo";
  if (youtubeId(src)) return "youtube";
  if (/pandavideo/.test(src) && pandaPlaylist(src)) return "panda";
  return null;
}

// ── tree ─────────────────────────────────────────────────────────────

function lockedNode(title, reason, unlocks) {
  var when = unlocks == null || unlocks === "" ? null : new Date(unlocks);
  if (!reason && when && !isNaN(when.getTime())) {
    return { title: title, kind: "folder", children: [], note: "Locked until " + when.toISOString().replace(/\.\d{3}Z$/, "Z") };
  }
  return { title: title, kind: "folder", children: [], note: "Locked: " + (reason || "this account cannot open it yet") };
}

// Asking for every attachment's link while the tree is built makes a long
// course time out. The first ones are probed so a DRM file shows as such in the
// list; past the budget the check is left to resolveItem, which refuses DRM too.
var ATTACHMENT_PROBES = 6;

function attachmentNode(ctx, token, slug, productId, a, n, stats) {
  var fileId = a.fileMembershipId == null ? "" : String(a.fileMembershipId);
  var name = safeName(a.fileName);
  var node = {
    title: name,
    kind: "file",
    note: "attachment",
    key: "att:" + slug + ":" + productId + ":" + fileId,
    source: { format: "lazy", filename: pad(n) + " - " + name },
  };
  if (stats && stats.probes >= ATTACHMENT_PROBES) return node;
  if (stats) stats.probes++;
  try {
    var info = attachmentInfo(ctx, token, fileId, productId);
    if (isDrmAttachment(info)) {
      return { title: name, kind: "file", drm: true, note: "DRM protected", source: { format: "lazy", filename: pad(n) + " - " + name } };
    }
  } catch (e) {
    ctx.log("attachment", fileId, String(e));
  }
  return node;
}

// Without x-product-id the attachment API answers 403, even to the buyer.
function attachmentInfo(ctx, token, fileId, productId) {
  var headers = {
    Accept: "application/json, text/plain, */*",
    Authorization: "Bearer " + token,
    Origin: "https://hotmart.com",
    Referer: "https://hotmart.com",
  };
  if (productId) headers["x-product-id"] = String(productId);
  return ctx.fetchJson(ATTACHMENT + fileId + "/download", { headers: headers });
}

function isDrmAttachment(info) {
  return JSON.stringify(info).indexOf("drm-protection") >= 0;
}

function lessonNode(ctx, token, slug, productId, pageInfo, opts, stats) {
  var hash = pageInfo.hash;
  var title = pageInfo.name || "Lesson";
  if (pageInfo.locked) {
    stats.locked++;
    return lockedNode(title, null, pageInfo.liberationStart);
  }
  var lesson;
  try {
    lesson = lessonOf(ctx, token, slug, productId, hash);
  } catch (e) {
    ctx.log(title + ":", String(e));
    return { title: title, kind: "folder", children: [], note: "Could not read this lesson: " + String(e.message || e) };
  }
  if (lesson.locked) {
    stats.locked++;
    return lockedNode(title, lesson.reason, lesson.liberationStartDate || pageInfo.liberationStart);
  }
  var children = [];
  var n = 0;
  function add(node) {
    children.push(node);
  }
  var prefix = slug + ":" + productId + ":" + hash + ":";

  mediasOf(lesson).forEach(function (m, i) {
    var type = mediaType(m);
    if (type.indexOf("VIDEO") < 0 && type.indexOf("AUDIO") < 0) return;
    n++;
    var audio = type.indexOf("AUDIO") >= 0;
    stats.media++;
    add({
      title: m.name || m.mediaName || title,
      kind: audio ? "audio" : "video",
      key: "media:" + prefix + i,
      source: { format: "lazy", filename: pad(n) + " - " + safeName(m.name || m.mediaName || title) + (audio ? ".m4a" : ".mp4") },
    });
  });

  iframes(lesson.content).forEach(function (src, i) {
    var kind = embedKind(src);
    if (!kind) {
      if (/wistia|liquid|videodelivery/.test(src)) add({ title: title + " (player)", kind: "folder", children: [], note: "This player is not supported: " + originOf(src) });
      return;
    }
    n++;
    stats.media++;
    if (kind === "vimeo") {
      add({ title: title, kind: "video", note: "Vimeo", source: { format: "ytdlp", url: src } });
    } else if (kind === "youtube") {
      add({ title: title, kind: "video", note: "YouTube", source: { format: "ytdlp", url: "https://www.youtube.com/watch?v=" + youtubeId(src) } });
    } else {
      add({ title: title, kind: "video", note: "Panda Video", key: "embed:" + prefix + i, source: { format: "lazy", filename: pad(n) + " - " + safeName(title) + ".mp4" } });
    }
  });

  var filled = function (list) { return list && list.length > 0; };
  var extra = filled(lesson.attachments) && filled(lesson.complementaryReadings) ? null : complementaryOf(ctx, token, slug, productId, hash);
  if (extra) {
    if (!lesson.attachments || !lesson.attachments.length) lesson.attachments = extra.attachments || [];
    if (!lesson.complementaryReadings || !lesson.complementaryReadings.length) lesson.complementaryReadings = extra.complementaryReadings || [];
  }

  if (opts.attachments !== false) {
    (lesson.attachments || []).forEach(function (a) {
      n++;
      var node = attachmentNode(ctx, token, slug, productId, a, n, stats);
      if (node.drm) stats.drm++;
      else stats.files++;
      add(node);
    });
  }

  if (opts.links !== false) {
    var linked = {};
    lessonLinks(lesson).forEach(function (l) {
      var g = googleFile(l.url);
      if (!g || linked[g.kind + ":" + g.id]) return;
      linked[g.kind + ":" + g.id] = true;
      n++;
      stats.files++;
      var name = safeName(l.text && !/^https?:\/\//i.test(l.text) ? l.text : GOOGLE_NAME[g.kind] + " " + g.id.slice(0, 8));
      add({
        title: name,
        kind: "file",
        note: "linked on " + GOOGLE_NAME[g.kind],
        key: "glink:" + g.kind + ":" + g.id,
        source: { format: "lazy", filename: pad(n) + " - " + name + GOOGLE_EXT[g.kind] },
      });
    });
  }

  if (opts.descriptions !== false && lesson.content && lesson.content.trim()) {
    add({ title: "Description", kind: "text", source: { format: "text", filename: "Description.html", content: page(title, lesson.content) } });
  }

  var readings = lesson.complementaryReadings || [];
  if (opts.descriptions !== false && readings.length) {
    var links = readings.map(function (r) {
      var url = r.articleUrl || r.url || "#";
      return '<p><a href="' + esc(url) + '">' + esc(r.articleName || r.title || url) + "</a></p>";
    }).join("\n");
    add({ title: "Further reading", kind: "text", source: { format: "text", filename: "Further reading.html", content: page(title, links) } });
  }

  if (!children.length) return { title: title, kind: "folder", children: [], note: "No downloadable content in this lesson" };
  return { title: title, kind: "folder", children: children };
}

function courseChildren(ctx, token, slug, productId, opts, stats) {
  var r = ctx.fetch(GATEWAY + "/v1/navigation", { headers: clubHeaders(token, slug, productId) });
  if (r.status === 401 || r.status === 403) {
    throw new Error("Hotmart refused this course (HTTP " + r.status + "). Sign in with the account that bought it, then try again.");
  }
  if (!r.ok) throw new Error("course navigation: HTTP " + r.status);
  var body = r.json();
  var modules = body.modules || (Array.isArray(body) ? body : null);
  if (!modules) throw new Error("Hotmart answered the course navigation in an unknown format");
  var hashes = [];
  modules.forEach(function (m) {
    (m.pages || []).forEach(function (p) {
      if (p.hash && !p.locked) hashes.push(p.hash);
    });
  });
  prefetchLessons(ctx, token, slug, productId, hashes);
  return modules.map(function (m) {
    return {
      title: m.name || "Module",
      kind: "folder",
      children: (m.pages || []).map(function (p) {
        return lessonNode(ctx, token, slug, productId, p, opts, stats);
      }),
    };
  });
}

function resolve(url, ctx) {
  var target = parseUrl(url);
  var token = readToken(ctx);
  var opts = ctx.options || {};
  var stats = { media: 0, files: 0, drm: 0, locked: 0, probes: 0 };
  var children, title, thumbnail, notes = [];
  var listing = purchases(ctx, token, target.productId);
  var owned = listing.products;

  if (!target.slug) {
    ctx.log("purchases:", owned.length);
    if (!owned.length) throw new Error(listing.warning || "No courses found in this Hotmart account");
    if (listing.warning) notes.push(listing.warning);
    title = "Hotmart";
    children = owned.map(function (c) {
      if (!c.slug) return { title: c.name, kind: "folder", thumbnail: c.thumbnail, children: [], note: outsideNote(c) };
      try {
        return { title: c.name, kind: "folder", thumbnail: c.thumbnail, children: courseChildren(ctx, token, c.slug, c.id, opts, stats) };
      } catch (e) {
        return { title: c.name, kind: "folder", thumbnail: c.thumbnail, children: [], note: String(e.message || e) };
      }
    });
  } else {
    var productId = target.productId;
    title = target.slug;
    // One club can hold many products (a bundle): the product id decides,
    // the slug is only the fallback when the link carries no id.
    var mine = (productId && owned.filter(function (c) {
      return String(c.id) === String(productId);
    })[0]) || owned.filter(function (c) {
      return !productId && c.slug && c.slug.toLowerCase() === target.slug.toLowerCase();
    })[0];
    if (mine) {
      title = mine.name;
      thumbnail = mine.thumbnail;
      productId = productId || mine.id;
    }
    if (!productId) throw new Error(listing.warning || "This course is not among the purchases of the signed-in Hotmart account");
    children = courseChildren(ctx, token, target.slug, productId, opts, stats);
  }

  ctx.log("media:", stats.media, "files:", stats.files, "drm:", stats.drm, "locked:", stats.locked);
  if (stats.drm || stats.locked) notes.push(stats.drm + " DRM protected and " + stats.locked + " locked items will be skipped");
  return {
    title: title,
    kind: "folder",
    thumbnail: thumbnail || undefined,
    note: notes.join(" ") || undefined,
    children: children,
  };
}

// ── resolveItem ──────────────────────────────────────────────────────

function nextData(html) {
  var m = /<script[^>]*id=["']__NEXT_DATA__["'][^>]*>([\s\S]*?)<\/script>/.exec(html);
  if (!m) throw new Error("the Hotmart player page has changed (__NEXT_DATA__ is gone)");
  return JSON.parse(m[1]);
}

function mediaSource(ctx, media) {
  var r = ctx.fetch(mediaUrl(media), { headers: { Referer: "https://hotmart.com", Accept: "text/html" } });
  if (r.status === 401 || r.status === 403) throw new Error("Hotmart refused this lesson's player (HTTP " + r.status + "). Sign in again.");
  if (!r.ok) throw new Error("player page: HTTP " + r.status);
  var data = nextData(r.text());
  var app = (data.props && data.props.pageProps && data.props.pageProps.applicationData) || {};
  var assets = app.mediaAssets || [];
  if (DRM_MARKERS.test(JSON.stringify(assets)) || app.drm || app.isDrm) return { drm: true };
  if (!assets.length) throw new Error("this lesson's player lists no media");

  if (mediaType(media).indexOf("AUDIO") >= 0) {
    var audio = assets.filter(function (a) { return /audio/i.test(a.contentType || ""); })[0];
    if (!audio || !audio.url) throw new Error("this lesson's player lists no audio");
    return { format: "direct", url: audio.url, headers: { Referer: PLAYER_REFERER } };
  }

  var video = assets.filter(function (a) { return a.url; })[0];
  if (!video) throw new Error("this lesson's player lists no media");
  var headers = { Referer: PLAYER_REFERER };
  if (hlsIsDrm(ctx, video.url, headers)) return { drm: true };
  return { format: "hls", url: video.url, headers: headers };
}

function resolveItem(key, ctx) {
  prefetched = null;
  var p = key.split(":");
  var kind = p[0];
  if (kind === "glink") return googleSource(ctx, p[1], p[2]);
  var token = readToken(ctx);

  if (kind === "att") {
    var info = attachmentInfo(ctx, token, p[3], p[2]);
    if (isDrmAttachment(info)) return { drm: true };
    var direct = info.directDownloadUrl || info.url;
    if (!direct) throw new Error("no download link for this attachment");
    return { format: "direct", url: direct };
  }

  if (kind === "media" || kind === "embed") {
    var lesson = lessonOf(ctx, token, p[1], p[2], p[3]);
    if (lesson.locked) throw new Error("This lesson is locked for this account");
    var index = parseInt(p[4], 10);
    if (kind === "media") {
      var media = mediasOf(lesson)[index];
      if (!media) throw new Error("this lesson no longer has that media");
      return mediaSource(ctx, media);
    }
    var src = iframes(lesson.content)[index];
    var playlist = src && pandaPlaylist(src);
    if (!playlist) throw new Error("this lesson no longer has that player");
    var headers = { Referer: originOf(playlist) };
    if (hlsIsDrm(ctx, playlist, headers)) return { drm: true };
    var source = { format: "hls", url: playlist, headers: headers };
    var captions = pandaCaptions(playlist);
    if (captions) source.subtitles = captions;
    return source;
  }

  throw new Error("unknown item key " + key);
}
