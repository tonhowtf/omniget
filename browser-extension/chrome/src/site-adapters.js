const BV_TABLE = "FcwAPNKTMug3GV5Lj7EJnHpWsx4tb8haYeviqBz6rkCy12mUSDQX9RdoZf";
const BV_XOR = 23442827791579n;
const BV_MASK = 2251799813685247n;
const BV_BASE = 58n;
const BV_MAX_AID = 1n << 51n;

export function avToBv(aid) {
  const num = BigInt(aid);
  if (num <= 0n || num >= BV_MAX_AID) return null;
  const bytes = ["B", "V", "1", "0", "0", "0", "0", "0", "0", "0", "0", "0"];
  let tmp = (BV_MAX_AID | num) ^ BV_XOR;
  let idx = 11;
  while (tmp > 0n && idx >= 3) {
    bytes[idx] = BV_TABLE[Number(tmp % BV_BASE)];
    tmp /= BV_BASE;
    idx -= 1;
  }
  [bytes[3], bytes[9]] = [bytes[9], bytes[3]];
  [bytes[4], bytes[7]] = [bytes[7], bytes[4]];
  return bytes.join("");
}

export function normalizeBilibiliUrl(rawUrl) {
  try {
    const u = new URL(rawUrl);
    const avMatch = u.pathname.match(/\/video\/av(\d+)/i);
    if (avMatch) {
      const bv = avToBv(avMatch[1]);
      if (bv) return `https://www.bilibili.com/video/${bv}`;
    }
    const bvMatch = u.pathname.match(/\/video\/(BV[0-9A-Za-z]+)/);
    if (bvMatch) return `https://www.bilibili.com/video/${bvMatch[1]}`;
  } catch {}
  return rawUrl;
}

export function detectSiteAdapter(urlStr) {
  let host = "";
  try {
    host = new URL(urlStr).hostname.toLowerCase();
  } catch {
    return null;
  }

  if (host === "youtu.be" || host === "youtube.com" || host.endsWith(".youtube.com")) {
    return {
      id: "youtube",
      label: "YouTube",
      supportsSubtitles: true,
      supportsImages: false,
      actionBarSelectors: [
        "ytd-watch-metadata #top-level-buttons-computed",
        "#actions ytd-menu-renderer #top-level-buttons-computed",
        "ytd-reel-video-renderer[is-active] #actions",
      ],
      resolveTargetUrl(anchor, pageUrl) {
        const reel = anchor?.closest?.("ytd-reel-video-renderer");
        if (reel) {
          const id = reel.getAttribute("video-id") || reel.querySelector("a[href*='/shorts/']")?.getAttribute("href");
          if (id && id.startsWith("/shorts/")) return `https://www.youtube.com${id}`;
          if (id && !id.includes("/")) return `https://www.youtube.com/shorts/${id}`;
        }
        return pageUrl;
      },
    };
  }

  if (host === "x.com" || host.endsWith(".x.com") || host === "twitter.com" || host.endsWith(".twitter.com")) {
    return {
      id: "x",
      label: "X",
      supportsSubtitles: false,
      supportsImages: true,
      actionBarSelectors: ['article[data-testid="tweet"] [role="group"]'],
      resolveTargetUrl(anchor, pageUrl) {
        const article = anchor?.closest?.('article[data-testid="tweet"]');
        const link = article?.querySelector('a[href*="/status/"]');
        if (link?.href) return link.href.split("?")[0];
        return pageUrl;
      },
      extractOriginalImages(anchor) {
        const article = anchor?.closest?.('article[data-testid="tweet"]');
        if (!article) return [];
        const imgs = Array.from(article.querySelectorAll('img[src*="pbs.twimg.com/media/"]'));
        return imgs
          .map((img) => {
            try {
              const u = new URL(img.src);
              u.searchParams.set("name", "orig");
              return u.toString();
            } catch {
              return img.src;
            }
          })
          .filter(Boolean);
      },
    };
  }

  if (host === "instagram.com" || host.endsWith(".instagram.com")) {
    return {
      id: "instagram",
      label: "Instagram",
      supportsSubtitles: false,
      supportsImages: true,
      actionBarSelectors: [
        "article section span button",
        "main section button[type='button']",
      ],
      resolveTargetUrl(anchor, pageUrl) {
        const article = anchor?.closest?.("article");
        const postLinks = article
          ? Array.from(article.querySelectorAll('a[href*="/p/"], a[href*="/reel/"], a[href*="/reels/"]'))
          : [];
        const ids = new Set();
        for (const a of postLinks) {
          const m = a.getAttribute("href")?.match(/\/(p|reel|reels)\/([A-Za-z0-9_-]+)\/?$/);
          if (m && m[2] !== "audio") ids.add(`https://www.instagram.com/${m[1]}/${m[2]}/`);
        }
        if (ids.size === 1) return Array.from(ids)[0];
        if (/\/(p|reel|reels)\/[A-Za-z0-9_-]+/.test(pageUrl) && !/\/audio\//.test(pageUrl)) {
          return pageUrl.split("?")[0];
        }
        return null;
      },
    };
  }

  if (host === "tiktok.com" || host.endsWith(".tiktok.com")) {
    return {
      id: "tiktok",
      label: "TikTok",
      supportsSubtitles: true,
      supportsImages: false,
      actionBarSelectors: [
        '[data-e2e="browse-video"] [class*="ActionItemContainer"]',
        'section[class*="ActionBarContainer"]',
      ],
      resolveTargetUrl(anchor, pageUrl) {
        const card = anchor?.closest?.('[data-e2e="recommend-list-item-container"], article');
        const link = card?.querySelector('a[href*="/video/"], a[href*="/photo/"]');
        if (link?.href) return link.href.split("?")[0];
        return pageUrl;
      },
    };
  }

  if (host === "bilibili.com" || host.endsWith(".bilibili.com") || host === "b23.tv") {
    return {
      id: "bilibili",
      label: "Bilibili",
      supportsSubtitles: true,
      supportsImages: false,
      actionBarSelectors: [
        ".video-toolbar-left",
        ".video-toolbar-left-main",
      ],
      resolveTargetUrl(_anchor, pageUrl) {
        return normalizeBilibiliUrl(pageUrl);
      },
    };
  }

  if (host === "facebook.com" || host.endsWith(".facebook.com") || host === "fb.watch") {
    return {
      id: "facebook",
      label: "Facebook",
      supportsSubtitles: false,
      supportsImages: false,
      actionBarSelectors: ['[role="article"] [aria-label*="Share"], [aria-label*="Compartilhar"]'],
      resolveTargetUrl(anchor, pageUrl) {
        const vid = anchor?.closest?.("[data-video-id]");
        const vidId = vid?.getAttribute?.("data-video-id");
        if (vidId) return `https://www.facebook.com/watch/?v=${vidId}`;
        const article = anchor?.closest?.('[role="article"]');
        const link = article?.querySelector('a[href*="/videos/"], a[href*="/reel/"], a[href*="/watch/"]');
        if (link?.href) return link.href.split("?")[0];
        return pageUrl;
      },
    };
  }

  if (host === "douyin.com" || host.endsWith(".douyin.com")) {
    return {
      id: "douyin",
      label: "Douyin",
      supportsSubtitles: false,
      supportsImages: false,
      actionBarSelectors: ['[data-e2e="video-player-digg"]', ".xgplayer-controls"],
      resolveTargetUrl(_anchor, pageUrl) {
        return pageUrl;
      },
    };
  }

  if (host === "xiaohongshu.com" || host.endsWith(".xiaohongshu.com") || host === "xhslink.com") {
    return {
      id: "xhs",
      label: "RedNote",
      supportsSubtitles: false,
      supportsImages: true,
      actionBarSelectors: [".engage-bar-style .interactions", ".note-scroller .interact-container"],
      resolveTargetUrl(_anchor, pageUrl) {
        return pageUrl;
      },
      extractOriginalImages() {
        return Array.from(document.querySelectorAll(".note-slider-img img, .swiper-slide img"))
          .map((img) => img.src)
          .filter((src) => src && /^https?:\/\//i.test(src));
      },
    };
  }

  return null;
}

export function isDangerousCrawlHref(href, linkText = "") {
  const combined = `${href} ${linkText}`.toLowerCase();
  return /(logout|signout|sign-out|log-out|unsubscribe|delete|remove|destroy|deactivate|revoke|action=logout|mode=logout)/i.test(
    combined
  );
}
