import { invoke } from "@tauri-apps/api/core";
export type Platform = "github" | "youtube";
export const labels = { youtube: "YouTube", github: "GitHub", "": "全部" };
export const kinds = {
  release: "正式发布",
  commit: "提交",
  merged_pr: "合入 PR",
};
export type Source = {
  id: string;
  platform: Platform;
  name: string;
  url: string;
};
export type Subscription = Source & {
  events: string[];
  last: number | null;
  next: number;
  quota: number;
  busy: boolean;
  transport: string | null;
  error: string | null;
  gap: string | null;
  failed: boolean;
};
export type State = {
  sources: Subscription[];
  preferences: {
    syncIntervalMinutes: Record<Platform, number>;
    unreadOnly: boolean;
  };
  youtubeKey: "rss" | "api" | "locked";
  login: boolean;
  count: number;
};
export type Entry = {
  id: number;
  platform: Platform;
  name: string;
  at: number;
  kind: string;
  sha: string;
  branch: string;
  unread: boolean;
  title: string;
  repo: string;
};
export function call<T = void>(op: string, fields: object = {}): Promise<T> {
  return invoke("run", { action: { op, ...fields } });
}
export function time(t: number | null) {
  return t
    ? new Date(t * 1000).toLocaleString("zh-CN", {
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      })
    : "尚未同步";
}
export function relative(t: number) {
  const mins = Math.floor((Date.now() / 1000 - t) / 60);
  return mins < 1
    ? "刚刚"
    : mins < 60
      ? mins + " 分钟前"
      : mins < 1440
        ? Math.floor(mins / 60) + " 小时前"
        : time(t);
}
