/**
 * Pause decorative animation when nobody is looking at it.
 *
 * A phone that keeps a mascot bobbing while the tab is hidden or while the
 * thread is flying past is burning frames for nothing. One attribute on <html>
 * turns every animation off through CSS (`animation-play-state: paused`).
 */
const PAUSE_ATTRIBUTE = "data-axo-pause";
const SCROLL_WINDOW_MS = 180;

export function installMotionBudget(): () => void {
  const root = document.documentElement;
  let scrollTimer: number | null = null;
  let hidden = document.visibilityState === "hidden";

  const apply = () => {
    const paused = hidden || scrollTimer !== null;
    if (paused) root.setAttribute(PAUSE_ATTRIBUTE, "true");
    else root.removeAttribute(PAUSE_ATTRIBUTE);
  };

  const onVisibility = () => {
    hidden = document.visibilityState === "hidden";
    apply();
  };

  // Scroll fires on the document, so capture the phase to see inner scrollers.
  const onScroll = () => {
    if (scrollTimer !== null) window.clearTimeout(scrollTimer);
    else {
      scrollTimer = window.setTimeout(() => {
        scrollTimer = null;
        apply();
      }, SCROLL_WINDOW_MS);
    }
    apply();
  };

  document.addEventListener("visibilitychange", onVisibility);
  document.addEventListener("scroll", onScroll, { capture: true, passive: true });
  apply();

  return () => {
    document.removeEventListener("visibilitychange", onVisibility);
    document.removeEventListener("scroll", onScroll, { capture: true });
    if (scrollTimer !== null) window.clearTimeout(scrollTimer);
    root.removeAttribute(PAUSE_ATTRIBUTE);
  };
}
