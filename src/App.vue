<script setup lang="ts">
import { ref, computed, onMounted, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import {
  call,
  kinds,
  labels,
  time,
  type State,
  type Source,
  type Platform,
} from "./api";
import Events from "./Events.vue";
import Inbox from "./Inbox.vue";
import Backfill from "./Backfill.vue";
const pages = {
  home: "Glance",
  settings: "设置",
  manage: "订阅管理",
  add: "添加关注",
  interval: "同步间隔",
  youtubeKey: "YouTube API",
  backfill: "补拉历史更新",
};
const page = ref<keyof typeof pages>("home"),
  state = ref<State>(),
  message = ref(""),
  busy = ref(false),
  session = ref(0);
const apiKey = ref("");
const input = ref(""),
  previews = ref<
    {
      raw: string;
      source?: Source;
      events: string[];
      result?: string;
      added?: boolean;
    }[]
  >([]);
const platforms: Platform[] = ["github", "youtube"];
const plan = ref({
  github: { value: 1, unit: 60 },
  youtube: { value: 20, unit: 1 },
});
const removing = ref(""),
  draft = ref<Record<string, string[]>>({});
function minutes(p: Platform) {
  return plan.value[p].value * plan.value[p].unit;
}
function valid(p: Platform) {
  return (
    Number.isInteger(plan.value[p].value) &&
    minutes(p) > 0 &&
    minutes(p) <= 4294967295
  );
}
let statusVersion = 0;
async function reload() {
  const version = ++statusVersion;
  const snapshot = await call<State>("status");
  if (version === statusVersion) state.value = snapshot;
}
function go(p: typeof page.value) {
  message.value = "";
  apiKey.value = "";
  page.value = p;
  removing.value = "";
  if (p === "add") {
    input.value = "";
    previews.value = [];
  }
  if (p === "manage")
    draft.value = Object.fromEntries(
      state.value!.sources.map((s) => [s.id, [...s.events]]),
    );
  if (p === "interval")
    for (const key of platforms) {
      const n = state.value!.preferences.syncIntervalMinutes[key];
      const unit = n % 60 ? 1 : 60;
      plan.value[key] = { unit, value: n / unit };
    }
}
function back() {
  go(
    ["interval", "manage", "youtubeKey", "backfill"].includes(page.value)
      ? "settings"
      : "home",
  );
}
async function perform(task: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  message.value = "";
  try {
    await task();
    await reload();
  } catch (e) {
    message.value = String(e);
  } finally {
    busy.value = false;
  }
}
function refresh(id?: string) {
  perform(async () => {
    const errors = await call<string[]>("refresh", { id });
    message.value = errors.join("\n");
  });
}
function files(op: string) {
  perform(async () => {
    message.value = (await call<string[] | null>(op))?.join("\n") ?? "";
  });
}
function preview() {
  perform(async () => {
    previews.value = [];
    for (const raw of input.value
      .split("\n")
      .map((x) => x.trim())
      .filter(Boolean)) {
      try {
        const source = await call<Source>("preview", { url: raw });
        if (previews.value.some((r) => r.source?.id === source.id))
          throw "重复链接";
        previews.value.push({
          raw,
          source,
          events: source.platform === "github" ? Object.keys(kinds) : ["video"],
        });
      } catch (e) {
        previews.value.push({ raw, events: [], result: String(e) });
      }
    }
  });
}
function add() {
  perform(async () => {
    for (const row of previews.value) {
      if (!row.source || row.added || !row.events.length) continue;
      try {
        await call("add", { source: row.source, events: row.events });
        row.added = true;
      } catch (e) {
        row.result = String(e);
      }
    }
  });
}
function progress(id: string) {
  const s = state.value?.sources.find((s) => s.id === id);
  return s?.last
    ? "已关注，仅接收之后的更新"
    : s?.error
      ? "待重试 · " + s.error
      : "正在建立基线";
}
function updateKey(remove = false) {
  perform(async () => {
    await call("youtubeKey", { key: remove ? null : apiKey.value.trim() });
    go("settings");
    message.value = remove
      ? "已移除密钥，使用 RSS"
      : "连接成功，已保存到钥匙串";
  });
}
function save() {
  perform(async () => {
    await call("intervals", {
      github: minutes("github"),
      youtube: minutes("youtube"),
    });
    go("settings");
  });
}
function change(id: string, events?: string[]) {
  perform(async () => {
    await call("change", { id, events });
    removing.value = "";
    message.value = events ? "已保存事件设置" : "已移除关注，历史仍可查看";
  });
}
const warning = computed(() => {
  const sources = state.value?.sources ?? [];
  const quota = sources.find((s) => s.quota > Date.now() / 1000)?.quota;
  const failed = sources.filter((s) => s.failed).length;
  return [
    quota ? "GitHub 已降频，预计 " + time(quota) + " 再刷新" : "",
    failed ? failed + " 个来源更新失败" : "",
    sources.some((s) => s.gap) ? "部分更新可能缺失" : "",
  ]
    .filter(Boolean)
    .join(" · ");
});
watch(input, () => (previews.value = []));
onMounted(async () => {
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") call("hide");
  });
  await listen("changed", reload);
  await listen("opened", () => {
    session.value++;
    if (page.value !== "backfill") go("home");
    reload();
  });
  await reload();
});
</script>
<template>
  <template v-if="state">
    <header>
      <button
        v-if="page !== 'home'"
        @click="back"
        :disabled="page === 'backfill' && busy"
      >
        ‹
        {{
          ["interval", "manage", "youtubeKey", "backfill"].includes(page)
            ? "设置"
            : "返回"
        }}
      </button>
      <h1>{{ pages[page] }}</h1>
      <template v-if="page === 'home'">
        <span class="right count">{{ state.count }} 条未读</span>
        <button
          class="icon"
          :aria-label="busy ? '刷新中' : '刷新'"
          title="刷新"
          @click="refresh()"
          :disabled="busy"
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M13.5 6a5.7 5.7 0 1 0 0 4M13.5 2v4h-4" />
          </svg>
        </button>
        <button
          aria-label="添加关注"
          title="添加关注"
          class="icon"
          @click="go('add')"
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M2 8h12M8 2v12" />
          </svg>
        </button>
      </template>
    </header>
    <button v-if="message" class="notice" role="status" @click="message = ''">
      {{ message }}
    </button>
    <template v-if="page === 'home'">
      <button class="notice" v-if="warning" @click="go('manage')">
        {{ warning }} ›
      </button>
      <Inbox
        :session="session"
        :state="state"
        @settings="go('settings')"
        @add="go('add')"
        @error="message = $event"
      />
    </template>
    <main v-if="page === 'settings'" class="settings">
      <button @click="go('manage')">
        订阅管理 <span>{{ state.sources.length }}　›</span>
      </button>
      <button @click="go('backfill')" :disabled="busy">
        补拉历史更新 <span>›</span>
      </button>
      <button @click="go('interval')">同步间隔 <span>›</span></button>
      <button @click="go('youtubeKey')">
        YouTube API<span
          >{{
            state.youtubeKey === "api"
              ? "已配置"
              : state.youtubeKey === "locked"
                ? "钥匙串不可用"
                : "使用 RSS"
          }}　›</span
        >
      </button>
      <label
        >登录时启动<input
          type="checkbox"
          :checked="state.login"
          @click.prevent="
            perform(() => call('login', { enabled: !state!.login }))
          "
      /></label>
      <button @click="files('import')" :disabled="busy">导入 JSON…</button>
      <button @click="files('export')" :disabled="busy">导出 JSON…</button>
      <button @click="call('quit')">退出 Glance</button>
    </main>
    <Backfill
      v-if="page === 'backfill'"
      :sources="state.sources"
      :api="state.youtubeKey === 'api'"
      @done="go('home')"
      @running="busy = $event"
    />
    <template v-if="page === 'youtubeKey'">
      <main>
        <section>
          <label for="api-key">YouTube Data API v3 密钥</label>
          <input
            id="api-key"
            class="wide"
            type="password"
            autocomplete="off"
            spellcheck="false"
            v-model="apiKey"
            :disabled="busy"
            :placeholder="
              state.youtubeKey === 'api'
                ? '已保存，粘贴新密钥可替换'
                : '粘贴 API Key'
            "
          />
          <small
            >密钥仅保存在本机钥匙串，不随 JSON 导出。未配置或 API 请求失败时使用
            RSS。</small
          >
          <small v-if="state.youtubeKey === 'locked'"
            >无法读取钥匙串，当前使用 RSS。请解锁后重启 Glance。</small
          >
        </section>
      </main>
      <footer>
        <button
          v-if="state.youtubeKey === 'api'"
          :disabled="busy"
          @click="updateKey(true)"
        >
          移除密钥
        </button>
        <button
          class="right primary"
          :disabled="busy || !apiKey.trim()"
          @click="updateKey()"
        >
          {{ busy ? "测试中…" : "测试并保存" }}
        </button>
      </footer>
    </template>
    <template v-if="page === 'interval'">
      <main>
        <section v-for="p in platforms">
          <label
            >{{ labels[p] }}　每
            <input
              type="number"
              min="1"
              step="1"
              v-model="plan[p].value"
            /><select
              :aria-label="labels[p] + ' 时间单位'"
              v-model="plan[p].unit"
            >
              <option :value="60">小时</option>
              <option :value="1">分钟</option></select
            >同步一次</label
          >
          <small v-if="!valid(p)">请填写有效的正整数</small>
        </section>
      </main>
      <footer>
        <button class="right" @click="back">取消</button
        ><button
          class="primary"
          @click="save"
          :disabled="busy || !platforms.every(valid)"
        >
          保存
        </button>
      </footer>
    </template>
    <template v-if="page === 'add'">
      <main>
        <section>
          <textarea
            v-model="input"
            :disabled="busy"
            aria-label="关注链接"
            placeholder="粘贴 YouTube 频道或 GitHub 仓库链接，每行一个"
          ></textarea
          ><button @click="preview" :disabled="busy || !input.trim()">
            {{ busy ? "处理中…" : "识别链接" }}
          </button>
        </section>
        <section v-for="row in previews">
          <strong>{{ row.source?.name ?? row.raw }}</strong>
          <small v-if="row.source">{{ labels[row.source.platform] }}</small>
          <small v-if="row.result">{{ row.result }}</small>
          <small v-if="row.added">{{ progress(row.source!.id) }}</small>
          <div v-else-if="row.source?.platform === 'github'" class="actions">
            <Events v-model="row.events" />
          </div>
        </section>
      </main>
      <footer>
        <button
          class="primary right"
          :disabled="
            busy ||
            !previews.some((r) => r.source && !r.added && r.events.length)
          "
          @click="add"
        >
          确认关注
        </button>
      </footer>
    </template>
    <main v-if="page === 'manage'">
      <div class="empty" v-if="!state.sources.length">
        <button @click="go('add')">添加第一个关注</button>
      </div>
      <section v-for="s in state.sources" :key="s.id">
        <strong>{{ s.name }}</strong>
        <small>上次成功　{{ time(s.last) }}</small>
        <small
          >下次刷新　{{
            s.busy
              ? "同步中"
              : s.next > Date.now() / 1000
                ? time(s.next)
                : "即将刷新"
          }}</small
        >
        <small v-if="s.transport">上次来源　{{ s.transport }}</small>
        <small v-if="s.error">{{ s.error }}</small><small v-if="s.gap">{{
          s.gap
        }}</small>
        <div v-if="s.platform === 'github' && draft[s.id]" class="actions">
          <Events v-model="draft[s.id]" />
          <button
            v-if="draft[s.id].join() != s.events.join()"
            @click="change(s.id, draft[s.id])"
          >
            保存
          </button>
        </div>
        <div class="actions" v-if="removing === s.id">
          移除后历史仍可查看<button @click="removing = ''">取消</button
          ><button @click="change(s.id)">确认移除</button>
        </div>
        <div v-else class="actions">
          <button @click="refresh(s.id)" :disabled="busy">重试</button
          ><button class="right" @click="removing = s.id">移除关注</button>
        </div>
      </section>
    </main>
  </template>
</template>
