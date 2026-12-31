<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import HaloGuide from "./HaloGuide.vue";
import type { HaloState } from "../utils/guardianHalo";
import { useAccountStore } from "../stores/accounts";
import type { ManagedAccount, UserSettings } from "../types/account";

const props = defineProps<{
  expanded: boolean;
  haloState: HaloState;
  settings: UserSettings;
  accounts: ManagedAccount[];
  saving: boolean;
  refreshing: boolean;
  refreshStatus?: string;
}>();
const emit = defineEmits<{
  update: [settings: UserSettings];
  refresh: [];
}>();

function update(patch: Partial<UserSettings>) {
  emit("update", { ...props.settings, ...patch });
}

const store = useAccountStore();
const tab = ref("通用");
const guideOpen = ref(false);
const guideButton = ref<HTMLButtonElement>();
watch(() => props.expanded, open => {
  if (!open) guideOpen.value = false;
});
async function closeGuide() {
  guideOpen.value = false;
  await nextTick();
  guideButton.value?.focus({ preventScroll: true });
}
const editing = ref("");
const draft = ref("");
const aliasError = ref("");
const renaming = ref(false);
const tabs = ["通用","账号","悬浮球","守护"];
const sliders = [
  { key:"orbSize", label:"收起时大小", min:48, max:72, step:2, unit:"px" },
  { key:"opacity", label:"收起时不透明度", min:40, max:100, step:5, unit:"%" },
  { key:"hoverMs", label:"悬停展开延迟", min:0, max:1500, step:20, unit:"ms" },
  { key:"collapseMs", label:"移出收起延迟", min:200, max:5000, step:100, unit:"ms" },
  { key:"lowQuota", label:"低额度提醒", min:0, max:50, step:5, unit:"%" },
] as const;
function move(index: number, by: number) {
  const ids = props.accounts.map(a => a.id);
  const target = index + by;
  if (target < 0 || target >= ids.length) return;
  [ids[target], ids[index]] = [ids[index], ids[target]];
  update({ accountOrder: ids, sortMode: "manual" });
}
async function rename() {
  if (renaming.value) return;
  renaming.value = true;
  try {
    await store.rename(editing.value, draft.value);
    editing.value = "";
  } catch (e) { aliasError.value = String(e); }
  finally { renaming.value = false; }
}
watch(() => props.settings.privacy, () => { editing.value = ""; draft.value = ""; });
const presets = [1, 2, 5, 15, 30];
const customOpen = ref(false);
const customMinutes = ref(props.settings.refreshIntervalMinutes ?? 10);
const storedCustom = computed(() => (
  props.settings.refreshIntervalMinutes !== null
  && !presets.includes(props.settings.refreshIntervalMinutes)
));
const refreshSelection = computed(() => {
  if (customOpen.value || storedCustom.value) return "custom";
  return props.settings.refreshIntervalMinutes === null
    ? "manual"
    : String(props.settings.refreshIntervalMinutes);
});
const refreshDescription = computed(() => {
  if (props.refreshStatus) return props.refreshStatus;
  if (props.settings.refreshIntervalMinutes === null) return "仅在启动或手动操作时更新账号用量";
  return `后台每 ${props.settings.refreshIntervalMinutes} 分钟串行更新所有账号用量`;
});

watch(() => props.settings.refreshIntervalMinutes, (minutes) => {
  if (minutes !== null) customMinutes.value = minutes;
});

function selectRefreshMode(event: Event) {
  const value = (event.target as HTMLSelectElement).value;
  if (value === "custom") {
    customMinutes.value = props.settings.refreshIntervalMinutes ?? 10;
    customOpen.value = true;
    return;
  }
  customOpen.value = false;
  update({ refreshIntervalMinutes: value === "manual" ? null : Number(value) });
}

function saveCustomInterval() {
  const normalized = Math.min(60, Math.max(1, Math.round(Number(customMinutes.value) || 5)));
  customMinutes.value = normalized;
  customOpen.value = false;
  update({ refreshIntervalMinutes: normalized });
}

function cancelCustomInterval() {
  customMinutes.value = props.settings.refreshIntervalMinutes ?? 10;
  customOpen.value = false;
}
</script>

<template>
  <section class="settings-view">
    <HaloGuide v-if="guideOpen" :initial-halo="haloState" :settings="settings" @back="closeGuide" />
    <template v-else>
    <nav class="tabs">
      <button v-for="item in tabs" :key="item" :aria-pressed="tab === item" @click="tab = item">{{ item }}</button>
    </nav>
    <div class="contents" :class="{ appearance: tab === '悬浮球' }" :key="tab">
    <template v-if="tab === '通用'">
    <div class="setting-row refresh-setting">
      <span><strong>自动刷新</strong><small>{{ refreshDescription }}</small></span>
      <div class="refresh-stack">
        <div class="refresh-controls">
          <select :value="refreshSelection" :disabled="saving" @change="selectRefreshMode">
            <option value="1">每 1 分钟</option>
            <option value="2">每 2 分钟</option>
            <option value="5">每 5 分钟（推荐）</option>
            <option value="15">每 15 分钟</option>
            <option value="30">每 30 分钟</option>
            <option value="manual">仅手动刷新</option>
            <option value="custom">自定义…</option>
          </select>
          <button class="refresh-now" :class="{ refreshing }" :disabled="saving || refreshing" title="立即刷新全部账号" aria-label="立即刷新全部账号" @click="emit('refresh')">
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M15.4 7.1A6 6 0 1 0 16 11M15.4 7.1V3.8M15.4 7.1h-3.3" /></svg>
          </button>
        </div>
        <div v-if="customOpen || storedCustom" class="custom-refresh">
          <input
            v-model.number="customMinutes"
            type="number"
            min="1"
            max="60"
            step="1"
            :disabled="saving"
            aria-label="自定义刷新分钟数"
            @keydown.enter.prevent="saveCustomInterval"
            @keydown.esc.prevent="cancelCustomInterval"
          />
          <span>分钟</span>
          <button :disabled="saving" title="保存自定义刷新间隔" @click="saveCustomInterval">✓</button>
          <button v-if="customOpen" :disabled="saving" title="取消" @click="cancelCustomInterval">×</button>
        </div>
      </div>
    </div>
    <label class="setting-row">
      <span><strong>开机启动</strong><small>登录 Windows 后自动显示悬浮球</small></span>
      <span class="toggle">
        <input
          type="checkbox"
          :checked="settings.launchAtLogin"
          :disabled="saving"
          aria-label="开机启动"
          @change="update({ launchAtLogin: ($event.target as HTMLInputElement).checked })"
        />
        <i />
      </span>
    </label>
    <label class="setting-row">
      <span><strong>记住悬浮球位置</strong><small>按显示器与缩放比例分别保存</small></span>
      <span class="toggle">
        <input
          type="checkbox"
          :checked="settings.rememberPosition"
          :disabled="saving"
          aria-label="记住悬浮球位置"
          @change="update({ rememberPosition: ($event.target as HTMLInputElement).checked })"
        />
        <i />
      </span>
    </label>
    </template>
    <template v-else-if="tab === '账号'">
      <label class="setting-row compact">
        <strong>隐私模式</strong><small>隐藏邮箱和备注</small>
        <span class="toggle"><input type="checkbox" :checked="settings.privacy" :disabled="saving"
          @change="update({privacy: !settings.privacy})"/><i/></span>
      </label>
      <label class="setting-row compact">
        <strong>账号排序</strong>
        <select :value="settings.sortMode" :disabled="saving" @change="update({sortMode: ($event.target as HTMLSelectElement).value as UserSettings['sortMode']})">
          <option value="manual">手动排序</option><option value="five">5 小时剩余优先</option><option value="week">周剩余优先</option>
        </select>
      </label>
      <small v-if="!accounts.length">添加账号后即可设置备注与顺序</small>
      <div v-for="(account,i) in accounts" :key="account.id" class="setting-row compact manage">
        <template v-if="editing === account.id && !settings.privacy">
          <input v-model="draft" maxlength="24" placeholder="留空恢复邮箱" aria-label="账号备注" @keydown.enter.prevent="rename" @keydown.esc.stop="editing = ''" />
          <button :disabled="renaming" @click="rename">保存</button><button @click="editing = ''">取消</button>
        </template>
        <template v-else>
          <strong :title="account.alias || account.email">{{ account.alias || account.email }}</strong>
          <small v-if="account.isActive">当前</small>
          <button v-if="!settings.privacy" @click="editing = account.id; draft = account.alias || ''; aliasError = ''">备注</button>
          <template v-if="settings.sortMode === 'manual'">
            <button :disabled="saving || !i" aria-label="上移" @click="move(i,-1)">↑</button>
            <button :disabled="saving || i === accounts.length-1" aria-label="下移" @click="move(i,1)">↓</button>
          </template>
        </template>
      </div>
      <small v-if="aliasError">{{ aliasError }}</small>
    </template>
    <template v-else-if="tab === '悬浮球'">
      <label class="setting-row compact">
        <strong>固定展开面板</strong><small>再点悬浮球或按 Esc 收起</small>
        <span class="toggle"><input type="checkbox" :checked="settings.pinPanel" :disabled="saving" @change="update({pinPanel: !settings.pinPanel})" /><i/></span>
      </label>
      <div class="setting-row compact effects">
        <div class="halo-control">
          <label for="guardian-halo"><strong>守护状态光环</strong></label>
          <button ref="guideButton" class="guide-button" aria-label="状态说明与动态预览"
            title="状态说明与动态预览" @click="guideOpen = true">
            <svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="8"/><path d="M10 9v5M10 6v.2"/></svg>
          </button>
          <span class="toggle" title="关闭光环后仍显示文字提示"><input id="guardian-halo" type="checkbox"
            :checked="settings.guardianHalo" :disabled="saving" @change="update({guardianHalo: !settings.guardianHalo})" /><i/></span>
        </div>
        <label title="光环、额度环与进程点同步呼吸。远程桌面下可选始终开启">
          <strong>呼吸动画</strong>
          <select aria-label="呼吸动画" :value="settings.orbBreathing" :disabled="saving"
            @change="update({ orbBreathing: ($event.target as HTMLSelectElement).value as UserSettings['orbBreathing'] })">
            <option value="system">跟随系统</option>
            <option value="on">始终开启</option>
            <option value="off">关闭</option>
          </select>
        </label>
      </div>
      <label v-for="s in sliders" :key="s.key" class="setting-row compact slider">
        <strong>{{ s.label }}</strong>
        <input type="range" :value="settings[s.key]" :min="s.min" :max="s.max" :step="s.step" :disabled="saving"
          @change="update({[s.key]: Number(($event.target as HTMLInputElement).value)})" />
        <small>{{ s.key === 'lowQuota' && !settings.lowQuota ? '关闭' : settings[s.key] + ' ' + s.unit }}</small>
      </label>
    </template>
    <template v-else>
      <label class="setting-row compact">
        <strong>暂停全部守护</strong><small>保留各会话开关</small>
        <span class="toggle"><input type="checkbox" :checked="settings.guardianPaused" :disabled="saving" @change="update({guardianPaused: !settings.guardianPaused})" /><i/></span>
      </label>
      <label class="prompt">
        <strong>自动续跑指令</strong>
        <textarea maxlength="500" :value="settings.continuation" :disabled="saving" placeholder="留空使用默认指令，检查进度并继续未完成的任务。" @change="update({ continuation: ($event.target as HTMLTextAreaElement).value })" />
        <small>移开焦点自动保存，最多 500 字。请勿填写密码或令牌。</small>
      </label>
    </template>
    </div>
    </template>
  </section>
</template>

<style scoped>
.tabs { display: flex; gap: 4px; margin: 8px 0 4px; padding: 3px; background: #101926; border-radius: 10px; }
.tabs button, .manage button { cursor: pointer; border: 0; border-radius: 7px; padding: 6px 9px; color: #acbdd4; background: transparent; font-size: 12px; }
.tabs button { flex: 1; }
.tabs button[aria-pressed=true] { color: #7edeff; background: #26394d; }
.manage button { background: #213246; color: #76ddff; }
.manage button:disabled { opacity: .35; cursor: default; }
.contents { overflow: auto; min-height: 0; flex: 1; scrollbar-width: thin; scrollbar-color: #46566c transparent; padding: 0 5px 5px; }
.setting-row.compact { min-height: 43px; gap: 7px; }
.appearance .setting-row.compact { min-height: 32px; }
.effects > label, .effects .halo-control { display: flex; align-items: center; justify-content: space-between; width: 46%; cursor: pointer; }
.halo-control label { cursor: pointer; }
.halo-control .toggle { margin-left: auto; }
.guide-button { display: grid; place-items: center; width: 28px; height: 28px; padding: 0; border: 0; border-radius: 7px; background: none; color: #83cfe9; cursor: pointer; }
.guide-button svg { width: 17px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; }
.guide-button:hover, .guide-button:focus-visible { background: #26394d; color: #a2eaff; }
.effects::before { content: ""; order: 1; height: 16px; border-left: 1px solid #405169; }
.effects label:last-child { order: 2; }
.effects select { width: 88px; padding: 3px 5px; border-radius: 6px; font-size: 12px; cursor: pointer; }
.manage strong, .manage input { min-width: 0; flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.manage input,.prompt textarea { user-select: text; background: #14202e; color:#eef4fc; border:1px solid #43536a; border-radius: 8px; padding: 6px 8px; font: inherit; font-size: 12px; }
.slider strong { flex: 1; }
.slider small { min-width: 56px; text-align: right; font-variant-numeric: tabular-nums; }
.slider input { accent-color: #269dff; max-width: 38%; }
.prompt { display: grid; gap: 8px; padding: 12px 0; }
.prompt textarea { height: 84px; resize: none; }
.prompt small { max-width: none; }
.settings-view { display: flex; flex-direction: column; flex: 1; min-height: 0; overflow: hidden; padding: 0 20px; border-top: 1px solid rgba(145, 161, 183, .24); }
.setting-row { min-height: 56px; display: flex; align-items: center; justify-content: space-between; gap: 14px; border-bottom: 1px solid rgba(145, 161, 183, .15); }
.setting-row.refresh-setting { min-height: 72px; }
.setting-row > span { min-width: 0; display: grid; gap: 3px; }
strong { color: #eef4fc; font-size: 13px; font-weight: 650; }
small { max-width: 198px; color: #8997aa; font-size: 10px; line-height: 1.35; }
.refresh-stack { flex: 0 0 auto; display: grid; justify-items: end; gap: 5px; }
.refresh-controls { flex: 0 0 auto; display: flex; align-items: center; gap: 7px; }
select { width: 132px; color: #e6edf7; background: #1d2837; border: 1px solid #43536a; border-radius: 8px; padding: 7px 9px; outline: none; }
.custom-refresh { height: 24px; display: flex; align-items: center; gap: 4px; color: #93a2b6; font-size: 10px; }
.custom-refresh input { width: 52px; height: 24px; padding: 2px 5px; border: 1px solid #43536a; border-radius: 6px; outline: none; color: #edf4fc; background: #182332; font-variant-numeric: tabular-nums; }
.custom-refresh input:focus { border-color: #36bce8; box-shadow: 0 0 0 2px rgba(54, 188, 232, .12); }
.custom-refresh button { width: 24px; height: 24px; padding: 0; border: 1px solid #43536a; border-radius: 6px; color: #69dcbd; background: #1d2837; cursor: pointer; }
.custom-refresh button:last-child { color: #aeb9c8; }
.toggle { position: relative; flex: 0 0 34px; width: 34px; height: 19px; }
.toggle input { position: absolute; inset: 0; z-index: 2; margin: 0; opacity: 0; cursor: pointer; }
.toggle i { position: absolute; inset: 0; border: 1px solid #536279; border-radius: 999px; background: #263244; transition: background .16s ease, border-color .16s ease; }
.toggle i::after { content: ""; position: absolute; top: 2px; left: 2px; width: 13px; height: 13px; border-radius: 50%; background: #aeb9c8; transition: transform .16s ease, background .16s ease; }
.toggle input:checked + i { border-color: #269dff; background: #087ef5; }
.toggle input:checked + i::after { transform: translateX(15px); background: white; }
.toggle input:focus-visible + i { outline: 2px solid rgba(77, 215, 255, .7); outline-offset: 2px; }
.refresh-now { width: 32px; height: 32px; padding: 6px; border: 1px solid #43536a; border-radius: 8px; color: #72dcff; background: #1d2837; cursor: pointer; }
.refresh-now svg { width: 100%; height: 100%; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
.refresh-now:hover { border-color: #288fd0; background: #223348; }
.refresh-now.refreshing svg { animation: spin .8s linear infinite; }
.refresh-now:disabled, select:disabled, .custom-refresh :disabled, .toggle:has(input:disabled) { opacity: .55; cursor: default; }
@keyframes spin { to { transform: rotate(360deg); } }
</style>
