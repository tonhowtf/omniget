import { describe, expect, it } from "vitest";
import { genres, selectTracksByIds } from "./library";
import type { Track } from "./types";

const track = (genre: string) => ({ genre }) as Track;

describe("genres", () => {
  it("gives every genre its own name, even when one track lists several", () => {
    const list = genres([track("Rock; Pop"), track("rock"), track("Pop/Jazz")]);
    const names = list.map((g) => g.name);
    expect(new Set(names).size).toBe(names.length);
    expect(names.sort()).toEqual(["Jazz", "Pop", "Rock"]);
  });

  it("counts a track once when it repeats a genre", () => {
    const list = genres([track("Rock, rock; ROCK")]);
    expect(list.length).toBe(1);
    expect(list[0].tracks.length).toBe(1);
  });

  it("counts a track under each of its genres", () => {
    const list = genres([track("Rock; Pop"), track("rock")]);
    expect(list.find((g) => g.name === "Rock")?.tracks.length).toBe(2);
    expect(list.find((g) => g.name === "Pop")?.tracks.length).toBe(1);
  });
});

describe("selectTracksByIds", () => {
  it("keeps library order and track duplicates while ignoring repeated and missing ids", () => {
    const first = { id: 2, title: "First" } as Track;
    const second = { id: 1, title: "Second" } as Track;
    const duplicateId = { id: 2, title: "Duplicate id" } as Track;
    const excluded = { id: 3, title: "Excluded" } as Track;

    expect(selectTracksByIds([first, second, duplicateId, excluded], [1, 99, 2, 2])).toEqual([first, second, duplicateId]);
  });

  it("returns no tracks for an empty selection", () => {
    const tracks = [{ id: 1, title: "One" } as Track];

    expect(selectTracksByIds(tracks, [])).toEqual([]);
  });

  it("keeps library order with the set path for larger selections", () => {
    const first = { id: 2, title: "First" } as Track;
    const second = { id: 1, title: "Second" } as Track;
    const ids = [1, 99, 2, 88, 77, 66, 55, 44, 33, 22, 2];

    expect(selectTracksByIds([first, second], ids)).toEqual([first, second]);
  });
});
