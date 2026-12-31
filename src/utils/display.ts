import type { ManagedAccount, UserSettings } from "../types/account";

export function displayAccount(a: ManagedAccount, privacy: boolean): ManagedAccount {
  if (!privacy) return a;
  return { ...a, email: "", alias: "账号 · " + a.id.slice(-4), lastError: a.lastError ? "刷新失败" : undefined };
}
export function orderedAccounts(accounts: ManagedAccount[], settings: UserSettings) {
  const order = new Map(settings.accountOrder.map((id, i) => [id, i]));
  function score(a: ManagedAccount) {
    if (settings.sortMode === "five") return -(a.fiveHour?.remainingPercent ?? -1);
    if (settings.sortMode === "week") return -(a.weekly?.remainingPercent ?? -1);
    return order.get(a.id) ?? Number.MAX_SAFE_INTEGER;
  }
  return [...accounts].sort((a,b) => score(a) - score(b)).map(a => displayAccount(a,settings.privacy));
}
