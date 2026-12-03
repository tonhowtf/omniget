// 网站名字和图标：照桌面端 `apps/desktop/src/lib/detect.ts`（`siteLabel`）和 `parts/index.tsx`（站点图标）。
import SwiftUI

enum Site {
  /// Known sites. Logic compares these, never the displayed name.
  private enum Known {
    case youtube, bilibili, x, douyin, tiktok, instagram, vimeo

    /// Display name; only the Chinese-named sites go through the catalog
    var name: String {
      switch self {
      case .youtube: "YouTube"
      case .bilibili: String(localized: "哔哩哔哩")
      case .x: "X"
      case .douyin: String(localized: "抖音")
      case .tiktok: "TikTok"
      case .instagram: "Instagram"
      case .vimeo: "Vimeo"
      }
    }
  }

  /// plat → site
  private static let plats: [String: Known] = [
    "youtube": .youtube, "bilibili": .bilibili, "x": .x, "twitter": .x, "douyin": .douyin, "tiktok": .tiktok,
    "instagram": .instagram,
  ]

  /// Site by plat first, then by host name
  private static func known(plat: String?, url: String) -> Known? {
    if let plat, let k = plats[plat] { return k }
    let h = host(url)
    if h.contains("youtube") || h == "youtu.be" { return .youtube }
    if h.contains("bilibili") || h == "b23.tv" { return .bilibili }
    if h == "x.com" || h.hasSuffix(".x.com") || h.contains("twitter") { return .x }
    if h.contains("douyin") { return .douyin }
    if h.contains("tiktok") { return .tiktok }
    if h.contains("instagram") { return .instagram }
    if h.contains("vimeo") { return .vimeo }
    return nil
  }

  /// 网站名字：后端给的名字优先，再按 plat、主机名认；都认不出就用主机名
  static func label(plat: String?, url: String, named: String? = nil) -> String {
    if let named, !named.isEmpty { return display(named) }
    return known(plat: plat, url: url)?.name ?? host(url)
  }

  /// A site name that came from the backend or the library: the Chinese names are shown in the UI language
  static func display(_ name: String) -> String {
    switch name {
    case "哔哩哔哩": Known.bilibili.name
    case "抖音": Known.douyin.name
    default: name
    }
  }

  /// 站点图标的资源名（Simple Icons，CC0）；认不出的网站用地球图标
  static func iconAsset(plat: String?, url: String) -> String? {
    let key = (plat ?? "") + " " + host(url)
    if key.contains("youtube") || key.contains("youtu.be") { return "site-youtube" }
    if key.contains("bilibili") || key.contains("b23.tv") { return "site-bilibili" }
    if key.contains("douyin") || key.contains("tiktok") { return "site-tiktok" }
    if key.hasPrefix("x ") || key.hasSuffix(" x.com") || key.contains(".x.com") || key.contains("twitter") { return "site-x" }
    if key.contains("instagram") { return "site-instagram" }
    return nil
  }

  /// 只能交给电脑下的网站（上架版 iOS，计划 2）
  static func computerOnly(_ siteName: String) -> Bool {
    // Both spellings: the name may be the Chinese original or the localized display name
    ["YouTube", "哔哩哔哩", "Bilibili", "抖音", "Douyin", "TikTok", "Instagram", "X"].contains(siteName)
  }

  /// Same rule, decided from the link itself (independent of the displayed name)
  static func computerOnly(plat: String?, url: String) -> Bool {
    switch known(plat: plat, url: url) {
    case .youtube, .bilibili, .douyin, .tiktok, .instagram, .x: true
    case .vimeo, nil: false
    }
  }

  /// 读取时流光的颜色（BRIEF 2.6）：先用网站的颜色，认不出的用强调色蓝
  static func tint(url: String) -> Color {
    switch known(plat: nil, url: url) {
    case .youtube: Color(hex: 0xFF0033)
    case .bilibili: Color(hex: 0xFB7299)
    case .x: Color(hex: 0x6B6B6B)
    case .douyin, .tiktok: Color(hex: 0x25F4EE)
    case .instagram: Color(hex: 0xE1306C)
    case .vimeo, nil: Palette.accent
    }
  }

  /// 网址的主机名，去掉 www.
  static func host(_ u: String) -> String {
    let full = u.contains("://") ? u : "https://" + u
    let h = URLComponents(string: full)?.host ?? u.split(separator: "/").first.map(String.init) ?? u
    return h.hasPrefix("www.") ? String(h.dropFirst(4)) : h
  }
}
