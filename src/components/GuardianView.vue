<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";

import type { UserSettings } from "../types/account";
interface GuardEvent { thread: string; at: number; detail: string }
const events = ref<GuardEvent[]>([]);
const logOpen = ref(false);
const emit = defineEmits<{ update: [value: UserSettings] }>();
interface Task {
  id: string;
  title: string;
  onQuota: boolean;
  onSwitch: boolean;
  note: string;
  due: number;
}
const props = defineProps<{ expanded: boolean; settings: UserSettings }>();
const tasks = ref<Task[]>([]);
interface TaskPage { rows: Task[]; total: number; watched: number; pageSize: number }
const query = ref("");
const onlyWatched = ref(false);
const page = ref(0);
const watched = ref(0);
const total = ref(0);
const pageSize = ref(12);
const pages = computed(() => Math.max(1, Math.ceil(total.value / pageSize.value)));
const list = ref<HTMLElement>();
let searchTimer: number | undefined;
const error = ref("");
const ready = ref(false);
const saving = ref("");
let timer: number | undefined;
let revision = 0;

async function reload(): Promise<void> {
  const request = ++revision;
  try {
    if (logOpen.value) {
      const result = await invoke<GuardEvent[]>("guardian_events");
      if (request === revision) { events.value = result; error.value = ""; ready.value = true; }
      return;
    }
    const result = await invoke<TaskPage>("guardian_list", {
      query: query.value.trim(), onlyWatched: onlyWatched.value, page: page.value,
    });
    if (request !== revision) return;
    total.value = result.total;
    watched.value = result.watched;
    pageSize.value = result.pageSize;
    if (page.value >= pages.value) {
      changePage(pages.value - 1);
      return;
    }
    const order = new Map(tasks.value.map((task, i) => [task.id, i]));
    tasks.value = result.rows.sort((a, b) => (order.get(a.id) ?? -1) - (order.get(b.id) ?? -1));
    ready.value = true;
    error.value = "";
  } catch (e) {
    if (request === revision) error.value = String(e);
  }
}
function changePage(next: number, debounce = false) {
  window.clearTimeout(searchTimer);
  ++revision;
  page.value = next;
  if (list.value) list.value.scrollTop = 0;
  tasks.value = [];
  ready.value = false;
  if (debounce) searchTimer = window.setTimeout(() => void reload(), 200);
  else void reload();
}
watch(logOpen, () => void reload());
watch(query, () => changePage(0, true));
watch(onlyWatched, () => changePage(0));

async function toggle(task: Task, key: "onQuota" | "onSwitch") {
  saving.value = task.id;
  revision++;
  try {
    await invoke("guardian_set", { id: task.id, onQuota: task.onQuota, onSwitch: task.onSwitch, [key]: !task[key] });
    await reload();
  } catch (e) {
    error.value = String(e);
  } finally {
    saving.value = "";
  }
}
watch(() => props.expanded, (open) => {
  window.clearInterval(timer);
  window.clearTimeout(searchTimer);
  ++revision;
  if (open) {
    changePage(page.value);
    timer = window.setInterval(() => { if (!saving.value && (ready.value || error.value)) void reload(); }, 5000);
  }
}, { immediate: true });
onBeforeUnmount(() => {
  ++revision;
  window.clearInterval(timer);
  window.clearTimeout(searchTimer);
});
</script>

<template>
  <section class="guardian">
    <div v-if="logOpen" class="filters">
      <button class="filter" @click="logOpen = false">‹ 任务列表</button>
      <strong>守护日志</strong>
      <button class="filter pause" @click="emit('update',{ ...settings, guardianPaused: !settings.guardianPaused })">{{ settings.guardianPaused ? "恢复守护" : "全部暂停" }}</button>
    </div>
    <div v-if="logOpen" class="task-list">
      <p v-if="error">{{ error }}</p>
      <div v-else-if="!events.length" class="no-events">开启会话守护后，这里会记录状态变化</div>
      <div v-for="(event,i) in events" :key="i" class="event">
        <small>{{ new Date(event.at*1000).toLocaleString("zh-CN",{month:"2-digit",day:"2-digit",hour:"2-digit",minute:"2-digit",second:"2-digit"}) }}</small>
        <span :title="event.thread">{{ event.thread.slice(-6) }}</span>
        <span>{{ event.detail }}</span>
      </div>
    </div>
    <footer v-if="logOpen">保留最近 500 条记录，以会话 ID 后六位标识</footer>
    <template v-else>
    <div class="filters">
      <input type="search" v-model="query" placeholder="搜索会话标题或 ID" aria-label="搜索会话标题或 ID"
        @keydown.esc.stop="query = ''" />
      <button class="filter" :aria-pressed="onlyWatched" @click.stop="onlyWatched = !onlyWatched">
        只看守护中 · {{ watched }}
      </button>
      <button class="filter" @click="logOpen = true">日志</button>
    </div>
    <header class="columns">
      <strong>{{ query.trim() ? "搜索结果" : onlyWatched ? "守护中" : "最近会话" }} · <span>{{ total }}</span></strong>
      <span title="绑定账号额度恢复后，自动继续原会话">额度恢复</span>
      <span title="手动切换账号后，用新账号继续原会话">切号续跑</span>
    </header>
    <p v-if="error" role="alert">{{ error }}</p>
    <div v-if="tasks.length" class="task-list" ref="list">
      <div v-for="task in tasks" :key="task.id" class="task columns">
        <div class="detail">
          <strong :title="task.title + ' · ' + task.id">{{ task.title || task.id }}</strong>
          <small :title="task.note" :class="{ watching: task.onQuota || task.onSwitch }">
            {{ task.note }}
            <template v-if="task.due > Date.now() / 1000">
              · {{ new Date(task.due * 1000).toLocaleTimeString() }} 复查
            </template>
          </small>
        </div>
        <button role="switch" :aria-checked="task.onQuota" :disabled="!!saving"
          :aria-label="'额度恢复后续跑 ' + task.title" title="当前账号额度恢复后自动继续"
          @click.stop="toggle(task, 'onQuota')"><i /></button>
        <button role="switch" :aria-checked="task.onSwitch" :disabled="!!saving"
          :aria-label="'手动切号后续跑 ' + task.title" title="在管理器手动切号后用新账号自动继续"
          @click.stop="toggle(task, 'onSwitch')"><i /></button>
      </div>
    </div>
    <div v-else-if="!error" class="empty">
      {{ !ready ? "正在读取会话…" : query.trim() ? "没有匹配的会话" : onlyWatched ? "暂无守护任务，请关闭筛选后选择会话" : "暂无桌面会话，请先在 Codex 发起任务" }}
    </div>
    <footer>
      <button v-if="settings.guardianPaused" class="filter" @click="emit('update',{...settings,guardianPaused:false})">已暂停 · 恢复守护</button>
      <span v-else>切号续跑会让新账号接触原会话</span>
      <div v-if="pages > 1" class="pager">
        <button :disabled="!page || !!saving" aria-label="上一页" @click.stop="changePage(page - 1)">‹</button>
        <span>{{ page + 1 }} / {{ pages }}</span>
        <button :disabled="page + 1 >= pages || !!saving" aria-label="下一页" @click.stop="changePage(page + 1)">›</button>
      </div>
    </footer>
    </template>
  </section>
</template>

<style scoped>
.event { display: grid; align-items: center; grid-template-columns: 92px 52px 1fr; min-height: 44px; font-size: 12px; padding: 6px 0; margin: 0 24px; border-bottom: 1px solid #91a1b728; }
.event small { margin: 0; white-space: normal; }
.event span:first-of-type { color: #72dcff; font-family: Consolas, monospace; }
.no-events { color: #a5b3c7; font-size: 12px; text-align: center; padding: 60px 12px; }
.pause { margin-left: auto; }
.guardian { display: flex; flex-direction: column; min-height: 0; flex: 1; border-top: 1px solid rgba(145,161,183,.24); }
.columns { display: grid; grid-template-columns: minmax(0, 1fr) 70px 70px; align-items: center; }
header { padding: 0 24px 0 26px; min-height: 30px; font-size: 12px; color: #b3c1d4; }
header > span { text-align: center; }
header strong span { color: #4dd7ff; }
.task-list { min-height: 0; flex: 1; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: thin; scrollbar-color: #46566c transparent; scrollbar-gutter: stable; }
.task { margin-left: 20px; margin-right: 14px; height: 54px; border-top: 1px solid rgba(145,161,183,.15); }
.task:hover, .task:focus-within { background: rgba(255,255,255,.035); }
.detail { min-width: 0; padding: 0 6px; }
strong { color: #eef4fc; font-size: 13px; font-weight: 650; }
.detail strong, small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
small, footer, .empty { font-size: 11px; color: #a5b3c7; }
small { margin-top: 3px; font-variant-numeric: tabular-nums; }
.watching { color: #72dcff; }
.task button { width: 100%; height: 44px; display: grid; place-items: center; border: 0; padding: 0; background: transparent; cursor: pointer; }
button i { position: relative; width: 34px; height: 19px; border: 1px solid #536279; border-radius: 999px; background: #263244; transition: background .16s ease, border-color .16s ease; }
button i::after { content: ""; position: absolute; top: 2px; left: 2px; width: 13px; height: 13px; border-radius: 50%; background: #aeb9c8; transition: transform .16s ease, background .16s ease; }
button[aria-checked="true"] i { border-color: #269dff; background: #087ef5; }
button[aria-checked="true"] i::after { transform: translateX(15px); background: white; }
button:hover i { border-color: #4dd7ff; }
.task button:focus-visible { outline: none; }
button:focus-visible i { outline: 2px solid #4dd7ff; outline-offset: 2px; }
button:disabled { opacity: .55; cursor: wait; }
.filters, footer, .pager { display: flex; align-items: center; gap: 8px; }
.filters { padding: 8px 24px 4px; }
.filters input, .filter, .pager button { height: 30px; border: 1px solid #43536a; border-radius: 8px; background: #1d2837; color: #e6edf7; font: inherit; font-size: 12px; padding: 0 10px; }
.filters input { flex: 1; min-width: 0; user-select: text; color-scheme: dark; }
.filters input::placeholder { color: #97a8bd; }
.filters input:focus, .filter:hover, .pager button:enabled:hover { border-color: #4dd7ff; outline: none; }
.filter, .pager button { cursor: pointer; }
.filter[aria-pressed="true"] { border-color: #269dff; background: #0b538f; color: white; }
.pager { margin-left: auto; font-variant-numeric: tabular-nums; color: #dbe7f4; }
.pager button { font-size: 18px; padding: 0; width: 30px; line-height: 20px; }
.pager button:disabled { cursor: default; }
footer { justify-content: center; min-height: 42px; padding: 4px 24px; border-top: 1px solid rgba(145,161,183,.18); }
.empty { margin: auto; }
p { color: #ffc7a3; font-size: 11px; margin: 0 20px 6px; }
@media (prefers-reduced-motion: reduce) { button i, button i::after { transition: none; } }
</style>
