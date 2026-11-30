import React from "react";
// UI typeface, bundled locally (SIL OFL 1.1) instead of loaded from Google Fonts.
import "@fontsource/space-grotesk/300.css";
import "@fontsource/space-grotesk/400.css";
import "@fontsource/space-grotesk/500.css";
import "@fontsource/space-grotesk/600.css";
import "@fontsource/space-grotesk/700.css";
import ReactDOM from "react-dom/client";
import "./styles/chrome.css";
import App from "./App";
import { PreferencesStandalone } from "./components/Preferences/PreferencesStandalone";
import { FloatTimerWindow } from "./windows/FloatTimer";
import { MixerWindow } from "./windows/MixerWindow";
import { installUiZoom } from "./lib/uiZoom";

// Synchronously read window label from Tauri internals — no function call,
// no async, no crash if the object isn't present (e.g. pure browser dev).
const tauriLabel: string | undefined =
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  (window as any).__TAURI_INTERNALS__?.metadata?.currentWindow?.label;

// UI zoom (Ctrl/Cmd + wheel, Ctrl/Cmd + +/-/0) for the windows that hold an
// interface. The float timer scales with its own window size instead.
if (tauriLabel && tauriLabel !== "float-timer") {
  installUiZoom(tauriLabel);
}

const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);
root.render(
  <React.StrictMode>
    {tauriLabel === "preferences" ? (
      <PreferencesStandalone />
    ) : tauriLabel === "float-timer" ? (
      <FloatTimerWindow />
    ) : tauriLabel === "mixer" ? (
      <MixerWindow />
    ) : (
      <App />
    )}
  </React.StrictMode>
);
