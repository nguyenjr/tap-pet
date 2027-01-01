import { describe, expect, it } from "vitest";
import { computeThumbnailSourceRect } from "./thumbnail";

describe("computeThumbnailSourceRect", () => {
  it("computes standard 192x208 cells for v1 and v2 sheets", () => {
    expect(computeThumbnailSourceRect(1536, 1872, 1)).toEqual({
      sx: 0,
      sy: 0,
      sw: 192,
      sh: 208,
    });
    expect(computeThumbnailSourceRect(1536, 2288, 2)).toEqual({
      sx: 0,
      sy: 0,
      sw: 192,
      sh: 208,
    });
  });

  it("adapts to custom non-default cell dimensions", () => {
    expect(computeThumbnailSourceRect(512, 576, 1)).toEqual({
      sx: 0,
      sy: 0,
      sw: 64,
      sh: 64,
    });
    expect(computeThumbnailSourceRect(1024, 1408, 2)).toEqual({
      sx: 0,
      sy: 0,
      sw: 128,
      sh: 128,
    });
  });
});
