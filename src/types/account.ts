export interface QuotaWindow {
  limitId: string;
  usedPercent: number;
  remainingPercent: number;
  windowDurationMins: number;
  resetsAt?: number;
}

export interface ManagedAccount {
  id: string;
  email: string;
  alias?: string;
  planType?: string;
  isActive: boolean;
  credentialState: "valid" | "expired" | "missing";
  fiveHour?: QuotaWindow;
  weekly?: QuotaWindow;
  extraLimits: QuotaWindow[];
  lastUpdatedAt?: number;
  lastError?: string;
}

export interface DashboardState {
  accounts: ManagedAccount[];
  codexRunning: boolean;
  refreshedAt?: number;
}

export type LoginProgress =
  | { status: "idle" }
  | { status: "waiting"; userCode?: string; verificationUrl?: string; secondsLeft: number }
  | { status: "duplicate"; account: ManagedAccount }
  | { status: "completed"; account: ManagedAccount }
  | { status: "failed"; message: string };

export interface WindowPlacement {
  horizontal: "left" | "right";
  vertical: "up" | "down";
}

export type ProcessState = "running" | "stopped" | "switching" | "error";

export interface UserSettings {
  refreshIntervalMinutes: number | null;
  launchAtLogin: boolean;
  rememberPosition: boolean;
  browser: "default" | "chrome" | "edge";
  privateLogin: boolean;
  privacy: boolean;
  sortMode: "manual" | "five" | "week";
  accountOrder: string[];
  hoverMs: number;
  collapseMs: number;
  pinPanel: boolean;
  orbSize: number;
  opacity: number;
  lowQuota: number;
  guardianHalo: boolean;
  orbBreathing: "system" | "on" | "off";
  guardianPaused: boolean;
  continuation: string;
}
