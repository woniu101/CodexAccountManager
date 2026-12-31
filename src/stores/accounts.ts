import { defineStore } from "pinia";
import { invoke } from "@tauri-apps/api/core";

import type { DashboardState, LoginProgress, ManagedAccount } from "../types/account";

let loginTimer: number | undefined;
let loginPolling = false;
let loginGeneration = 0;
let activeLoad: Promise<boolean> | undefined;
let noticeTimer: number | undefined;

export const useAccountStore = defineStore("accounts", {
  state: () => ({
    accounts: [] as ManagedAccount[],
    codexRunning: false,
    refreshedAt: undefined as number | undefined,
    loading: false,
    switchingId: undefined as string | undefined,
    addingAccount: false,
    loginSuccess: 0,
    cancellingLogin: false,
    login: { status: "idle" } as LoginProgress,
    reauthTarget: undefined as ManagedAccount | undefined,
    reauthReady: undefined as ManagedAccount | undefined,
    notice: undefined as string | undefined,
    error: undefined as string | undefined,
  }),
  getters: {
    current: (state) => state.accounts.find((account) => account.isActive),
  },
  actions: {
    showNotice(message: string) {
      this.notice = message;
      window.clearTimeout(noticeTimer);
      noticeTimer = window.setTimeout(() => { this.notice = undefined; }, 2200);
    },
    applyDashboard(dashboard: DashboardState) {
      this.accounts = dashboard.accounts;
      this.codexRunning = dashboard.codexRunning;
      this.refreshedAt = dashboard.refreshedAt;
    },
    async load(forceAfterCurrent = false) {
      if (activeLoad) {
        const succeeded = await activeLoad;
        if (!forceAfterCurrent) return succeeded;
      }
      const request = (async () => {
        this.loading = true;
        this.error = undefined;
        try {
          this.applyDashboard(await invoke<DashboardState>("load_dashboard"));
          return true;
        } catch (error) {
          this.error = String(error);
          return false;
        } finally {
          this.loading = false;
        }
      })();
      activeLoad = request;
      try {
        return await request;
      } finally {
        if (activeLoad === request) activeLoad = undefined;
      }
    },
    async importCurrent() {
      this.loading = true;
      this.error = undefined;
      try {
        this.applyDashboard(await invoke<DashboardState>("import_current_account"));
      } catch (error) {
        this.error = String(error);
      } finally {
        this.loading = false;
      }
    },
    async startAddAccount(reauthTarget: ManagedAccount | undefined, device: boolean, browser: string, privateLogin: boolean) {
      if (this.addingAccount || this.login.status === "waiting") return;
      const generation = ++loginGeneration;
      this.reauthTarget = reauthTarget;
      this.reauthReady = undefined;
      this.error = undefined;
      this.notice = undefined;
      this.login = { status: "idle" };
      this.addingAccount = true;
      try {
        this.login = await invoke<LoginProgress>("start_add_account", {
          expectedAccountId: reauthTarget?.id ?? null, device,
        });
        if (this.login.status === "waiting") {
          try {
            if (!device) await invoke("open_authorization", { browser, private: privateLogin });
          } catch (error) {
            await invoke("cancel_add_account");
            throw error;
          }
          window.clearInterval(loginTimer);
          loginTimer = window.setInterval(() => void this.pollLogin(generation), 1200);
        }
      } catch (error) {
        this.login = { status: "failed", message: String(error) };
      } finally {
        this.addingAccount = false;
      }
    },
    async pollLogin(generation = loginGeneration) {
      if (generation !== loginGeneration || loginPolling) return;
      loginPolling = true;
      try {
        const progress = await invoke<LoginProgress>("poll_add_account");
        if (generation !== loginGeneration) return;
        this.login = progress;
        if (this.login.status === "idle") {
          window.clearInterval(loginTimer);
          this.login = { status: "failed", message: "登录会话已结束，请重试" };
        } else if (this.login.status === "completed") {
          window.clearInterval(loginTimer);
          await this.load(true);
          this.login = { status: "idle" };
          this.loginSuccess++;
          this.showNotice(this.reauthTarget ? "登录状态已恢复" : "账号已添加");
          this.reauthTarget = undefined;
        } else if (this.login.status === "duplicate") {
          window.clearInterval(loginTimer);
          if (this.reauthTarget) {
            if (this.login.account.id === this.reauthTarget.id) {
              await this.confirmDuplicate(true);
            } else {
              const authenticatedAccount = this.login.account;
              await invoke<LoginProgress>("confirm_add_account", { overwrite: false });
              this.login = {
                status: "failed",
                message: `登录的是 ${authenticatedAccount.email}，不是要恢复的 ${this.reauthTarget.email}`,
              };
            }
          }
        } else if (this.login.status === "failed") {
          window.clearInterval(loginTimer);
        }
      } catch (error) {
        if (generation !== loginGeneration) return;
        window.clearInterval(loginTimer);
        this.login = { status: "failed", message: String(error) };
      } finally {
        loginPolling = false;
      }
    },
    async cancelLogin() {
      if (this.cancellingLogin) return;
      const wasReauthenticating = Boolean(this.reauthTarget);
      loginGeneration += 1;
      window.clearInterval(loginTimer);
      this.cancellingLogin = true;
      try {
        await invoke("cancel_add_account");
        this.login = { status: "idle" };
        this.reauthTarget = undefined;
        this.showNotice(wasReauthenticating ? "已取消重新登录" : "已取消添加账号");
      } catch (error) {
        this.login = { status: "failed", message: `取消授权失败：${String(error)}` };
      } finally {
        this.cancellingLogin = false;
      }
    },
    async confirmDuplicate(overwrite: boolean) {
      const target = this.reauthTarget;
      try {
        this.login = await invoke<LoginProgress>("confirm_add_account", { overwrite });
        if (this.login.status === "completed") {
          await this.load(true);
          const updated = target
            ? this.accounts.find((account) => account.id === target.id)
            : undefined;
          this.login = { status: "idle" };
          this.reauthTarget = undefined;
          this.loginSuccess++;
          if (target && updated) {
            this.reauthReady = updated;
          } else {
            this.showNotice("账号凭据已更新，用量已刷新");
          }
        } else if (!overwrite && this.login.status === "idle") {
          this.reauthTarget = undefined;
          this.showNotice("已取消更新重复账号");
        }
      } catch (error) {
        this.login = { status: "failed", message: String(error) };
      }
    },
    async rename(accountId: string, alias: string) {
      await invoke("rename_account", { accountId, alias });
      const account = this.accounts.find(a => a.id === accountId);
      if (account) account.alias = alias.trim() || undefined;
    },
    dismissReauth() {
      this.reauthTarget = undefined;
      this.reauthReady = undefined;
      if (this.login.status === "failed") this.login = { status: "idle" };
      if (this.error?.includes("目标账号")) this.error = undefined;
    },
    async switchTo(account: ManagedAccount) {
      if (account.isActive || this.switchingId) return;
      this.switchingId = account.id;
      this.error = undefined;
      try {
        this.applyDashboard(
          await invoke<DashboardState>("switch_account", { accountId: account.id }),
        );
        this.reauthTarget = undefined;
        this.reauthReady = undefined;
        return true;
      } catch (error) {
        const message = String(error);
        this.error = message;
        if (message.includes("请重新登录该账号以更新凭据") || message.includes("请重新添加该账号以更新凭据")) {
          this.reauthTarget = account;
        }
        return false;
      } finally {
        this.switchingId = undefined;
      }
    },
    async removeAccount(account: ManagedAccount) {
      if (account.isActive) {
        this.error = "请先切换到其他账号，再删除当前账号";
        return;
      }
      this.loading = true;
      this.error = undefined;
      try {
        this.applyDashboard(
          await invoke<DashboardState>("remove_account", { accountId: account.id }),
        );
      } catch (error) {
        this.error = String(error);
      } finally {
        this.loading = false;
      }
    },
  },
});
