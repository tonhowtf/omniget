// CourseFlix connector for OmniGet Global Downloader.
//
// A CourseFlix course page (https://courseflix.net/course/<slug>) is backed by
// a JSON API reachable, from inside the logged-in browser tab, through a
// same-origin proxy that forwards to api.courseflix.net with the viewer's
// cookies:
//
//   GET  /api/proxy/course/<slug>            course metadata (id, title, ...)
//   GET  /api/proxy/course/<id>/lessons      [{id, number, title, url, duration, subtitle}]
//   GET  /api/proxy/course/<id>/material     {id, link, locked}
//   GET  /api/proxy/course/<id>/archive      {id, link, locked, plan_locked}
//   POST /api/proxy/user/resource-action     {action, course_id} -> {link}
//
// Lesson `url`s are direct .mp4 files on the course's video server
// (e.g. vss2.courseflix.net) behind a freshly signed path that expires, so the
// tree is built lazily: titles/durations come from `resolve`, and the signed
// link for each item is fetched right before it downloads, in `resolveItem`.
//
// Only lessons the signed-in account may watch come back with a non-empty
// `url`; for a visitor without an active plan only the free demo lesson does.

var PROXY = "https://courseflix.net/api/proxy";
var REFERER = "https://courseflix.net/";

function slugFromUrl(url) {
  var m = url.match(/\/course\/([^\/?#]+)/);
  if (!m) throw new Error("Not a CourseFlix course URL: " + url);
  return m[1];
}

function pad2(n) {
  n = String(n);
  return n.length < 2 ? "0" + n : n;
}

function sanitize(name) {
  return String(name || "")
    .replace(/[\/\\:*?"<>|\x00-\x1f]/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 150) || "untitled";
}

function extFromUrl(u, fallback) {
  var m = String(u || "").split(/[?#]/)[0].match(/\.([a-z0-9]{2,5})$/i);
  return m ? m[1].toLowerCase() : fallback;
}

function originFromUrl(url) {
  var m = /^https?:\/\/((?:www\.)?courseflix\.net)/i.exec(url || "");
  return m ? "https://" + m[1].toLowerCase() : "https://courseflix.net";
}

function proxyBase(url) {
  return originFromUrl(url) + "/api/proxy";
}

function getCourse(ctx, url, slug) {
  return ctx.fetchJson(proxyBase(url) + "/course/" + encodeURIComponent(slug));
}

function getLessons(ctx, url, courseId) {
  var list = ctx.fetchJson(proxyBase(url) + "/course/" + courseId + "/lessons");
  return Array.isArray(list) ? list : [];
}

function resolve(url, ctx) {
  var slug = slugFromUrl(url);
  var course = getCourse(ctx, url, slug);
  var courseId = course.id;
  var lessons = getLessons(ctx, url, courseId);

  ctx.log("CourseFlix course " + courseId + " \"" + course.title + "\": " +
    lessons.length + " lessons, subscribed=" + !!course.subscribed);

  var children = [];

  lessons.forEach(function (l) {
    var num = l.number || children.length + 1;
    var base = pad2(num) + " - " + sanitize(l.title || ("Lesson " + num));
    var locked = !l.url;

    children.push({
      title: l.title || ("Lesson " + num),
      kind: "video",
      key: "lesson:" + courseId + ":" + l.id,
      note: (l.duration || "") + (locked ? " · locked (needs an active plan)" : ""),
      source: { format: "lazy", filename: base + ".mp4" },
    });

    if (ctx.options.subtitles && l.subtitle) {
      children.push({
        title: l.title + " (subtitles)",
        kind: "subtitle",
        key: "sub:" + courseId + ":" + l.id,
        source: { format: "lazy", filename: base + "." + extFromUrl(l.subtitle, "vtt") },
      });
    }
  });

  var attachments = [];
  if (ctx.options.material) {
    attachments.push({
      title: "Material",
      kind: "file",
      key: "res:materials:" + courseId,
      note: "course material",
      source: { format: "lazy", filename: "Material" },
    });
  }
  if (ctx.options.archive) {
    attachments.push({
      title: "Archive",
      kind: "file",
      key: "res:archive:" + courseId,
      note: "course archive (6-month plan)",
      source: { format: "lazy", filename: "Archive" },
    });
  }
  if (attachments.length) {
    children.push({ title: "Attachments", kind: "folder", children: attachments });
  }

  return {
    title: course.title || slug,
    key: "course:" + courseId,
    thumbnail: course.thumbnail || course.image || course.cover || undefined,
    children: children,
  };
}

function resolveItem(key, ctx) {
  var parts = key.split(":");
  var origin = originFromUrl(ctx.url);
  var referer = origin + "/";

  if (parts[0] === "lesson" || parts[0] === "sub") {
    var courseId = parts[1];
    var lessonId = parts[2];
    var lessons = getLessons(ctx, ctx.url, courseId);
    var lesson = null;
    for (var i = 0; i < lessons.length; i++) {
      if (String(lessons[i].id) === String(lessonId)) { lesson = lessons[i]; break; }
    }
    if (!lesson) throw new Error("Lesson " + lessonId + " not found");

    if (parts[0] === "sub") {
      if (!lesson.subtitle) throw new Error("No subtitle for lesson " + lessonId);
      return { format: "direct", url: lesson.subtitle, headers: { Referer: referer } };
    }
    if (!lesson.url) {
      throw new Error("Lesson \"" + (lesson.title || lessonId) +
        "\" is locked — sign in with an active CourseFlix plan.");
    }
    return {
      format: "direct",
      url: lesson.url,
      ext: extFromUrl(lesson.url, "mp4"),
      headers: { Referer: referer },
    };
  }

  if (parts[0] === "res") {
    var action = parts[1];           // "materials" | "archive"
    var cid = parts[2];
    var res = ctx.fetch(origin + "/api/proxy/user/resource-action", {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json" },
      body: JSON.stringify({ action: action, course_id: Number(cid) }),
    });
    if (res.status === 401) throw new Error("Not signed in — log in to CourseFlix first.");
    if (res.status === 403) throw new Error("Downloads are disabled for this account / plan.");
    if (res.status === 429) throw new Error("Daily download limit reached — try again later.");
    if (!res.ok) throw new Error(action + " unavailable (HTTP " + res.status + ")");
    var data = res.json();
    if (!data || !data.link) throw new Error(action + " link not available.");
    return {
      format: "direct",
      url: data.link,
      ext: extFromUrl(data.link, action === "archive" ? "zip" : "pdf"),
      headers: { Referer: referer },
    };
  }

  throw new Error("Unknown item key: " + key);
}
