// Distribution channel, fixed at build time.
//
//   direct — signed download from the website (macOS notarized .dmg, Windows
//            installer, Linux packages). Cued updates itself.
//   store  — Microsoft Store (MSIX). The Store delivers updates; an app there
//            must not update itself, so the updater is compiled out.
//
// Set with VITE_CUED_CHANNEL=store (frontend) together with the Rust `store`
// feature — scripts/windows/build-msix.ps1 does both.

export type DistributionChannel = "direct" | "store";

export const DISTRIBUTION_CHANNEL: DistributionChannel =
  import.meta.env.VITE_CUED_CHANNEL === "store" ? "store" : "direct";

/** Whether this build may check for and install its own updates. */
export const SELF_UPDATE = DISTRIBUTION_CHANNEL === "direct";
