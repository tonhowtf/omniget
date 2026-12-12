import { describe, expect, it } from "vitest";
import { markupText } from "./text-markup";
import { parseVtt as videoCues } from "./video/format";
import { parseVtt as tubeCues } from "./tube/dash";
import { parseSubtitles } from "./studio/subtitles";

describe("caption and description text", () => {
  it("decodes entities just once across all subtitle readers", () => {
    const source = "00:00:01.000 --> 00:00:03.000\n<c.blue>one</c> &amp; &amp;lt; &lt;two&gt;";
    for (const cues of [videoCues(source), tubeCues(source), parseSubtitles(source)]) {
      expect(cues[0].text).toBe("one & &lt; <two>");
    }
  });

  it("preserves comparisons, line breaks and quoted text", () => {
    expect(markupText('2 < 3<br />4 > 1 &quot;ok&quot; &#039;yes&#39;')).toBe('2 < 3\n4 > 1 "ok" \'yes\'');
    expect(markupText('<v Speaker><00:00:01.200>First&nbsp;cue</v>')).toBe("First cue");
  });

  it("omits non-visible content and never decodes newly joined entities", () => {
    expect(markupText("A<!-- note --><STYLE>p{}</STYLE>B<script>unused</script>C")).toBe("ABC");
    expect(markupText("&am<i></i>p;")).toBe("&amp;");
  });
});
