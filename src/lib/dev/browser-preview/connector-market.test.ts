import { describe, expect, it, vi } from "vitest";
import { collectDownloadable, countDrm, protectedAlongside, protectedLeaves, type GdTreeNode } from "$lib/global/platform-visuals";
import { marketFixtures, previewJobs } from "./connector-market";

vi.stubGlobal("location", { search: "" });

const call = (name: string, args: Record<string, unknown>) => marketFixtures[name](args) as any;

describe("protected lessons of the preview course", () => {
  const tree: GdTreeNode = call("gd_find", { url: "https://hotmart.com" }).tree;
  const course = (id: string) => tree.children!.find((c) => c.id === id)!;

  it("ends with two lessons left out, by name", () => {
    const chosen = collectDownloadable(course("course-2")).map((l) => l.id);
    expect(chosen).toHaveLength(3);
    const selected = [...chosen, ...protectedAlongside(course("course-2"), new Set(chosen))];
    call("gd_download", { tree, selected, outDir: "/preview" });
    const job = previewJobs.at(-1)!;
    expect(job).toMatchObject({ total: 5, done: 3, drm: 2 });
    expect(job.items.filter((i) => i.status === "drm").map((i) => i.title)).toEqual([
      "04. Protected live review",
      "05. Protected closing session",
    ]);
  });

  it("has nothing to start in a course where every lesson is protected", () => {
    expect(collectDownloadable(course("course-4"))).toEqual([]);
    expect(countDrm(course("course-4"))).toBe(2);
    expect(protectedAlongside(course("course-4"), new Set())).toEqual([]);
    expect(protectedLeaves(course("course-4"))).toHaveLength(2);
  });
});
