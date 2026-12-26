document.documentElement.setAttribute("data-shell", "mac");
document.documentElement.setAttribute(
  "data-platform",
  /mac/i.test((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "")
    ? "macos"
    : "other"
);
