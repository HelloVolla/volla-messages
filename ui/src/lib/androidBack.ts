import { onBackButtonPress } from "@tauri-apps/api/app";
import type { PluginListener } from "@tauri-apps/api/core";
import { platform } from "@tauri-apps/plugin-os";

/**
 * Android's back gesture.
 *
 * A page that has somewhere to go back to (a back arrow, a scan to cancel)
 * takes the gesture over with `takeOverBack`. While no page has, the screen is
 * top level, and MainActivity sends the app to the background instead of
 * letting Tauri walk back through the web view's history, which never left the
 * app in Lite and only left it in Standalone by accident.
 */

/** Added to every web view by MainActivity (Android only). */
interface VollaBackBridge {
  setTopLevel(topLevel: boolean): void;
}

let takenOver = 0;

/** Tell MainActivity whether the current screen is top level. */
export function reportBackState() {
  const bridge = (window as unknown as { VollaBack?: VollaBackBridge }).VollaBack;
  try {
    bridge?.setTopLevel(takenOver === 0);
  } catch (e) {
    console.warn("[back] could not report the back state", e);
  }
}

/**
 * Run `handler` on Android's back gesture until the returned function is
 * called, e.g. from the page's onDestroy. Does nothing on other platforms.
 */
export function takeOverBack(handler: () => void): () => void {
  if (!isAndroid()) return () => {};

  let released = false;
  let listener: PluginListener | undefined;
  // Counted only once Tauri hands the gesture to `handler`. Until then the
  // screen still counts as top level, so a back gesture that early sends the
  // app to the background instead of falling through to Tauri's history walk.
  onBackButtonPress(() => handler())
    .then((l) => {
      if (released) {
        l.unregister().catch(() => {});
        return;
      }
      listener = l;
      takenOver += 1;
      reportBackState();
    })
    .catch((e) => console.warn("[back] could not take over the back gesture", e));

  return () => {
    if (released) return;
    released = true;
    if (listener) {
      takenOver -= 1;
      reportBackState();
      listener.unregister().catch(() => {});
    }
  };
}

function isAndroid(): boolean {
  try {
    return platform() === "android";
  } catch {
    return false;
  }
}
