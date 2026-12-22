<script setup lang="ts">
import { ref, computed, watch } from "vue";
import { call, labels, relative, time, type Entry, type State } from "./api";
const props = defineProps<{ state: State; session: number }>();
const emit = defineEmits<{ add: []; settings: []; error: [message: string] }>();
const filter = ref<keyof typeof labels>(""),
  unread = computed(() => props.state.preferences.unreadOnly),
  saving = ref(false),
  rows = ref<Entry[]>([]),
  more = ref(false),
  loading = ref(false),
  loaded = ref(false);
const expanded = ref(new Set<number>()),
  menu = ref<Entry>(),
  pending = ref(false);
let version = 0;
async function load(append = false) {
  const current = ++version;
  loading.value = true;
  try {
    const page = await call<Entry[]>("list", {
      platform: filter.value,
      unread: unread.value,
      offset: append
        ? rows.value.filter((r) => !unread.value || r.unread).length
        : 0,
    });
    if (current !== version) return;
    if (append) {
      const ids = new Set(rows.value.map((r) => r.id));
      rows.value.push(...page.filter((r) => !ids.has(r.id)));
    } else {
      rows.value = page;
      expanded.value.clear();
      pending.value = false;
    }
    more.value = page.length === 100;
    loaded.value = true;
  } catch (error) {
    if (current === version) emit("error", String(error));
  } finally {
    if (current === version) loading.value = false;
  }
}
// Reopening refreshes the existing inbox without discarding its visible rows.
watch(
  () => props.session,
  () => {
    menu.value = undefined;
    if (filter.value) {
      filter.value = "";
    } else {
      load();
    }
  },
);
watch(
  [filter, unread],
  () => {
    loaded.value = false;
    load();
  },
  { immediate: true },
);
watch(
  () => props.state.count,
  (count, old) => {
    if (count > old) {
      if (!rows.value.length) load();
      else pending.value = true;
    }
  },
);
const groups = computed(() => {
  const groups: Entry[][] = [];
  for (const r of rows.value) {
    const last = groups.at(-1)?.[0];
    if (
      last &&
      last.kind === "commit" &&
      r.kind === "commit" &&
      last.repo === r.repo &&
      last.branch === r.branch &&
      last.at - r.at <= 300
    )
      groups.at(-1)!.push(r);
    else groups.push([r]);
  }
  return groups;
});
async function act(row: Entry, operation: "mark" | "open", commit = false) {
  menu.value = undefined;
  try {
    if (operation === "open") await call("open", { id: row.id, commit });
    else await call("mark", { id: row.id, read: row.unread });
    row.unread = operation === "mark" && !row.unread;
  } catch (e) {
    emit("error", String(e));
  }
}
async function setUnread(enabled: boolean) {
  saving.value = true;
  try {
    await call("unreadOnly", { enabled });
  } catch (e) {
    emit("error", String(e));
  } finally {
    saving.value = false;
  }
}
async function all() {
  await call("all", { platform: filter.value });
  await load();
}
function toggle(id: number) {
  if (expanded.value.has(id)) expanded.value.delete(id);
  else expanded.value.add(id);
}
const last = computed(() =>
  Math.max(0, ...props.state.sources.map((s) => s.last ?? 0)),
);
</script>
<template>
  <nav aria-label="平台筛选">
    <button
      v-for="k in ['', 'youtube', 'github'] as const"
      :aria-pressed="filter === k"
      @click="filter = k"
    >
      <span class="platform" aria-hidden="true">
        <svg v-if="k === 'youtube'" viewBox="0 0 20 20">
          <path
            fill-rule="evenodd"
            d="M1 10C1 3.5 1 3.5 10 3.5S19 3.5 19 10 19 16.5 10 16.5 1 16.5 1 10ZM8 7v6l5-3Z"
          />
        </svg>
        <svg v-else-if="k === 'github'" viewBox="0 0 20 20">
          <path
            d="M5 2.5 8 4a12 12 0 0 1 4 0l3-1.5q1 1.8.6 3.6Q17 7.5 17 9q0 4.5-5.4 5.1.9.8.9 1.9v2h-5v-1.4Q4 17.4 3 15q-.4-1-1.6-1.5 1.6-.8 3 1 1 1.3 3.2.5l.8-.9Q3 13.5 3 9q0-1.5 1.4-2.9Q4 4.3 5 2.5Z"
          />
        </svg>
        <svg v-else viewBox="0 0 20 20">
          <rect
            v-for="(x, i) in [2, 11, 2, 11]"
            :key="i"
            :x="x"
            :y="i < 2 ? 2 : 11"
            width="7"
            height="7"
            rx="2"
          />
        </svg>
      </span>
      {{ labels[k] }}
    </button>
  </nav>
  <button v-if="pending" class="notice" @click="load()">
    有新更新，点击加载
  </button>
  <main @click="menu = undefined">
    <div class="empty" v-if="loaded && !rows.length">
      <template v-if="filter"
        ><strong>该平台暂无更新</strong
        ><button @click="filter = ''">查看全部平台</button></template
      >
      <template v-else-if="!state.sources.length && unread"
        ><button class="primary" @click="emit('add')">
          ＋ 添加第一个关注
        </button></template
      >
      <template v-else
        ><strong>{{ unread ? "暂无新更新" : "暂无历史记录" }}</strong
        ><small>上次刷新 · {{ time(last) }}</small
        ><button v-if="unread" :disabled="saving" @click="setUnread(false)">
          查看历史
        </button></template
      >
    </div>
    <article v-for="g in groups" :key="g[0].id">
      <button
        class="entry"
        v-if="g.length > 1"
        @click="toggle(g[0].id)"
        :aria-expanded="expanded.has(g[0].id)"
      >
        <i :class="{ dot: g.some((e) => e.unread) }"></i
        ><span
          ><small
            >{{ g[0].name }} · GitHub
            <time>{{ relative(g[0].at) }}</time></small
          >
          {{ g[0].branch }} 分支 · {{ g.length }} 条提交 ·
          {{ g.filter((r) => r.unread).length }} 条未读</span
        >{{ expanded.has(g[0].id) ? "⌄" : "›" }}
      </button>
      <template v-if="g.length === 1 || expanded.has(g[0].id)">
        <div v-for="r in g" :key="r.id" :class="{ child: g.length > 1 }">
          <button
            class="entry"
            :class="{ read: !r.unread }"
            :title="r.title"
            @click="act(r, 'open')"
            @contextmenu.prevent.stop="menu = r"
            @keydown.shift.f10.prevent="menu = r"
          >
            <i
              :class="{ dot: r.unread }"
              :aria-label="r.unread ? '未读' : '已读'"
              role="img"
            ></i>
            <span
              ><small
                >{{
                  g.length > 1
                    ? r.sha.slice(0, 7)
                    : r.name + " · " + labels[r.platform]
                }}<time>{{ relative(r.at) }}</time></small
              ><b>{{ r.title }}</b></span
            >
          </button>
          <div class="actions" v-if="menu === r">
            <button @click="act(r, 'mark')">
              标为{{ r.unread ? "已读" : "未读" }}</button
            ><button
              v-if="r.kind === 'merged_pr' && r.sha"
              @click="act(r, 'open', true)"
            >
              打开对应提交
            </button>
          </div>
        </div></template
      >
    </article>
    <button class="wide" v-if="more" :disabled="loading" @click="load(true)">
      加载更多
    </button>
  </main>
  <footer>
    <button @click="emit('settings')">设置</button
    ><label
      ><input
        class="unread-filter"
        type="checkbox"
        :checked="unread"
        :disabled="saving"
        @click.prevent="setUnread(!unread)"
      />仅看未读</label
    ><button
      class="right"
      :title="'将' + labels[filter] + '已有更新标为已读'"
      @click="all"
    >
      全部已读
    </button>
  </footer>
</template>

<style scoped>
.unread-filter {
  appearance: none;
  width: 14px;
  height: 14px;
  border: 1px solid var(--quiet);
  border-radius: 4px;
  display: grid;
  place-items: center;
}
.unread-filter:checked {
  border-color: var(--accent);
  background: var(--accent);
}
.unread-filter:checked::before {
  content: "";
  width: 4px;
  height: 8px;
  border: solid white;
  border-width: 0 2px 2px 0;
  transform: translateY(-1px) rotate(45deg);
}
.unread-filter:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
</style>
