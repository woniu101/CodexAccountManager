<script setup lang="ts">
import type { ManagedAccount, WindowPlacement } from "../types/account";
import { planLabel } from "../utils/plan";
import QuotaRows from "./QuotaRows.vue";

defineProps<{
  account?: ManagedAccount;
  loading: boolean;
  horizontal: WindowPlacement["horizontal"];
}>();
const emit = defineEmits<{
  reauth: [account: ManagedAccount];
}>();
</script>

<template>
  <section :class="['summary', `opens-${horizontal}`]">
    <div v-if="account" class="summary-content">
      <header>
        <strong>{{ account.alias || account.email }}</strong>
        <span class="plan">{{ planLabel(account.planType) }}</span>
        <button
          v-if="account.credentialState !== 'valid'"
          class="account-warning"
          :title="account.lastError || '登录状态已失效，点击重新登录'"
          :aria-label="`重新登录 ${account.alias || account.email}`"
          @click.stop="emit('reauth', account)"
        >需登录</button>
        <span
          v-else-if="account.lastError"
          class="refresh-warning"
          :title="account.lastError"
          aria-label="账号数据刷新失败"
        >!</span>
      </header>
      <QuotaRows :five-hour="account.fiveHour" :weekly="account.weekly" />
    </div>
    <div v-else class="empty-summary">
      <strong>{{ loading ? "正在读取 Codex…" : "尚未导入账号" }}</strong>
      <span>点击打开账号管理器</span>
    </div>
  </section>
</template>

<style scoped>
.summary {
  width: 416px;
  height: 80px;
  padding: 10px 36px 10px 80px;
  display: flex;
  align-items: center;
  cursor: pointer;
}
.summary.opens-left { padding: 10px 80px 10px 36px; }
.summary-content { width: 100%; min-width: 0; display: grid; gap: 7px; }
header { display: flex; align-items: center; gap: 6px; min-width: 0; }
strong { flex: 0 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: #f5f8fd; font-size: 13px; }
.plan { flex: 0 0 auto; border: 1px solid #8565ec; background: #332264; color: #f0eaff; border-radius: 6px; padding: 2px 7px; font-size: 10px; font-weight: 750; }
.account-warning { flex: 0 0 auto; height: 18px; padding: 0 6px; border: 1px solid rgba(244, 191, 79, .55); border-radius: 6px; color: #ffd47a; background: rgba(96, 68, 18, .34); font-size: 9px; font-weight: 750; cursor: pointer; white-space: nowrap; }
.account-warning:hover { border-color: #f4bf4f; background: rgba(122, 84, 19, .46); }
.refresh-warning { flex: 0 0 16px; width: 16px; height: 16px; display: grid; place-items: center; border: 1px solid rgba(244, 191, 79, .45); border-radius: 50%; color: #ffd47a; font-size: 10px; font-weight: 800; cursor: help; }
.empty-summary { display: grid; gap: 4px; text-align: left; }
.empty-summary span { color: #96a4b8; font-size: 12px; }
</style>
