import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  detectPlatformIdFromUrl,
  isCourseLibrary,
  isKnownCoursePlatform,
  isClosedCourse,
  isLazyCourseCard,
  libraryEntries,
  nodeCategory,
  platformLibraryUrl,
  platformName,
  platformVisual,
  protectedAlongside,
  sessionPlatformId,
  summarizeCurriculum,
  type GdTreeNode,
} from "./platform-visuals";

const STATIC_DIR = path.resolve(import.meta.dirname, "../../../static");

const KNOWN_PLATFORMS = [
  "hotmart",
  "udemy",
  "branas",
  "100tasks",
  "entregadigital",
  "fisicacomrenatobrito",
  "ggcheckout",
  "tle-eliminators",
  "courseflix",
  "bunkr",
  "rocketseat",
  "teachable",
  "kajabi",
  "skool",
  "gumroad",
];

describe("platform-visuals", () => {
  it("resolves an authentic local logo asset on disk for every known platform", () => {
    for (const id of KNOWN_PLATFORMS) {
      const visual = platformVisual(id);
      expect(visual.logoSrc, `missing logoSrc for ${id}`).toBeTruthy();
      const assetPath = path.join(STATIC_DIR, visual.logoSrc!.replace(/^\//, ""));
      expect(fs.existsSync(assetPath), `missing logo file ${assetPath}`).toBe(true);
      expect(fs.statSync(assetPath).size, `empty logo file ${assetPath}`).toBeGreaterThan(200);
    }
  });

  it("ships all four custom Loop notification stickers in static/icons/notifications", () => {
    for (const kind of ["success", "error", "info", "warning"]) {
      const assetPath = path.join(STATIC_DIR, "icons", "notifications", `${kind}.webp`);
      expect(fs.existsSync(assetPath), `missing notification sticker ${assetPath}`).toBe(true);
      expect(fs.statSync(assetPath).size).toBeGreaterThan(1000);
    }
  });

  it("detects platform IDs from pasted course and site URLs", () => {
    expect(detectPlatformIdFromUrl("https://consumer.hotmart.com/purchase")).toBe("hotmart");
    expect(detectPlatformIdFromUrl("https://www.udemy.com/course/rust/")).toBe("udemy");
    expect(detectPlatformIdFromUrl("https://udemy.com/course/rust/")).toBe("udemy");
    expect(detectPlatformIdFromUrl("https://acme.udemy.com/course/rust/")).toBe("udemy");
    expect(detectPlatformIdFromUrl("https://www.courseflix.net/course/algo")).toBe("courseflix");
    expect(detectPlatformIdFromUrl("app.branas.io/public/login")).toBe("branas");
    expect(detectPlatformIdFromUrl("https://reservatoriodedopamina.entregadigital.app.br/login")).toBe("entregadigital");
    expect(detectPlatformIdFromUrl("https://dashboard.tle-eliminators.com/")).toBe("tle-eliminators");
    expect(detectPlatformIdFromUrl("https://bunkr.si/a/abc123")).toBe("bunkr");
    expect(detectPlatformIdFromUrl("not a url")).toBeNull();
  });

  it.each([
    ["https://i9educacao.edu.br/student-panel", "i9educacao", "i9 Educação"],
    ["https://academy.thinkific.com/courses/1", "thinkific", "Thinkific"],
    ["https://www.coursera.org/learn/example", "coursera", "Coursera"],
    ["https://school.mykajabi.com/products/1", "kajabi", "Kajabi"],
  ])("selects the pasted course's own session for %s", (url, id, name) => {
    expect(detectPlatformIdFromUrl(url)).toBe(id);
    expect(sessionPlatformId(url, "udemy", "hotmart")).toBe(id);
    expect(platformName(id)).toBe(name);
  });

  it("never selects a previous site's session for an unrecognized URL", () => {
    expect(sessionPlatformId("https://udemy.com.example.org/course/", "udemy", "hotmart")).toBe("");
    expect(sessionPlatformId("https://example.org/lesson", "", null)).toBe("");
    expect(sessionPlatformId("file://udemy.com/course", "", null)).toBe("");
    expect(sessionPlatformId("", "hotmart", null)).toBe("hotmart");
    expect(sessionPlatformId("", "hotmart", "udemy")).toBe("hotmart");
    expect(sessionPlatformId("", "", "skool")).toBe("skool");
    expect(sessionPlatformId("", "", null)).toBe("udemy");
  });

  it("identifies course platforms and library URLs", () => {
    expect(isKnownCoursePlatform("udemy")).toBe(true);
    expect(isKnownCoursePlatform("hotmart")).toBe(true);
    expect(isKnownCoursePlatform("bunkr")).toBe(false);
    expect(platformName("udemy")).toBe("Udemy");
    expect(platformLibraryUrl("udemy")).toBe("https://www.udemy.com/home/my-courses/learning/");
    expect(platformLibraryUrl("hotmart")).toBe("https://consumer.hotmart.com/");
  });

  it("detects lazy course libraries with origin-bearing course cards", () => {
    const lazyLibrary: GdTreeNode = {
      id: "root",
      title: "My Udemy Courses",
      kind: "folder",
      children: [
        {
          id: "c1",
          title: "Rust Systems",
          kind: "folder",
          thumbnail: "https://img.example/1.jpg",
          note: "42 lectures",
          origin: "https://www.udemy.com/course/rust-systems/",
        },
        {
          id: "c2",
          title: "Svelte 5 Deep Dive",
          kind: "folder",
          origin: "https://www.udemy.com/course/svelte-5/",
        },
      ],
    };
    expect(isLazyCourseCard(lazyLibrary.children![0])).toBe(true);
    expect(isCourseLibrary(lazyLibrary)).toBe(true);
    expect(libraryEntries(lazyLibrary)).toHaveLength(2);

    const singleCourseLibrary: GdTreeNode = {
      id: "root-single",
      title: "My Udemy Courses",
      kind: "folder",
      children: [lazyLibrary.children![0]],
    };
    expect(isCourseLibrary(singleCourseLibrary)).toBe(true);
  });

  it("shows a purchase that has no lessons with the reason", () => {
    const lesson: GdTreeNode = { id: "l", title: "L", kind: "video", source: { format: "hls" } };
    const open: GdTreeNode = {
      id: "a", title: "A", kind: "folder", children: [{ id: "m", title: "M", kind: "folder", children: [lesson] }],
    };
    const closed: GdTreeNode = {
      id: "b", title: "External Platform", kind: "folder", children: [], thumbnail: "https://img.example/b.jpg", note: "why",
    };
    const library: GdTreeNode = { id: "r", title: "Hotmart", kind: "folder", children: [open, closed] };
    expect(isClosedCourse(closed)).toBe(true);
    expect(isClosedCourse(open)).toBe(false);
    expect(isCourseLibrary(library)).toBe(true);
    expect(libraryEntries(library).map((c) => c.id)).toEqual(["a", "b"]);
    expect(isCourseLibrary({ ...library, children: [closed] })).toBe(true);
    const course: GdTreeNode = {
      id: "c", title: "C", kind: "folder", children: [
        { id: "m1", title: "M1", kind: "folder", children: [lesson] },
        { id: "m2", title: "M2", kind: "folder", children: [], note: "Locked" },
      ],
    };
    expect(isCourseLibrary(course)).toBe(false);
  });

  it("categorizes and summarizes curriculum nodes accurately", () => {
    const tree: GdTreeNode = {
      id: "course",
      title: "Course",
      kind: "folder",
      children: [
        { id: "v1", title: "Intro", kind: "video", source: { format: "lazy" } },
        { id: "v2", title: "Protected", kind: "video", drm: true, source: { format: "lazy" } },
        { id: "s1", title: "English", kind: "subtitle", source: { format: "direct" } },
        { id: "q1", title: "Quiz 1", kind: "text", note: "quiz", source: { format: "lazy" } },
        { id: "p1", title: "Practice", kind: "text", note: "practice", source: { format: "lazy" } },
        { id: "a1", title: "Slides.pdf", kind: "file", note: "attachment", source: { format: "lazy" } },
      ],
    };
    expect(nodeCategory(tree.children![0])).toBe("video");
    expect(nodeCategory(tree.children![2])).toBe("subtitle");
    expect(nodeCategory(tree.children![3])).toBe("quiz");
    expect(nodeCategory(tree.children![4])).toBe("quiz");
    expect(nodeCategory(tree.children![5])).toBe("attachment");
    expect(summarizeCurriculum(tree)).toEqual({
      videos: 1,
      subtitles: 1,
      attachments: 1,
      quizzes: 2,
      drm: 1,
      total: 5,
    });
  });

  it("keeps the protected lessons of what was chosen in the job, with their names", () => {
    const leaf = (id: string, drm = false): GdTreeNode => ({ id, title: id, kind: "video", drm, source: drm ? undefined : { format: "hls" } });
    const course: GdTreeNode = {
      id: "c", title: "C", kind: "folder", children: [
        { id: "m1", title: "M1", kind: "folder", children: [leaf("a"), leaf("b"), leaf("p1", true)] },
        { id: "m2", title: "M2", kind: "folder", children: [leaf("d"), leaf("p2", true)] },
      ],
    };
    expect(protectedAlongside(course, new Set(["a", "b", "d"]))).toEqual(["p1", "p2"]);
    expect(protectedAlongside(course, new Set(["d"]))).toEqual(["p2"]);
    expect(protectedAlongside(course, new Set(["a"]))).toEqual([]);
    expect(protectedAlongside({ ...course, children: [leaf("x", true)] }, new Set())).toEqual([]);
  });

  it("remembers how a course was started after the page is left", async () => {
    const { keepJobOrigins, keptJobOrigins } = await import("./job-origins");
    const tree: GdTreeNode = { id: "c", title: "C", kind: "folder" };
    keepJobOrigins(Object.fromEntries(Array.from({ length: 25 }, (_, i) => [i + 1, { tree, outDir: "/d", maxHeight: null }])));
    expect(Object.keys(keptJobOrigins())).toHaveLength(20);
    expect(keptJobOrigins()[25]?.outDir).toBe("/d");
    expect(keptJobOrigins()[1]).toBeUndefined();
  });
});
