// Udemy connector for the OmniGet Global Downloader.
//
// resolve(url, ctx)      -> course tree (sections -> lecture files) or My Courses
//                           library list. Media, captions and attachments are lazy
//                           items (key) so signed links are fetched at download time.
// resolveItem(key, ctx)  -> fresh source for one lazy item.

var ASSET_FIELDS =
  "title,filename,asset_type,status,is_external,media_license_token,course_is_drmed," +
  "media_sources,captions,stream_urls,download_urls,external_url,body,slides,slide_urls";

var HLS_DRM_MARKERS =
  /SAMPLE-AES|com\.widevine|com\.apple\.streamingkeydelivery|com\.microsoft\.playready|skd:\/\//i;

var CLOUDFLARE_MARKERS =
  /Just a moment|cf-browser-verification|__cf_chl|Checking your browser|Attention Required!\s*\|\s*Cloudflare/i;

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
    "<style>body{font:16px/1.5 system-ui,sans-serif;max-width:820px;margin:2rem auto;padding:0 1rem}" +
    ".q{border-top:1px solid #ccc;padding:1rem 0}.ok{background:#d9f7d9}li{margin:.3rem 0;padding:.2rem .4rem;border-radius:6px}" +
    "pre{background:#f4f4f4;padding:.8rem;overflow:auto}details{margin:.5rem 0}</style></head><body><h1>" +
    esc(title) + "</h1>\n" + body + "\n</body></html>"
  );
}

function isHls(url, type) {
  type = (type || "").toLowerCase();
  return type === "application/x-mpegurl" || type === "application/vnd.apple.mpegurl" || /\.m3u8(\?|$)/i.test(url || "");
}

function isDash(url, type) {
  type = (type || "").toLowerCase();
  return type === "application/dash+xml" || /\.mpd(\?|$)/i.test(url || "");
}

function isDirectVideo(url, type) {
  type = (type || "").toLowerCase();
  if (type === "video/mp4" || type === "video/webm") return true;
  if (!type && /\.(mp4|m4v|webm)(\?|$)/i.test(url || "")) return true;
  return false;
}

function height(label) {
  var m = /^(\d+)/.exec(label || "");
  return m ? parseInt(m[1], 10) : 0;
}

function videoSources(a) {
  var out = [];
  function push(url, h, kind) {
    if (!url || out.some(function (s) { return s.url === url; })) return;
    out.push({ url: url, height: h, hls: kind === "hls", dash: kind === "dash" });
  }
  var videos = (a.stream_urls && a.stream_urls.Video) || [];
  videos.forEach(function (v) {
    if ((v.label || "").toLowerCase() === "audio") return;
    if (isHls(v.file, v.type)) push(v.file, 0, "hls");
    else if (isDirectVideo(v.file, v.type)) push(v.file, height(v.label), "direct");
    else if (isDash(v.file, v.type)) push(v.file, 0, "dash");
  });
  (a.media_sources || []).forEach(function (s) {
    if (isDirectVideo(s.src, s.type)) push(s.src, height(s.label), "direct");
    else if (isHls(s.src, s.type)) push(s.src, 0, "hls");
    else if (isDash(s.src, s.type)) push(s.src, 0, "dash");
  });
  var dlVideos = (a.download_urls && a.download_urls.Video) || [];
  dlVideos.forEach(function (v) {
    if (isDirectVideo(v.file, v.type)) push(v.file, height(v.label), "direct");
  });
  return out;
}

function playableSources(sources, drmFlagged) {
  return sources.filter(function (s) {
    // DASH manifests on DRM-flagged Udemy assets require Widevine license keys.
    return !(s.dash && drmFlagged);
  });
}

// DRM only when there is a license token (or the course is flagged) and no
// plain MP4/HLS source. Such lectures are listed and never downloaded.
function drmOnly(a, sources) {
  var drm = !!a.course_is_drmed || (a.media_license_token !== null && a.media_license_token !== undefined);
  return drm && playableSources(sources, drm).length === 0;
}

function hlsIsDrm(ctx, url, headers) {
  try {
    var r = ctx.fetch(url, { headers: headers });
    if (!r.ok) return false;
    var master = r.text();
    if (HLS_DRM_MARKERS.test(master)) return true;
    var variant = /^(?!#)\S+/m.exec(master);
    if (!variant || !/#EXT-X-STREAM-INF/.test(master)) return false;
    var next = /^https?:/.test(variant[0]) ? variant[0] : url.replace(/[^\/?#]*(\?.*)?$/, "") + variant[0];
    return HLS_DRM_MARKERS.test(ctx.fetch(next, { headers: headers }).text());
  } catch (e) {
    ctx.log("could not inspect HLS playlist:", String(e));
    return false;
  }
}

function firstDownloadUrl(a) {
  var d = a && a.download_urls;
  if (!d) return null;
  for (var k in d) {
    if (Array.isArray(d[k]) && d[k].length && d[k][0].file) return d[k][0].file;
  }
  return null;
}

function withExt(name, fallback) {
  return /\.[a-z0-9]{1,5}$/i.test(name || "") ? name : name + "." + fallback;
}

function parsePortal(url) {
  var m = /^https?:\/\/(?:([a-z0-9-]+)\.)?udemy\.com(?::\d+)?(\/|$|\?|#)/i.exec(url);
  if (!m) throw new Error("not a Udemy URL: " + url);
  return (m[1] || "www").toLowerCase();
}

function parseTarget(url) {
  var portal = parsePortal(url);
  var course = /^https?:\/\/(?:[a-z0-9-]+\.)?udemy\.com\/course\/([^\/?#]+)/i.exec(url);
  if (course) return { mode: "course", portal: portal, slug: decodeURIComponent(course[1]), courseId: null };
  if (/^https?:\/\/(?:[a-z0-9-]+\.)?udemy\.com\/course-dashboard-redirect(?:\/|\?|$)/i.test(url)) {
    var cid = /[?&]course_id=(\d+)/i.exec(url);
    if (cid) return { mode: "course", portal: portal, slug: null, courseId: cid[1] };
  }
  if (
    /^https?:\/\/(?:[a-z0-9-]+\.)?udemy\.com\/(?:(?:home\/)?my-courses|organization\/home)(?:\/|\?|$)/i.test(url) ||
    /^https?:\/\/(?:[a-z0-9-]+\.)?udemy\.com\/?(?:\?.*|#.*)?$/i.test(url)
  ) {
    return { mode: "library", portal: portal, slug: null, courseId: null };
  }
  throw new Error("open a Udemy course page (udemy.com/course/<slug>/) or My Learning (udemy.com/home/my-courses/learning/)");
}

function session(url, ctx) {
  var portal = parsePortal(url);
  var cookies = ctx.cookies(portal + ".udemy.com") || {};
  if (!cookies.access_token && !cookies.dj_session_id && portal === "www") {
    var apex = ctx.cookies("udemy.com") || {};
    for (var k in apex) {
      if (!cookies[k]) cookies[k] = apex[k];
    }
  }
  var headers = {
    Accept: "application/json, text/plain, */*",
    "X-Requested-With": "XMLHttpRequest",
    Referer: "https://" + portal + ".udemy.com/",
  };
  if (cookies.access_token) {
    headers.Authorization = "Bearer " + cookies.access_token;
    headers["X-Udemy-Authorization"] = "Bearer " + cookies.access_token;
  }
  if (cookies.csrftoken) {
    headers["X-CSRFToken"] = cookies.csrftoken;
  }
  var loggedIn = !!(cookies.access_token || cookies.dj_session_id || cookies.client_id);
  return {
    portal: portal,
    base: "https://" + portal + ".udemy.com/api-2.0",
    auth: headers,
    loggedIn: loggedIn,
  };
}

function isCloudflareResponse(r) {
  if (!r || (r.status !== 403 && r.status !== 503)) return false;
  var body = "";
  try {
    body = r.text() || "";
  } catch (e) {}
  return CLOUDFLARE_MARKERS.test(body);
}

function fetchApiJson(ctx, url, headers) {
  var r = ctx.fetch(url, { headers: headers });
  if (isCloudflareResponse(r)) {
    throw new Error(
      "Cloudflare blocked the request to Udemy (HTTP " +
        r.status +
        "). Open Udemy in the visible browser window, finish the security check, then try again."
    );
  }
  if (!r.ok) throw new Error("HTTP " + r.status + " for " + url);
  return r.json();
}

function get(s, ctx, path, query) {
  return fetchApiJson(ctx, s.base + path + (query ? "?" + ctx.query(query) : ""), s.auth);
}

// Every page of a paginated endpoint.
function all(s, ctx, path, query) {
  var out = [];
  var r = get(s, ctx, path, query);
  out = out.concat(r.results || []);
  while (r.next) {
    r = fetchApiJson(ctx, r.next, s.auth);
    out = out.concat(r.results || []);
  }
  return out;
}

function lectureAsset(s, ctx, cid, lid) {
  return get(s, ctx, "/users/me/subscribed-courses/" + cid + "/lectures/" + lid + "/", {
    "fields[lecture]": "asset,supplementary_assets",
    "fields[asset]": ASSET_FIELDS,
  }).asset || {};
}

function captionLang(c) {
  return (c.locale_id || c.srclang || c.language || "und").split("_")[0].toLowerCase();
}

function captionLangs(captions) {
  return captions.map(captionLang).filter(function (l, i, all) { return all.indexOf(l) === i; }).sort();
}

function captionMode(opts) {
  return String(opts.captions == null ? "auto" : opts.captions).toLowerCase().trim();
}

function preferredLocales(ctx, courseLocale) {
  var out = (ctx.captionLocales || []).map(function (l) { return String(l).replace("-", "_").toLowerCase(); });
  try {
    var browser = ctx.page.eval("navigator.language");
    if (browser) out.push(String(browser).replace("-", "_").toLowerCase());
  } catch (e) {
    ctx.log("browser language:", String(e));
  }
  if (courseLocale) out.push(String(courseLocale).toLowerCase());
  out.push("en");
  return out;
}

// One caption per lecture, always the same one: the person's language, then
// the course's, then English. Written by a person wins over auto-generated.
function autoCaption(captions, prefs) {
  var locale = function (c) { return (c.locale_id || "").toLowerCase(); };
  var rank = function (list) {
    return list.slice().sort(function (a, b) {
      return (a.source === "auto") - (b.source === "auto") || (locale(a) < locale(b) ? -1 : locale(a) > locale(b) ? 1 : 0);
    });
  };
  for (var i = 0; i < prefs.length; i++) {
    var want = prefs[i];
    var exact = rank(captions.filter(function (c) { return locale(c) === want; }));
    if (exact.length) return exact[0];
    var lang = want.split("_")[0];
    var same = rank(captions.filter(function (c) { return captionLang(c) === lang; }));
    if (same.length) return same[0];
  }
  return null;
}

function wantCaption(opts, c) {
  var want = captionMode(opts);
  if (want === "none" || want === "") return false;
  if (want === "all") return true;
  var langs = want.split(/[\s,]+/);
  return langs.indexOf(captionLang(c)) >= 0 || langs.indexOf((c.locale_id || "").toLowerCase()) >= 0;
}

function courseId(ctx, s, slug) {
  try {
    var res = ctx.fetch("https://" + s.portal + ".udemy.com/course/" + slug + "/", {
      headers: { Accept: "text/html", Referer: "https://" + s.portal + ".udemy.com/" },
    });
    if (isCloudflareResponse(res)) {
      ctx.log("course page hit Cloudflare, trying API fallback");
    } else if (res.ok) {
      var html = res.text();
      var m =
        /data-clp-course-id="(\d+)"/.exec(html) ||
        /&quot;courseId&quot;:\s*(\d+)/.exec(html) ||
        /"courseId":\s*(\d+)/.exec(html) ||
        /&quot;course_id&quot;:\s*(\d+)/.exec(html);
      if (m) return { id: m[1] };
    }
  } catch (e) {
    ctx.log("course page:", String(e));
  }
  try {
    var c = get(s, ctx, "/courses/" + slug + "/", { "fields[course]": "id,title,image_480x270,image_240x135" });
    if (c && c.id) return { id: String(c.id), title: c.title, thumbnail: c.image_480x270 || c.image_240x135 };
  } catch (e) {
    if (/Cloudflare/.test(String(e))) throw e;
    ctx.log("courses/slug:", String(e));
  }
  var r = get(s, ctx, "/users/me/subscribed-courses/", {
    "fields[course]": "id,url,title,published_title,image_480x270,image_240x135",
    page_size: 100,
    search: slug.replace(/-/g, " "),
  });
  var hit = (r.results || []).filter(function (c) { return c.published_title === slug; })[0];
  if (hit) return { id: String(hit.id), title: hit.title, thumbnail: hit.image_480x270 || hit.image_240x135 };
  throw new Error("Could not find this course. Sign in with the account enrolled in it, then try again.");
}

function resolveLibrary(s, ctx) {
  var list = [];
  var seen = {};
  function addCourse(c) {
    if (!c || !c.id || seen[c.id]) return;
    seen[c.id] = true;
    var path = c.url || (c.published_title ? "/course/" + c.published_title + "/" : "/course-dashboard-redirect/?course_id=" + c.id);
    var origin = /^https?:\/\//i.test(path) ? path : "https://" + s.portal + ".udemy.com" + path;
    list.push({
      title: c.title || "Course " + c.id,
      kind: "folder",
      thumbnail: c.image_480x270 || c.image_240x135 || undefined,
      note: c.headline || undefined,
      origin: origin,
      children: [],
    });
  }
  try {
    var subs = all(s, ctx, "/users/me/subscribed-courses/", {
      page_size: 50,
      ordering: "-last_accessed",
      "fields[course]": "id,title,url,published_title,image_480x270,image_240x135,headline",
    });
    subs.forEach(addCourse);
  } catch (e) {
    if (/Cloudflare/.test(String(e))) throw e;
    if (/HTTP 40[13]/.test(String(e))) {
      throw new Error("Sign in to Udemy first to load your enrolled courses.");
    }
    throw e;
  }
  try {
    var enrolled = get(s, ctx, "/users/me/subscription-course-enrollments/", {
      page_size: 50,
      "fields[course]": "id,title,url,published_title,image_480x270,image_240x135,headline",
    });
    (enrolled.results || []).forEach(addCourse);
  } catch (e) {
    ctx.log("subscription-course-enrollments skipped:", String(e));
  }
  if (!list.length) {
    throw new Error(
      s.loggedIn
        ? "No enrolled Udemy courses were found on this account."
        : "Sign in to Udemy first to load your enrolled courses."
    );
  }
  ctx.log("library courses:", list.length);
  return {
    title: "My Udemy Courses",
    kind: "folder",
    children: list,
  };
}

// ── quizzes, coding exercises and practice tests as HTML ─────────────

function quizHtml(title, assessments) {
  if (assessments.length === 1 && assessments[0].assessment_type === "coding-problem") {
    var p = assessments[0].prompt || {};
    var files = function (label, list) {
      if (!list || !list.length) return "";
      return "<h2>" + label + "</h2>" + list.map(function (f) {
        return "<details><summary>" + esc(f.file_name) + "</summary><pre>" + esc(f.content) + "</pre></details>";
      }).join("");
    };
    return page(title, (p.instructions ? "<h2>Instructions</h2>" + p.instructions : "") +
      files("Tests", p.test_files) + files("Solution", p.solution_files) + files("Starter files", p.initial_files));
  }
  var body = assessments.map(function (a, i) {
    var p = a.prompt || {};
    var correct = a.correct_response || [];
    var letters = "abcdefghijklmnop";
    var answers = (p.answers || []).map(function (ans, j) {
      var ok = correct.indexOf(letters[j]) >= 0;
      var fb = p.feedbacks && p.feedbacks[j] ? "<br><small>" + p.feedbacks[j] + "</small>" : "";
      return "<li class=" + (ok ? "ok" : "no") + ">" + (ok ? "✔ " : "") + ans + fb + "</li>";
    }).join("");
    var extra = a.assessment_type === "fill-in-the-blank" ? "<p><b>Answer:</b> " + esc(correct.join(", ")) + "</p>" : "";
    return "<div class=q><h3>" + (i + 1) + ". " + (p.question || esc(a.question_plain)) + "</h3>" +
      (answers ? "<ol type=a>" + answers + "</ol>" : "") + extra +
      (p.explanation ? "<details><summary>Explanation</summary>" + p.explanation + "</details>" : "") + "</div>";
  }).join("\n");
  return page(title, body || "<p>(empty quiz)</p>");
}

function practiceHtml(title, practice, instructions, solutions, questions) {
  var part = function (label, list) {
    if (!list || !list.length) return "";
    return "<h2>" + label + "</h2>" + list.map(function (c) {
      var a = c.asset;
      return (c.body || "") + (a ? "<p>📎 " + esc(a.title) + (a.external_url ? " — <a href=\"" + esc(a.external_url) + "\">" + esc(a.external_url) + "</a>" : "") + "</p>" : "");
    }).join("\n");
  };
  var qs = questions && questions.length
    ? "<h2>Questions</h2>" + questions.map(function (q, i) {
        return "<div class=q><h3>" + (i + 1) + "</h3>" + (q.body || "") + (q.answer ? "<details><summary>Answer</summary>" + q.answer + "</details>" : "") + "</div>";
      }).join("\n")
    : "";
  return page(title, (practice.description || "") + part("Instructions", instructions) + qs + part("Solution", solutions));
}

// ── resolve ──────────────────────────────────────────────────────────

function resolve(url, ctx) {
  var target = parseTarget(url);
  var s = session(url, ctx);
  if (!s.loggedIn) ctx.log("no Udemy session cookie: sign in in the browser first");
  if (target.mode === "library") {
    return resolveLibrary(s, ctx);
  }

  var opts = ctx.options || {};
  var srt = opts.caption_format === "srt";

  var found = target.courseId ? { id: target.courseId } : courseId(ctx, s, target.slug);
  var cid = found.id;
  var title = found.title;
  var thumbnail = found.thumbnail || null;
  var courseLocale = null;
  try {
    var info = get(s, ctx, "/courses/" + cid + "/", {
      "fields[course]": "title,locale,image_480x270,image_240x135",
    });
    title = title || info.title;
    thumbnail = thumbnail || info.image_480x270 || info.image_240x135 || null;
    courseLocale = info.locale && (info.locale.locale || info.locale);
  } catch (e) {
    if (/Cloudflare/.test(String(e))) throw e;
    title = title || target.slug || "Course " + cid;
  }
  var prefs = captionMode(opts) === "auto" ? preferredLocales(ctx, courseLocale) : [];

  var items;
  try {
    items = all(s, ctx, "/courses/" + cid + "/subscriber-curriculum-items/", {
      page_size: 200,
      "fields[lecture]": "title,object_index,asset,supplementary_assets",
      "fields[quiz]": "title,object_index,type",
      "fields[practice]": "title,object_index",
      "fields[chapter]": "title,object_index",
      "fields[asset]": ASSET_FIELDS,
      caching_intent: "True",
    });
  } catch (e) {
    if (/Cloudflare/.test(String(e))) throw e;
    if (/HTTP 40[13]/.test(String(e))) {
      throw new Error("Udemy refused this course. Sign in with the account enrolled in it, then try again. (" + String(e.message || e) + ")");
    }
    throw e;
  }
  ctx.log("course", cid, "curriculum items:", items.length);

  // WHY: Udemy's bulk curriculum response often omits stream_urls/media_sources
  // even on downloadable lectures. Probe one candidate lecture before trusting a
  // bulk drmOnly() result so playable courses are never falsely marked all-DRM.
  var bulkOmitsMedia = false;
  var probedBulk = false;
  function checkBulkMediaOmitted(lectureId) {
    if (probedBulk) return bulkOmitsMedia;
    probedBulk = true;
    try {
      var probed = lectureAsset(s, ctx, cid, lectureId);
      var probedSources = videoSources(probed);
      if (!drmOnly(probed, probedSources) && probedSources.length > 0) {
        bulkOmitsMedia = true;
        ctx.log("bulk curriculum omitted media URLs; deferring per-lecture resolution");
      }
    } catch (e) {
      ctx.log("bulk media probe skipped:", String(e));
    }
    return bulkOmitsMedia;
  }

  var sections = [];
  var current = null;
  var n = 0;
  var stats = { video: 0, drm: 0, quiz: 0, practice: 0, files: 0, skipped: 0 };

  function section(t) {
    current = { title: t, kind: "folder", children: [] };
    sections.push(current);
    n = 0;
  }
  function add(node) {
    current.children.push(node);
  }

  items.forEach(function (it) {
    if (it._class === "chapter") {
      section(it.title);
      return;
    }
    if (!current) section("Introduction");
    n++;
    var num = pad(n);
    var lt = it.title || "Item " + num;

    if (it._class === "quiz") {
      if (opts.quizzes === false) { stats.skipped++; return; }
      stats.quiz++;
      add({ title: lt, kind: "text", key: "quiz:" + it.id, note: it.type, source: { format: "lazy", filename: num + " - " + lt + ".html" } });
      return;
    }
    if (it._class === "practice") {
      if (opts.practice === false) { stats.skipped++; return; }
      stats.practice++;
      add({ title: lt, kind: "text", key: "practice:" + cid + ":" + it.id, note: "practice", source: { format: "lazy", filename: num + " - " + lt + ".html" } });
      return;
    }
    if (it._class !== "lecture") {
      stats.skipped++;
      ctx.log("skipped", it._class, lt);
      return;
    }

    var a = it.asset || {};
    var type = (a.asset_type || "").toLowerCase();

    if (type === "video" || type === "videomashup") {
      stats.video++;
      var sources = videoSources(a);
      var isDrm = drmOnly(a, sources);
      if (isDrm && !sources.length && checkBulkMediaOmitted(it.id)) {
        isDrm = false;
      }
      var lecture = null;
      if (isDrm) {
        stats.drm++;
        add({ title: lt, kind: "video", drm: true, note: "DRM protected", source: { format: "lazy", filename: num + " - " + lt + ".mp4" } });
      } else {
        lecture = { title: lt, kind: "video", key: "lecture:" + cid + ":" + it.id, source: { format: "lazy", filename: num + " - " + lt + ".mp4" } };
        add(lecture);
      }
      var offered = (a.captions || []).filter(function (c) { return !c._class || c._class === "caption"; });
      var lectureCaptions;
      if (captionMode(opts) === "auto") {
        var chosen = autoCaption(offered, prefs);
        lectureCaptions = chosen ? [chosen] : [];
      } else {
        lectureCaptions = offered.filter(function (c) { return wantCaption(opts, c); });
      }
      if (!lectureCaptions.length && offered.length && captionMode(opts) !== "none" && captionMode(opts) !== "" && !isDrm) {
        lecture.note = "Captions only in: " + captionLangs(offered).join(", ") + ". Choose them in the helper's caption languages.";
      }
      lectureCaptions.forEach(function (c) {
        var lang = captionLang(c) + (c.source === "auto" ? ".auto" : "");
        add({
          title: lt + " (" + lang + ")",
          kind: "subtitle",
          key: "caption:" + cid + ":" + it.id + ":" + (c.locale_id || lang) + ":" + (c.source || ""),
          source: { format: "lazy", filename: num + " - " + lt + "." + lang + (srt ? ".srt" : ".vtt"), convert: srt ? "srt" : undefined },
        });
      });
    } else if (type === "article") {
      add({ title: lt, kind: "text", source: { format: "text", filename: num + " - " + lt + ".html", content: page(lt, a.body || "") } });
    } else if (type === "externallink") {
      add({ title: lt, kind: "link", source: { format: "link", url: a.external_url, filename: num + " - " + lt + ".url" } });
    } else if (type) {
      stats.files++;
      var name = a.filename || lt;
      var ext = type === "audio" ? "mp3" : type === "presentation" || type === "e-book" ? "pdf" : "bin";
      add({ title: lt, kind: type === "audio" ? "audio" : "file", key: "file:" + cid + ":" + it.id, note: a.asset_type, source: { format: "lazy", filename: num + " - " + withExt(name, ext) } });
      var slides = a.slide_urls || a.slides;
      if (opts.slides && Array.isArray(slides) && slides.length) {
        add({
          title: lt + " (slides)",
          kind: "folder",
          children: slides.map(function (sl, i) {
            var u = typeof sl === "string" ? sl : sl && (sl.url || sl.src || sl.file);
            return { title: "Slide " + (i + 1), kind: "file", key: "slide:" + cid + ":" + it.id + ":" + i, source: { format: u ? "direct" : "lazy", url: u || undefined, filename: pad(i + 1) + ".jpg" } };
          }),
        });
      }
    } else {
      stats.skipped++;
    }

    (it.supplementary_assets || []).forEach(function (sa) {
      var stype = (sa.asset_type || "").toLowerCase();
      var sname = sa.filename || sa.title || "attachment";
      if (stype === "externallink") {
        if (sa.external_url) add({ title: sname, kind: "link", source: { format: "link", url: sa.external_url, filename: num + " - " + sname + ".url" } });
        return;
      }
      stats.files++;
      add({ title: sname, kind: "file", key: "supp:" + cid + ":" + it.id + ":" + sa.id, note: "attachment", source: { format: "lazy", filename: num + " - " + withExt(sname, "bin") } });
    });
  });

  ctx.log("videos:", stats.video, "drm:", stats.drm, "files:", stats.files, "quizzes:", stats.quiz, "practice:", stats.practice, "skipped:", stats.skipped);
  return {
    title: title,
    kind: "folder",
    thumbnail: thumbnail || undefined,
    note: stats.drm ? stats.drm + " DRM lectures will be skipped" : undefined,
    children: sections.filter(function (x) { return x.children.length; }),
  };
}

// ── resolveItem ──────────────────────────────────────────────────────

function resolveItem(key, ctx) {
  var s = session(ctx.url, ctx);
  var p = key.split(":");
  var kind = p[0];

  if (kind === "lecture") {
    var a = lectureAsset(s, ctx, p[1], p[2]);
    var sources = videoSources(a);
    var drmFlagged = !!a.course_is_drmed || (a.media_license_token !== null && a.media_license_token !== undefined);
    if (drmOnly(a, sources)) return { drm: true };
    var usable = playableSources(sources, drmFlagged);
    if (!usable.length) throw new Error("You cannot watch this lecture with this account (no media source for lecture " + p[2] + ")");
    var referer = { Referer: "https://" + s.portal + ".udemy.com/" };
    var hls = usable.filter(function (x) { return x.hls; })[0];
    var mp4 = usable.filter(function (x) { return !x.hls && !x.dash; }).sort(function (x, y) { return y.height - x.height; })[0];
    var dash = usable.filter(function (x) { return x.dash; })[0];

    var pick = null;
    // Direct MP4 tops out at 720p; prefer clean HLS when it can go higher,
    // falling back to MP4 if the HLS playlist carries DRM encryption tags.
    if (hls && (!mp4 || mp4.height < 1080)) {
      if (!hlsIsDrm(ctx, hls.url, referer)) {
        pick = { format: "hls", url: hls.url };
      } else if (mp4) {
        pick = { format: "direct", url: mp4.url };
      } else {
        return { drm: true };
      }
    } else if (mp4) {
      pick = { format: "direct", url: mp4.url };
    } else if (hls) {
      if (hlsIsDrm(ctx, hls.url, referer)) return { drm: true };
      pick = { format: "hls", url: hls.url };
    } else if (dash) {
      pick = { format: "dash", url: dash.url };
    } else {
      return { drm: true };
    }
    pick.headers = referer;
    return pick;
  }

  if (kind === "caption") {
    var ca = lectureAsset(s, ctx, p[1], p[2]);
    var want = p[3], source = p[4] || "";
    var matching = (ca.captions || []).filter(function (x) { return (x.source || "") === source; });
    var c = matching.filter(function (x) { return x.locale_id === want; })[0] || matching.filter(function (x) { return captionLang(x) === want; })[0];
    if (!c || !c.url) throw new Error("caption " + want + " not found");
    return { format: "direct", url: c.url };
  }

  if (kind === "file") {
    var fa = lectureAsset(s, ctx, p[1], p[2]);
    var f = firstDownloadUrl(fa);
    if (!f) throw new Error("no download link for this file");
    return { format: "direct", url: f };
  }

  if (kind === "slide") {
    var sa = lectureAsset(s, ctx, p[1], p[2]);
    var list = sa.slide_urls || sa.slides || [];
    var sl = list[parseInt(p[3], 10)];
    var u = typeof sl === "string" ? sl : sl && (sl.url || sl.src || sl.file);
    if (!u) throw new Error("slide not found");
    return { format: "direct", url: u };
  }

  if (kind === "supp") {
    var r = get(s, ctx, "/users/me/subscribed-courses/" + p[1] + "/lectures/" + p[2] + "/supplementary-assets/" + p[3] + "/", {
      "fields[asset]": "download_urls,external_url,filename,title,asset_type",
    });
    var su = firstDownloadUrl(r);
    if (su) return { format: "direct", url: su };
    if (r.external_url) return { format: "link", url: r.external_url };
    throw new Error("no download link for this attachment");
  }

  if (kind === "quiz") {
    var assessments = all(s, ctx, "/quizzes/" + p[1] + "/assessments/", {
      page_size: 250,
      "fields[assessment]": "id,assessment_type,prompt,correct_response,section,question_plain,related_lectures",
    });
    var qt = "Quiz";
    return { format: "text", content: quizHtml(qt, assessments) };
  }

  if (kind === "practice") {
    var cid = p[1], pid = p[2];
    var practice = get(s, ctx, "/practices/" + pid + "/", { "fields[practice]": "is_free,estimated_duration,description,num_submissions", course_id: cid });
    var comp = function (t) {
      return all(s, ctx, "/practices/" + pid + "/components/", { type: t, "fields[practice_component]": "body,asset,display_type", "fields[asset]": "asset_type,title,external_url", course_id: cid });
    };
    var questions = all(s, ctx, "/practices/" + pid + "/questions/", { "fields[practice_question]": "body,answer", course_id: cid });
    return { format: "text", content: practiceHtml("Practice", practice, comp("instruction"), comp("solution"), questions) };
  }

  throw new Error("unknown item key " + key);
}
