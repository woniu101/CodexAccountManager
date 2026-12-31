<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import QuotaRing from "./QuotaRing.vue";
import { haloStyles, processColors, useOrbBreathing, type HaloState } from "../utils/guardianHalo";
import type { ProcessState, UserSettings } from "../types/account";

const props = defineProps<{ initialHalo: HaloState; settings: UserSettings }>();
const emit = defineEmits<{ back: [] }>();

interface Example {
  label: string;
  colorName: string;
  detail: string;
  halo?: HaloState;
  process?: ProcessState;
  ring?: "five" | "weekly";
  five?: number;
  weekly?: number;
}

const threshold = props.settings.lowQuota;
const groups: { name: string; examples: Example[] }[] = [
  { name: "守护光环", examples: [
    { halo: "guarding", label: "正常守护", colorName: "绿色", detail: "守护已开启。本轮完成后，管理器仍会关注这个会话。" },
    { halo: "low", label: "低额度提醒", colorName: "黄色", five: Math.min(8, threshold || 8),
      detail: threshold ? `5 小时或本周剩余额度不超过 ${threshold}%。可在悬浮球设置中调整。` : "低额度提醒已关闭。将提醒阈值调高至 0% 以上即可启用。" },
    { halo: "waiting", label: "等待额度恢复", colorName: "橙色", five: 0, detail: "任务因限额暂停。管理器会定期复查额度。" },
    { halo: "resuming", label: "正在自动续跑", colorName: "蓝色", detail: "正在复核切号后的任务、发送续跑指令或确认投递。" },
    { halo: "attention", label: "需要人工处理", colorName: "红色", detail: "会话、账号或投递状态需要检查。请打开「任务守护」查看详情。" },
    { halo: "idle", label: "无光环", colorName: "默认", detail: "没有守护任务或已全部暂停，且没有低额度提醒。关闭光环时也保持此外观。" },
  ] },
  { name: "进程点", examples: [
    { process: "running", label: "正在运行", colorName: "绿色", detail: "Codex Desktop 正在运行，任务进度请在会话中查看。" },
    { process: "stopped", label: "未运行", colorName: "灰色", detail: "未检测到 Codex Desktop。需要自动续跑时，请先启动桌面程序。" },
    { process: "switching", label: "切换账号", colorName: "黄色", detail: "管理器正在切换账号并验证登录状态，请等待切换完成。" },
    { process: "error", label: "状态异常", colorName: "红色", detail: "账号或程序操作遇到异常，请查看账号面板中的提示。" },
  ] },
  { name: "额度环", examples: [
    { ring: "five", label: "5 小时额度", colorName: "青色", five: 32, detail: "外圈表示 5 小时剩余额度。示例中剩余 32%，弧线约占一圈的三分之一。" },
    { ring: "weekly", label: "本周额度", colorName: "紫色", weekly: 25, detail: "内圈表示本周剩余额度。示例中剩余 25%，弧线占四分之一圈。" },
  ] },
];

function swatch(item: Example) {
  if (item.halo) return haloStyles[item.halo].color;
  if (item.process) return processColors[item.process];
  return item.ring === "five" ? "#4dd7ff" : "#9a7bff";
}

const groupIndex = ref(0);
const group = computed(() => groups[groupIndex.value]);
// Take a snapshot on entry so background updates cannot change the user's selection.
const selected = ref(groups[0].examples.find(item => item.halo === props.initialHalo) ?? groups[0].examples[0]);
function changeGroup(index: number) {
  if (groupIndex.value === index) return;
  groupIndex.value = index;
  selected.value = group.value.examples[0];
}

const halo = computed(() => selected.value.halo ?? "idle");
const seconds = computed(() => haloStyles[halo.value].seconds);
const preview = ref<HTMLElement>();
const back = ref<HTMLButtonElement>();
const paused = ref(props.settings.orbBreathing === "off" ||
  (props.settings.orbBreathing === "system" && window.matchMedia("(prefers-reduced-motion: reduce)").matches));
useOrbBreathing(preview, () => seconds.value, () => "on", () => paused.value);
onMounted(() => back.value?.focus({ preventScroll: true }));
</script>

<template>
  <section class="halo-guide" aria-label="状态说明" @keydown.esc.stop.prevent="emit('back')">
    <header>
      <button class="back" ref="back" @click="emit('back')" title="返回悬浮球设置 (Esc)">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m10 3-5 5 5 5" /></svg>返回
      </button>
      <strong>状态说明</strong>
      <button class="play" @click="paused = !paused">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path :d="paused ? 'M4 2l10 6-10 6z' : 'M3 3h3v10H3zM10 3h3v10h-3z'" /></svg>
        {{ paused ? "播放预览" : "暂停预览" }}
      </button>
    </header>
    <nav class="categories" aria-label="悬浮球区域">
      <button v-for="(item,i) in groups" :key="item.name" :aria-pressed="groupIndex === i" @click="changeGroup(i)">{{ item.name }}</button>
    </nav>
    <div class="example">
      <div ref="preview" class="preview" aria-label="示例悬浮球">
        <QuotaRing
          :halo="halo"
          :process-state="selected.process ?? 'running'"
          :five-hour="{remainingPercent: selected.five ?? 65}"
          :weekly="{remainingPercent: selected.weekly ?? 78}"
          interaction-hint="仅供预览"
        />
      </div>
      <div class="copy" aria-live="polite">
        <div><strong>{{ selected.colorName }} · {{ selected.label }}</strong><small>{{ seconds }} 秒 / 周期</small></div>
        <p>{{ selected.detail }}</p>
      </div>
    </div>
    <div class="choices" :key="group.name">
      <button v-for="item in group.examples" :key="item.label" :aria-pressed="item.label === selected.label"
        :aria-label="`${item.colorName} · ${item.label}`" @click="selected = item">
        <i :class="{ hollow: item.halo === 'idle' }" :style="{ background: swatch(item) }" />
        {{ item.label }}
        <svg v-if="item.label === selected.label" viewBox="0 0 16 16" aria-hidden="true"><path d="m3 8 3 3 7-7" /></svg>
      </button>
    </div>
    <p class="hint" v-if="groupIndex === 1">右下角的小圆点显示进程或账号状态，独立于最外层光环。</p>
    <p class="hint" v-if="groupIndex === 2">弧线越长，剩余额度越多。额度耗尽时只保留底色。</p>
  </section>
</template>

<style scoped>
.halo-guide { min-height: 0; overflow-y: auto; scrollbar-width: thin; scrollbar-color: #46566c transparent; padding: 5px 2px 8px; }
button { cursor: pointer; background: none; border: 0; border-radius: 8px; padding: 0 8px; font-size: 12px; color: #bdcee2; }
button:hover { background: #26394d; color: #fff; }
button:focus-visible { outline: 2px solid #4dd7ff; outline-offset: -2px; }
header { height: 34px; display: grid; grid-template-columns: 1fr auto 1fr; align-items: center; }
strong { color: #eff6ff; font-size: 13px; font-weight: 650; }
header button { display: flex; align-items: center; gap: 4px; height: 27px; color: #82ddff; }
.back { justify-self: start; padding-left: 2px; }
.play { justify-self: end; background: #213449; }
button svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.play svg { width: 11px; fill: currentColor; stroke: none; }
.categories { display: flex; gap: 4px; padding: 3px; border-radius: 10px; margin: 4px 0 2px; background: #101926; }
.categories button { height: 27px; flex: 1; }
.categories button[aria-pressed=true] { background: #26394d; color: #7edeff; }
.example { display: flex; gap: 10px; align-items: center; min-height: 92px; }
.preview { --orb-light: .8; display: grid; place-items: center; flex: 0 0 88px; height: 88px; }
.copy { flex: 1; padding-right: 4px; }
.copy > div { display: flex; align-items: center; justify-content: space-between; }
small { font-size: 11px; color: #96abc4; white-space: nowrap; }
p { margin: 5px 0 0; color: #afc0d5; font-size: 12px; line-height: 1.55; text-wrap: pretty; }
.choices { display: grid; grid-template-columns: 1fr 1fr; gap: 5px 8px; }
.choices button { height: 29px; padding: 0 11px; display: flex; align-items: center; gap: 9px; border: 1px solid #344256; background: #1b2737; }
.choices button:hover { border-color: #62809e; }
.choices button[aria-pressed=true] { background: #21384b; color: #e4f7ff; border-color: #4497bc; }
.choices svg { margin-left: auto; color: #70dcff; }
i { width: 8px; height: 8px; border-radius: 50%; }
.hollow { border: 1px solid #93a7c0; }
.hint { margin: 10px 0 0 3px; color: #9cadc4; font-size: 11px; }
</style>
