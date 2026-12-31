import { onBeforeUnmount, onMounted, watch, type Ref } from "vue";

import type { ProcessState, UserSettings } from "../types/account";

export interface GuardianSignal {
  watched: number;
  waiting: number;
  resuming: number;
  attention: number;
  unavailable: boolean;
}

// Production and the in-panel preview share the same palette, opacity range and period.
export const haloStyles = {
  idle:      { color: "transparent", base: 0,    amplitude: 0,   seconds: 4 },
  guarding:  { color: "#45E69C", base: .40, amplitude: .36, seconds: 4 },
  low:       { color: "#FFD166", base: .51, amplitude: .40, seconds: 4 },
  waiting:   { color: "#FF984F", base: .61, amplitude: .39, seconds: 4 },
  resuming:  { color: "#6385FF", base: .50, amplitude: .50, seconds: 2 },
  attention: { color: "#FF6078", base: .65, amplitude: .35, seconds: 3 },
} as const;
export type HaloState = keyof typeof haloStyles;

export const processColors: Record<ProcessState, string> = {
  running: "#22d99a", stopped: "#727d8c", switching: "#f4bf4f", error: "#ff626d",
};

export function guardianIndicator(s: GuardianSignal, paused: boolean, lowQuotaLabel: string) {
  const count = s.watched;
  const prefix = count ? `守护 ${count} 个任务 · ` : "";
  function show(state: HaloState, label: string) {
    const { color, seconds } = haloStyles[state];
    return { state, label, color, seconds };
  }
  if (!paused) {
    if (s.unavailable) return show("attention", "无法读取守护状态，请检查任务守护");
    if (s.attention) return show("attention", prefix + `${s.attention} 个需要检查`);
    if (s.resuming) return show("resuming", prefix + `${s.resuming} 个正在自动续跑`);
    if (s.waiting) return show("waiting", prefix + `${s.waiting} 个等待额度恢复`);
  }
  const pausedLabel = paused && count ? `已暂停 ${count} 个任务的守护` : "";
  if (lowQuotaLabel) return show("low", (pausedLabel ? pausedLabel + " · " : prefix) + lowQuotaLabel);
  if (paused || !count) return show("idle", pausedLabel);
  return show("guarding", `正在守护 ${count} 个任务`);
}

// A single inherited, interpolated value drives every layer, including the switching
// account. Changing playback rate keeps the phase continuous across status changes.
export function useOrbBreathing(
  stage: Ref<HTMLElement | undefined>,
  seconds: () => number,
  mode: () => UserSettings["orbBreathing"],
  paused: () => boolean = () => false,
) {
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
  let animation: Animation | undefined;
  function sync() {
    if (!stage.value || mode() === "off" || (mode() !== "on" && reduced.matches)) {
      animation?.cancel();
      animation = undefined;
      return;
    }
    const firstFrame = !animation;
    animation ??= stage.value.animate(
      [{ "--orb-light": "0" }, { "--orb-light": "1" }],
      { duration: 2000, direction: "alternate", iterations: Infinity, easing: "cubic-bezier(.45, 0, .55, 1)" },
    );
    animation.updatePlaybackRate(4 / seconds());
    if (paused()) {
      if (firstFrame) animation.currentTime = 1400;
      animation.pause();
    } else if (animation.playState === "paused") {
      animation.play();
    }
  }
  watch([stage, seconds, mode, paused], sync);
  onMounted(() => reduced.addEventListener("change", sync));
  onBeforeUnmount(() => {
    reduced.removeEventListener("change", sync);
    animation?.cancel();
  });
}
