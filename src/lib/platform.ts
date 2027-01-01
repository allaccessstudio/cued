// What the OS calls things, for menu labels.

const platform = typeof navigator !== "undefined" ? navigator.platform : "";

/** "Show this file in the file manager", in the OS's own words. */
export const REVEAL_LABEL = /mac/i.test(platform)
  ? "Reveal in Finder"
  : /win/i.test(platform)
    ? "Show in File Explorer"
    : "Show in File Manager";
