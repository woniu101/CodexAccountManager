<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { useAccountStore } from "../stores/accounts";
import type { ManagedAccount, UserSettings } from "../types/account";
import { displayAccount } from "../utils/display";

const props = defineProps<{ settings: UserSettings; target?: ManagedAccount }>();
const emit = defineEmits<{ close: []; update: [value: UserSettings] }>();
const store = useAccountStore();
const browser = ref(props.settings.browser);
const privateLogin = ref(props.settings.privateLogin);
const device = ref(false);
const issue = ref("");
const busy = computed(() => store.addingAccount || store.cancellingLogin || store.login.status === "completed");
const progress = computed(() => store.login);
const remaining = computed(() => {
  const n = progress.value.status === "waiting" ? progress.value.secondsLeft : 0;
  return Math.floor(n / 60) + ":" + String(n % 60).padStart(2, "0");
});
function label(account: ManagedAccount) {
  const a = displayAccount(account, props.settings.privacy);
  return a.alias || a.email;
}
async function start() {
  issue.value = "";
  const privacy = browser.value !== "default" && privateLogin.value;
  if (browser.value !== props.settings.browser || privacy !== props.settings.privateLogin)
    emit("update", { ...props.settings, browser: browser.value, privateLogin: privacy });
  await store.startAddAccount(props.target, device.value, browser.value, privacy);
}
async function reopen() {
  issue.value = "";
  try {
    await invoke("open_authorization", { browser: browser.value, private: browser.value !== "default" && privateLogin.value });
  } catch (e) { issue.value = String(e); }
}
async function back(close: boolean) {
  if (busy.value) return;
  if (progress.value.status === "waiting" || progress.value.status === "duplicate") await store.cancelLogin();
  store.dismissReauth();
  issue.value = "";
  if (close) emit("close");
}
watch(() => store.loginSuccess, () => emit("close"));
</script>

<template>
  <section class="login-view">
    <header>
      <button class="link" :disabled="busy" @click="back(true)">‹ 返回</button>
      <strong>{{ target ? "重新登录" : "添加账号" }}</strong>
      <small>{{ progress.status === "waiting" ? remaining : "Codex" }}</small>
    </header>
    <div v-if="busy" class="center">
      {{ store.addingAccount ? "正在请求官方授权…" : store.cancellingLogin ? "正在取消…" : "正在更新账号…" }}
    </div>
    <div v-else-if="progress.status === 'duplicate'" class="center">
      <strong>账号已存在</strong><span class="name">{{ label(progress.account) }}</span>
      <button class="primary" @click="store.confirmDuplicate(true)">更新登录凭据</button>
      <button class="link" @click="back(true)">取消</button>
    </div>
    <div v-else-if="progress.status === 'waiting'" class="center">
      <template v-if="progress.userCode">
        <small>在本人设备的官方验证页输入，切勿分享</small>
        <strong class="code">{{ progress.userCode }}</strong>
        <small class="selectable">{{ progress.verificationUrl }}</small>
      </template>
      <template v-else>
        <strong>等待浏览器回传授权结果</strong>
        <small>如果只进入 ChatGPT 首页，请重开授权页。<br>浏览器与管理器位于不同电脑时，请改用设备码。</small>
      </template>
      <small v-if="issue" class="error">{{ issue }}</small>
      <div class="actions">
        <button @click="back(false)">取消授权</button>
        <button v-if="!progress.userCode" @click="back(false).then(() => device = true)">改用设备码</button>
        <button class="primary" @click="reopen">{{ progress.userCode ? "打开验证页" : "重开授权页" }}</button>
      </div>
    </div>
    <div v-else class="form">
      <div class="tabs">
        <button :aria-pressed="!device" @click="device = false">浏览器授权</button>
        <button :aria-pressed="device" @click="device = true">设备码登录</button>
      </div>
      <div class="line">
        <select v-model="browser" @change="browser === 'default' && (privateLogin = false)" aria-label="登录浏览器">
          <option value="edge">Microsoft Edge</option>
          <option value="chrome">Google Chrome</option>
          <option value="default">系统默认浏览器</option>
        </select>
        <label :title="browser === 'default' ? '无痕模式需指定浏览器' : ''">
          <input v-if="browser !== 'default'" v-model="privateLogin" type="checkbox" />
          {{ browser === "default" ? "普通窗口" : "无痕窗口" }}
        </label>
      </div>
      <small v-if="progress.status === 'failed'" class="error">{{ settings.privacy ? "授权失败，请重试或更换方式" : progress.message }}</small>
      <small v-else-if="target">请登录 {{ label(target) }}</small>
      <small v-else>{{ device ? "适合跨设备登录。请先在 ChatGPT 安全设置中允许设备码授权。" : "自动记住浏览器选择。已有无痕窗口可能共享登录状态。" }}</small>
      <button class="primary" @click="start">{{ device ? "获取设备码" : "开始登录" }}</button>
    </div>
  </section>
</template>

<style scoped>
.login-view { width: 416px; height: 100%; padding: 0 26px 80px; color: #eef4fc; font-size: 13px; display: flex; flex-direction: column; }
.opens-down .login-view { padding: 80px 26px 0; }
header, .line, .actions, .tabs { display: flex; align-items: center; gap: 10px; }
header, .line { justify-content: space-between; }
header { height: 48px; flex: none; border-bottom: 1px solid #91a1b72e; }
header small { min-width: 46px; text-align: right; font-variant-numeric: tabular-nums; }
.form,.center { flex: 1; min-height: 0; display: flex; flex-direction: column; justify-content: center; gap: 14px; overflow: auto; scrollbar-width: thin; }
.center { align-items: center; text-align: center; }
button, select { cursor: pointer; border: 1px solid #43536a; border-radius: 9px; padding: 8px 12px; color: #e6edf7; background: #1d2837; font: inherit; }
.tabs button { flex: 1; }
button[aria-pressed=true],button:hover { color: #76ddff; border-color: #42b6ec; }
button.primary { background: #087ef5; color: white; border-color: #269dff; }
button.link { background: none; padding: 6px 0; color: #76ddff; border: 0; }
button:disabled { opacity: .5; }
select { min-width: 194px; }
label { display: flex; align-items: center; gap: 6px; cursor: pointer; }
input { accent-color: #087ef5; width: 16px; height: 16px; }
small { color: #adbdcf; font-size: 11px; line-height: 1.55; overflow-wrap: anywhere; }
.name { max-width: 100%; overflow-wrap: anywhere; }
.code { color: #76ddff; font-size: 24px; letter-spacing: 3px; }
.code,.selectable { user-select: all; }
.error { color: #ffc7a3; max-height: 52px; overflow: auto; }
</style>
