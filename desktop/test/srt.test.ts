import { describe, expect, it } from "vitest";
import { activeCueAt, formatSrtTime, makeCue, parseSrt, parseSrtTime, serializeSrt, splitCue } from "@shared/srt";

describe("SRT utilities", () => {
  it("formats and parses SubRip timestamps", () => {
    expect(formatSrtTime(0)).toBe("00:00:00,000");
    expect(formatSrtTime(3_723_456)).toBe("01:02:03,456");
    expect(parseSrtTime("01:02:03,456")).toBe(3_723_456);
    expect(parseSrtTime("00:00:01.5")).toBe(1500);
    expect(parseSrtTime("invalid")).toBeNull();
  });

  it("parses, sorts and serializes cues", () => {
    const raw = "\uFEFF2\r\n00:00:03,000 --> 00:00:04,500\r\nDeuxième\r\nligne\r\n\r\n1\r\n00:00:00,500 --> 00:00:02,000\r\nPremier\r\n";
    const cues = parseSrt(raw);
    expect(cues).toHaveLength(2);
    expect(cues[0].text).toBe("Premier");
    expect(cues[1].text).toBe("Deuxième\nligne");
    const out = serializeSrt(cues);
    expect(out).toContain("1\n00:00:00,500 --> 00:00:02,000\nPremier");
    expect(out).toContain("2\n00:00:03,000 --> 00:00:04,500\nDeuxième\nligne");
    expect(parseSrt(out)).toHaveLength(2);
  });

  it("finds active cues, adds cues and splits text", () => {
    const cues = parseSrt("1\n00:00:00,000 --> 00:00:04,000\nBonjour le monde entier\n");
    expect(activeCueAt(cues, 1500)?.text).toBe("Bonjour le monde entier");
    const split = splitCue(cues[0], 2000);
    expect(split).not.toBeNull();
    expect(split![0].endMs).toBe(2000);
    expect(split![1].startMs).toBe(2000);
    expect(split![0].text + " " + split![1].text).toBe("Bonjour le monde entier");
    const added = makeCue(cues, 5000);
    expect(added.startMs).toBe(5000);
    expect(added.endMs).toBe(7000);
  });
});
