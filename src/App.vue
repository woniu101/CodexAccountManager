<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { PhysicalPosition } from "@tauri-apps/api/dpi";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { guardianIndicator, useOrbBreathing, type GuardianSignal } from "./utils/guardianHalo";
import LoginView from "./components/LoginView.vue";
import { displayAccount, orderedAccounts } from "./utils/display";
import AccountPanel from "./components/AccountPanel.vue";
import HoverSummary from "./components/HoverSummary.vue";
import QuotaRing from "./components/QuotaRing.vue";
import { useAccountStore } from "./stores/accounts";
import type { ManagedAccount, ProcessState, UserSettings, WindowPlacement } from "./types/account";

type WindowMode = "idle" | "hover" | "expanded";

const store = useAccountStore();
const mode = ref<WindowMode>("idle");
const placement = ref<WindowPlacement>({ horizontal: "right", vertical: "up" });
const surfaceAppearing = ref(false);
const surfaceCollapsing = ref(false);
const surfaceStaged = ref(false);
const panelRevealing = ref(false);
const switchStage = ref<string>();
const loginOpen = ref(false);
const loginTarget = ref<ManagedAccount>();
const settingsOpen = ref(false);
const guardianOpen = ref(false);
const savingSettings = ref(false);
const settingsSaved = ref(false);
const orbSaved = ref(false);
const refreshStatus = ref<string>();
const pendingSwitch = ref<ManagedAccount>();
const pendingDelete = ref<ManagedAccount>();
const settings = ref<UserSettings>({
  refreshIntervalMinutes: 5,
  launchAtLogin: false,
  rememberPosition: true,
  browser:"edge",privateLogin:true,privacy:false,sortMode:"manual",accountOrder:[],
  hoverMs:180,collapseMs:800,pinPanel:false,orbSize:72,opacity:100,lowQuota:10,
  guardianHalo:true,orbBreathing:"system",guardianPaused:false,continuation:"",
});
let hoverTimer: number | undefined;
let surfaceTimer: number | undefined;
let feedbackTimer: number | undefined;
let modeTransition = 0;
let pointerRevision = 0;
let outsideSince: number | undefined;
let cursorCheckPending = false;
let appliedExpandedHeight = 0;
let refreshTimer: number | undefined;
let resetCheckTimer: number | undefined;
let autoRefreshFailures = 0;
let autoRefreshInFlight = false;
const refreshBackoffMinutes = [2, 5, 10, 30];
const unlisteners: UnlistenFn[] = [];
let dragStart: {
  pointerId: number;
  screenX: number;
  screenY: number;
  windowX: number;
  windowY: number;
  target: HTMLElement;
  moved: boolean;
} | undefined;
let pendingDragPosition: PhysicalPosition | undefined;
let dragFrame: number | undefined;
let dragWriteInFlight = false;

const present = (a:ManagedAccount) => displayAccount(a, settings.value.privacy);
const accounts = computed(() => orderedAccounts(store.accounts,settings.value));
const lowQuotaLabel = computed(() => {
  const limit = settings.value.lowQuota;
  if (!limit) return "";
  const short = store.current?.fiveHour?.remainingPercent;
  const week = store.current?.weekly?.remainingPercent;
  const remaining: string[] = [];
  if (short !== undefined && short <= limit) remaining.push(`5 小时剩余 ${Math.round(short)}%`);
  if (week !== undefined && week <= limit) remaining.push(`本周剩余 ${Math.round(week)}%`);
  return remaining.length ? "低额度提醒 · " + remaining.join("，") : "";
});
const stage = ref<HTMLElement>();
const signal = ref<GuardianSignal>({ watched: 0, waiting: 0, resuming: 0, attention: 0, unavailable: false });
const indicator = computed(() => guardianIndicator(signal.value, settings.value.guardianPaused, lowQuotaLabel.value));
useOrbBreathing(stage, () => settings.value.guardianHalo ? indicator.value.seconds : 4, () => settings.value.orbBreathing);

async function connectGuardian() {
  // Subscribe first. A slow initial snapshot must not replace a newer live update.
  let received = false;
  try {
    unlisteners.push(await listen<GuardianSignal>("guardian-signal", ({ payload }) => {
      received = true;
      signal.value = payload;
    }));
    const initial = await invoke<GuardianSignal>("guardian_signal");
    if (!received) signal.value = initial;
  } catch {
    if (!received) signal.value.unavailable = true;
  }
}

const stageClass = computed(() => [
  `mode-${mode.value}`,
  `opens-${placement.value.horizontal}`,
  `opens-${placement.value.vertical}`,
]);
const processState = computed<ProcessState>(() => {
  if (store.switchingId) return "switching";
  if (store.error) return "error";
  return store.codexRunning ? "running" : "stopped";
});
const statusMessage = computed(() => (
  (settings.value.privacy && store.error ? "操作未完成，请检查账号或连接" : store.error)
  || (store.switchingId ? switchStage.value : undefined)
  || store.notice
  || (!settingsOpen.value ? refreshStatus.value : undefined)
));
const statusTone = computed<"error" | "switching" | "info">(() => store.error ? "error" : store.switchingId ? "switching" : "info");
const hasPanelNotice = computed(() => Boolean(
  store.reauthTarget
  || store.reauthReady
  || statusMessage.value
  || store.login.status === "duplicate"
  || store.login.status === "failed",
));
const expandedSurfaceHeight = computed(() => {
  if (pendingSwitch.value || pendingDelete.value) return 224;
  if (loginOpen.value) return 370;
  if (guardianOpen.value || settingsOpen.value) return 410;
  if (!store.accounts.length) return 230;
  const otherRows = Math.min(store.accounts.filter(account => !account.isActive).length, 2);
  return 52 + 80 + 80 * otherRows + (hasPanelNotice.value ? 32 : 0);
});

async function setMode(nextMode: WindowMode, force = false, refreshPlacement = false) {
  const targetExpandedHeight = expandedSurfaceHeight.value + 8;
  if (mode.value === nextMode) {
    if (!force) return;
    if (
      nextMode === "expanded"
      && !refreshPlacement
      && appliedExpandedHeight === targetExpandedHeight
    ) return;
  }
  const transition = ++modeTransition;
  ++pointerRevision;
  outsideSince = undefined;
  window.clearTimeout(hoverTimer);
  window.clearTimeout(surfaceTimer);
  surfaceAppearing.value = false;
  const previousMode = mode.value;
  const expanding = (
    (previousMode === "idle" && nextMode !== "idle")
    || (previousMode === "hover" && nextMode === "expanded")
  );
  panelRevealing.value = false;
  if (nextMode === "idle" && previousMode !== "idle") {
    surfaceCollapsing.value = true;
    await new Promise((resolve) => window.setTimeout(resolve, 280));
    if (transition !== modeTransition) {
      surfaceCollapsing.value = false;
      return;
    }
  }
  if (expanding) {
    surfaceStaged.value = true;
    mode.value = nextMode;
    await nextTick();
  }
  try {
    placement.value = await invoke<WindowPlacement>("set_window_mode", {
      mode: nextMode,
      currentMode: previousMode,
      currentHorizontal: placement.value.horizontal,
      currentVertical: placement.value.vertical,
      expandedHeight: targetExpandedHeight,
    });
  } catch (error) {
    if (expanding) mode.value = previousMode;
    surfaceStaged.value = false;
    store.error = String(error);
    surfaceCollapsing.value = false;
    return;
  }
  if (!expanding) mode.value = nextMode;
  if (nextMode === "expanded") appliedExpandedHeight = targetExpandedHeight;
  surfaceCollapsing.value = false;
  if (expanding) {
    await nextTick();
    surfaceStaged.value = false;
  }
  if (previousMode === "idle" && nextMode !== "idle") {
    surfaceAppearing.value = true;
    surfaceTimer = window.setTimeout(() => { surfaceAppearing.value = false; }, 240);
  } else if (previousMode === "hover" && nextMode === "expanded") {
    panelRevealing.value = true;
    surfaceTimer = window.setTimeout(() => { panelRevealing.value = false; }, 240);
  }
  if (nextMode === "expanded") {
    const cacheAge = Date.now() / 1000 - (store.refreshedAt ?? 0);
    if (settings.value.refreshIntervalMinutes !== null && cacheAge > 60 && !refreshIsBlocked()) {
      void store.load();
    }
  }
}

function scheduleHover() {
  if (mode.value !== "idle" || dragStart) return;
  window.clearTimeout(hoverTimer);
  hoverTimer = window.setTimeout(() => {
    if (mode.value === "idle" && !dragStart) void setMode("hover");
  }, settings.value.hoverMs);
}
function scheduleIdle() {
  window.clearTimeout(hoverTimer);
  ++pointerRevision;
  if (mode.value !== "idle") outsideSince ??= performance.now();
}

// Windows may omit mouseleave on an RDP reconnect or a monitor change.
// Poll only while visible. Discard results from before a move, click or resize.
async function checkPointer() {
  if (cursorCheckPending || mode.value === "idle" || surfaceStaged.value || surfaceCollapsing.value) return;
  if (dragStart || pendingSwitch.value || pendingDelete.value || (mode.value === "expanded" && settings.value.pinPanel)) {
    outsideSince = undefined;
    return;
  }
  const revision = pointerRevision;
  cursorCheckPending = true;
  try {
    const inside = await invoke<boolean>("cursor_in_panel");
    if (revision !== pointerRevision || dragStart || pendingSwitch.value || pendingDelete.value) return;
    if (inside) {
      outsideSince = undefined;
      return;
    }
    outsideSince ??= performance.now();
    const elapsed = performance.now() - outsideSince;
    if (elapsed < (mode.value === "hover" ? 280 : settings.value.collapseMs)) return;
    if (mode.value === "expanded" && document.activeElement?.matches("select:open, input[type=number], textarea, .manage input")) return;
    void setMode("idle");
  } catch {
    // Allow a fresh check after Windows is available again.
    outsideSince = undefined;
  } finally {
    cursorCheckPending = false;
  }
}
watch(mode, (next, _previous, cleanup) => {
  if (next === "idle") return;
  const timer = window.setInterval(() => void checkPointer(), 200);
  cleanup(() => window.clearInterval(timer));
});

function cancelHoverTimer() {
  ++pointerRevision;
  outsideSince = undefined;
  window.clearTimeout(hoverTimer);
  if (surfaceCollapsing.value) {
    modeTransition += 1;
    surfaceCollapsing.value = false;
  }
}

async function beginRightDrag(event: PointerEvent) {
  if (event.button !== 2 || dragStart) return;
  event.preventDefault();
  event.stopPropagation();
  cancelHoverTimer();
  try {
    const target = event.currentTarget as HTMLElement;
    const position = await getCurrentWindow().outerPosition();
    target.setPointerCapture(event.pointerId);
    dragStart = {
      pointerId: event.pointerId,
      screenX: event.screenX,
      screenY: event.screenY,
      windowX: position.x,
      windowY: position.y,
      target,
      moved: false,
    };
  } catch (error) {
    store.error = `准备拖动窗口失败：${String(error)}`;
  }
}

function queueDragPosition(event: PointerEvent) {
  if (!dragStart || event.pointerId !== dragStart.pointerId) return;
  event.preventDefault();
  const scale = window.devicePixelRatio || 1;
  const deltaX = (event.screenX - dragStart.screenX) * scale;
  const deltaY = (event.screenY - dragStart.screenY) * scale;
  if (Math.hypot(deltaX, deltaY) > 2) dragStart.moved = true;
  pendingDragPosition = new PhysicalPosition(
    Math.round(dragStart.windowX + deltaX),
    Math.round(dragStart.windowY + deltaY),
  );
  if (dragFrame === undefined) dragFrame = window.requestAnimationFrame(() => void flushDragPosition());
}

async function flushDragPosition() {
  dragFrame = undefined;
  if (dragWriteInFlight || !pendingDragPosition) return;
  const position = pendingDragPosition;
  pendingDragPosition = undefined;
  dragWriteInFlight = true;
  try {
    await getCurrentWindow().setPosition(position);
  } catch (error) {
    store.error = `拖动窗口失败：${String(error)}`;
  } finally {
    dragWriteInFlight = false;
    if (pendingDragPosition && dragFrame === undefined) {
      dragFrame = window.requestAnimationFrame(() => void flushDragPosition());
    }
  }
}

async function endRightDrag(event: PointerEvent) {
  if (!dragStart || event.pointerId !== dragStart.pointerId) return;
  event.preventDefault();
  const { target, pointerId, moved } = dragStart;
  dragStart = undefined;
  if (target.hasPointerCapture(pointerId)) target.releasePointerCapture(pointerId);
  if (!moved) return;
  if (dragFrame !== undefined) {
    window.cancelAnimationFrame(dragFrame);
    dragFrame = undefined;
  }
  await flushDragPosition();
  while (dragWriteInFlight || pendingDragPosition) {
    await new Promise((resolve) => window.setTimeout(resolve, 16));
    await flushDragPosition();
  }
  try {
    await setMode(mode.value, true, true);
    await invoke("save_window_position", {
      mode: mode.value,
      horizontal: placement.value.horizontal,
      vertical: placement.value.vertical,
    });
    orbSaved.value = true;
    window.clearTimeout(feedbackTimer);
    feedbackTimer = window.setTimeout(() => { orbSaved.value = false; }, 950);
  } catch (error) {
    store.error = `保存窗口位置失败：${String(error)}`;
  }
}

async function showLogin(account?: ManagedAccount) {
  if (!loginOpen.value) {
    loginTarget.value = account;
    loginOpen.value = true;
    guardianOpen.value = false;
    settingsOpen.value = false;
    store.dismissReauth();
  }
  await nextTick();
  await setMode("expanded", true);
}
function addAccount() { return showLogin(); }
function reauthAccount(account: ManagedAccount) { return showLogin(account); }
async function closeLogin() {
  loginOpen.value = false;
  loginTarget.value = undefined;
  await nextTick();
  if (mode.value === "expanded") await setMode("expanded",true);
}
async function dismissReauth() {
  store.dismissReauth();
  await nextTick();
  await setMode("expanded", true);
}
async function switchReauthenticated(account: ManagedAccount) {
  store.dismissReauth();
  await nextTick();
  await setMode("expanded", true);
  const switched = await store.switchTo(account);
  if (switched) autoRefreshFailures = 0;
  scheduleRefresh();
}
async function showGuardian(open = !guardianOpen.value) {
  settingsOpen.value = false;
  guardianOpen.value = open;
  await nextTick();
  await setMode("expanded", true);
}
async function showSettings() {
  guardianOpen.value = false;
  settingsOpen.value = !settingsOpen.value;
  await nextTick();
  await setMode("expanded", mode.value === "expanded");
}
function refreshIsBlocked() {
  return Boolean(
    store.loading
    || store.switchingId
    || store.addingAccount
    || store.cancellingLogin
    || store.login.status !== "idle"
    || savingSettings.value,
  );
}

function scheduleRefresh(delayMs?: number) {
  window.clearTimeout(refreshTimer);
  const interval = settings.value.refreshIntervalMinutes;
  if (interval === null) return;
  const backoff = autoRefreshFailures > 0
    ? refreshBackoffMinutes[Math.min(autoRefreshFailures - 1, refreshBackoffMinutes.length - 1)]
    : interval;
  const nextMinutes = Math.max(interval, backoff);
  refreshTimer = window.setTimeout(
    () => void runScheduledRefresh(),
    delayMs ?? nextMinutes * 60 * 1000,
  );
}

async function runScheduledRefresh() {
  if (settings.value.refreshIntervalMinutes === null || autoRefreshInFlight) return;
  if (refreshIsBlocked()) {
    scheduleRefresh(30_000);
    return;
  }
  autoRefreshInFlight = true;
  window.clearTimeout(refreshTimer);
  try {
    const succeeded = await store.load();
    autoRefreshFailures = succeeded ? 0 : autoRefreshFailures + 1;
  } finally {
    autoRefreshInFlight = false;
    scheduleRefresh();
  }
}

function refreshExpiredQuotaIfNeeded() {
  if (settings.value.refreshIntervalMinutes === null || refreshIsBlocked() || autoRefreshInFlight) return;
  const now = Math.floor(Date.now() / 1000);
  const hasExpiredQuota = store.accounts.some((account) => (
    [account.fiveHour, account.weekly].some((quota) => (
      quota?.resetsAt !== undefined
      && quota.resetsAt <= now
      && (account.lastUpdatedAt ?? 0) < quota.resetsAt
    ))
  ));
  if (hasExpiredQuota) void runScheduledRefresh();
}
async function updateSettings(next: UserSettings) {
  savingSettings.value = true;
  try {
    settings.value = await invoke<UserSettings>("update_settings", { settings: next });
    autoRefreshFailures = 0;
    if (settings.value.rememberPosition) {
      await invoke("save_window_position", {
        mode: mode.value,
        horizontal: placement.value.horizontal,
        vertical: placement.value.vertical,
      });
    }
    scheduleRefresh();
    settingsSaved.value = true;
    window.clearTimeout(feedbackTimer);
    feedbackTimer = window.setTimeout(() => { settingsSaved.value = false; }, 1200);
  } catch (error) {
    store.error = String(error);
  } finally {
    savingSettings.value = false;
  }
}
async function refreshAccounts() {
  refreshStatus.value = "正在刷新全部账号…";
  const succeeded = await store.load(true);
  autoRefreshFailures = succeeded ? 0 : autoRefreshFailures + 1;
  refreshStatus.value = succeeded ? "刚刚完成刷新" : "刷新失败，请查看提示";
  scheduleRefresh();
  window.clearTimeout(feedbackTimer);
  feedbackTimer = window.setTimeout(() => { refreshStatus.value = undefined; }, 1800);
}
async function switchAccount(account: ManagedAccount) {
  if (loginOpen.value) return;
  pendingSwitch.value = present(account);
  await nextTick();
  await setMode("expanded", true);
}
async function closeSwitchConfirm() {
  pendingSwitch.value = undefined;
  await nextTick();
  await setMode("expanded", true);
}
async function confirmSwitch() {
  const account = pendingSwitch.value;
  if (!account) return;
  pendingSwitch.value = undefined;
  await nextTick();
  await setMode("expanded", true);
  await store.switchTo(account);
  autoRefreshFailures = 0;
  scheduleRefresh();
}
async function requestDelete(account: ManagedAccount) {
  pendingDelete.value = account;
  await nextTick();
  await setMode("expanded", true);
}
async function closeDeleteConfirm() {
  pendingDelete.value = undefined;
  await nextTick();
  await setMode("expanded", true);
}
async function confirmDelete() {
  const account = pendingDelete.value;
  if (!account) return;
  pendingDelete.value = undefined;
  await store.removeAccount(account);
  autoRefreshFailures = 0;
  scheduleRefresh();
  await nextTick();
  await setMode("expanded", true);
}
function onKeydown(event: KeyboardEvent) {
  if (event.key !== "Escape") return;
  if (pendingSwitch.value) void closeSwitchConfirm();
  else if (pendingDelete.value) void closeDeleteConfirm();
  else void setMode("idle");
}

function handleOrbClick() {
  if (mode.value === "expanded") void setMode("idle");
  else void setMode("expanded");
}

onMounted(async () => {
  window.addEventListener("keydown", onKeydown);
  try {
    Object.assign(settings.value, await invoke<UserSettings>("get_settings"));
  } catch (error) {
    store.error = String(error);
  }
  void connectGuardian();
  await setMode("idle", true, true);
  await getCurrentWindow().show();
  const initialLoadSucceeded = await store.load();
  autoRefreshFailures = initialLoadSucceeded ? 0 : 1;
  scheduleRefresh();
  resetCheckTimer = window.setInterval(refreshExpiredQuotaIfNeeded, 60_000);
  unlisteners.push(await listen("refresh-requested", () => void refreshAccounts()));
  unlisteners.push(await listen("add-account-requested", () => void addAccount()));
  unlisteners.push(await listen("settings-requested", () => {
    void (async () => {
      if (loginOpen.value) return;
      guardianOpen.value = false;
      settingsOpen.value = true;
      await nextTick();
      await setMode("expanded", mode.value === "expanded");
    })();
  }));
  unlisteners.push(await listen<string>("switch-account-requested", (event) => {
    void (async () => {
      let account = store.accounts.find((item) => item.id === event.payload);
      if (!account) {
        await store.load();
        account = store.accounts.find((item) => item.id === event.payload);
      }
      if (account && !account.isActive) await switchAccount(account);
    })();
  }));
  unlisteners.push(await listen<string>("switch-progress", (event) => {
    switchStage.value = event.payload;
  }));
});
watch([() => store.accounts.length, () => store.current?.id, hasPanelNotice], () => {
  if (mode.value === "expanded" && !settingsOpen.value) {
    void setMode("expanded", true);
  }
});
watch(() => store.notice, (notice) => {
  if (notice) void setMode("expanded", true);
});
watch(() => store.login.status, (status) => {
  if (status === "failed") void setMode("expanded", true);
  if (status === "idle" && !refreshIsBlocked()) scheduleRefresh();
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
  window.clearTimeout(refreshTimer);
  window.clearInterval(resetCheckTimer);
  window.clearTimeout(surfaceTimer);
  window.clearTimeout(feedbackTimer);
  cancelHoverTimer();
  for (const unlisten of unlisteners) unlisten();
});
</script>

<template>
  <main ref="stage"
    :class="['stage', ...stageClass, { 'has-modal': pendingSwitch || pendingDelete }]"
    @mouseenter="cancelHoverTimer"
    @mouseleave="scheduleIdle"
    @pointerdown="beginRightDrag"
    @pointermove="queueDragPosition"
    @pointerup="endRightDrag"
    @pointercancel="endRightDrag"
    @contextmenu.prevent
  >
    <div
      :class="[
        'glass',
        'surface',
        mode === 'expanded' ? 'expanded-shell' : 'hover-shell',
        {
          'surface-appearing': surfaceAppearing,
          'surface-collapsing': surfaceCollapsing,
          'surface-staged': surfaceStaged,
          'panel-revealing': panelRevealing,
        },
      ]"
      :style="{ height: `${mode === 'expanded' ? expandedSurfaceHeight : 80}px` }"
      @click="mode === 'hover' && setMode('expanded')"
    >
      <HoverSummary
        class="anchor-summary"
        :indicator="indicator"
        :interactive="mode === 'hover' && !loginOpen"
        @inspect="showGuardian(true)"
        :account="store.current && present(store.current)"
        :loading="store.loading"
        :horizontal="placement.horizontal"
        @reauth="reauthAccount"
      />
      <LoginView v-if="loginOpen" :settings="settings" :target="loginTarget" @update="updateSettings" @close="closeLogin" />
      <AccountPanel v-else
        :accounts="accounts"
        :switching-id="store.switchingId"
        :loading="store.loading"
        :settings-open="settingsOpen"
        :halo-state="indicator.state"
        :guardian-open="guardianOpen"
        :expanded="mode === 'expanded'"
        :settings="settings"
        :saving-settings="savingSettings"
        :settings-saved="settingsSaved"
        :refresh-status="refreshStatus"
        :status-message="statusMessage"
        :status-tone="statusTone"
        :login="store.login"
        :reauth-target="store.reauthTarget && present(store.reauthTarget)"
        :reauth-ready="store.reauthReady && present(store.reauthReady)"
        :adding-account="store.addingAccount"
        :cancelling-login="store.cancellingLogin"
        :horizontal="placement.horizontal"
        :vertical="placement.vertical"
        @add="addAccount"
        @settings="showSettings"
        @guardian="showGuardian"
        @import-current="store.importCurrent()"
        @switch="switchAccount"
        @reauth="reauthAccount"
        @dismiss-reauth="dismissReauth"
        @switch-reauthenticated="switchReauthenticated"
        @remove="requestDelete"
        @update-settings="updateSettings"
        @refresh="refreshAccounts"
        @cancel-login="store.cancelLogin()"
        @confirm-duplicate="store.confirmDuplicate($event)"
      />
      <div v-if="pendingSwitch" class="confirm-layer" @click.self="closeSwitchConfirm">
        <section class="confirm-card" role="dialog" aria-modal="true" aria-labelledby="switch-title">
          <span class="confirm-icon">⇄</span>
          <div class="confirm-copy">
            <strong id="switch-title">切换 Codex 账号</strong>
            <span>{{ pendingSwitch.alias || pendingSwitch.email }}</span>
            <small>将重启 Codex，仅开启「切号续跑」的任务会尝试用新账号继续。</small>
          </div>
          <div class="confirm-actions">
            <button class="secondary" @click="closeSwitchConfirm">取消</button>
            <button class="primary" @click="confirmSwitch">确认切换</button>
          </div>
        </section>
      </div>
      <div v-if="pendingDelete" class="confirm-layer" @click.self="closeDeleteConfirm">
        <section class="confirm-card danger-card" role="dialog" aria-modal="true" aria-labelledby="delete-title">
          <span class="confirm-icon danger">×</span>
          <div class="confirm-copy">
            <strong id="delete-title">删除本地账号？</strong>
            <span class="account-chip">{{ pendingDelete.alias || pendingDelete.email }}</span>
            <small>将移除本机保存的账号与加密凭据，不影响 OpenAI 账号，之后仍可重新添加。</small>
          </div>
          <div class="confirm-actions">
            <button class="secondary" @click="closeDeleteConfirm">保留账号</button>
            <button class="danger-action" @click="confirmDelete">删除</button>
          </div>
        </section>
      </div>
    </div>

    <button
      class="orb-button persistent-orb"
      :data-state="indicator.state"
      :style="mode === 'idle' ? { transform: 'scale(' + settings.orbSize / 72 + ')', opacity: settings.opacity / 100 } : undefined"
      :aria-label="[(mode === 'expanded' ? '收起' : '打开') + ' Codex Account Manager', indicator.label].filter(Boolean).join('，')"
      @mouseenter="mode === 'idle' ? scheduleHover() : cancelHoverTimer()"
      @click.stop="handleOrbClick"
    >
      <QuotaRing
        :five-hour="store.current?.fiveHour"
        :weekly="store.current?.weekly"
        :process-state="processState"
        :halo="settings.guardianHalo ? indicator.state : 'idle'"
        :saved="orbSaved"
      />
    </button>
  </main>
</template>
