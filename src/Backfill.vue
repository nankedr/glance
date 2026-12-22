<script setup lang="ts">
import { computed, ref } from "vue";
import { call, type Source } from "./api";

const props = defineProps<{ sources: Source[]; api: boolean }>();
const emit = defineEmits<{ done: []; running: [boolean] }>();
const channels = computed(() =>
  props.sources
    .filter((s) => s.platform === "youtube")
    .sort((a, b) => a.name.localeCompare(b.name)),
);
const days = ref(3);
const selected = ref(channels.value.map((s) => s.id));
const all = computed(() =>
  channels.value.every((s) => selected.value.includes(s.id)),
);
const running = ref(false);
const progress = ref("");
const report = ref<{
  added: number;
  failed: string[];
  warnings: string[];
} | null>(null);

async function start() {
  if (running.value) return;
  const jobs = channels.value.filter((s) => selected.value.includes(s.id));
  const result = { added: 0, failed: [] as string[], warnings: [] as string[] };
  running.value = true;
  emit("running", true);
  try {
    for (const [i, s] of jobs.entries()) {
      progress.value = `${i + 1} / ${jobs.length} · ${s.name}`;
      try {
        const { added, warning } = await call<{
          added: number;
          warning: string | null;
        }>("backfill", { id: s.id, days: days.value });
        result.added += added;
        if (warning) result.warnings.push(s.name + " · " + warning);
      } catch (error) {
        result.failed.push(s.name + " · " + String(error));
      }
    }
    report.value = result;
  } finally {
    running.value = false;
    emit("running", false);
  }
}
</script>
<template>
  <main v-if="report" role="status">
    <section>
      <strong>新增 {{ report.added }} 条未读</strong>
      <small
        >共选择 {{ selected.length }} 个频道，{{
          report.failed.length
        }}
        个失败</small
      >
    </section>
    <section v-if="report.failed.length">
      <strong>补拉失败</strong>
      <small v-for="item in report.failed" :key="item">{{ item }}</small>
    </section>
    <section v-if="report.warnings.length">
      <strong>可能有遗漏</strong>
      <small v-for="item in report.warnings" :key="item">{{ item }}</small>
    </section>
  </main>
  <main v-else-if="running" class="empty" role="status">
    <strong>正在补拉最近 {{ days }} 天的更新</strong>
    <small>{{ progress }}</small>
  </main>
  <main v-else-if="!channels.length" class="empty">请先关注 YouTube 频道</main>
  <main v-else>
    <section>
      <label
        >时间范围
        <select class="right" v-model="days">
          <option v-for="n in [1, 3, 7, 14]" :key="n" :value="n">
            最近 {{ n }} 天
          </option>
        </select>
      </label>
      <small
        >包含关注前发布的视频。仅将缺失内容加入未读，保留已有记录的阅读状态。</small
      >
      <small v-if="!api">当前仅能补拉 RSS 中仍可见的视频。</small>
    </section>
    <section>
      <label class="channel"
        ><input
          type="checkbox"
          :checked="all"
          :indeterminate="!all && selected.length > 0"
          @change="selected = all ? [] : channels.map((s) => s.id)"
        /><strong>全部 YouTube 频道</strong
        ><span class="right"
          >{{ selected.length }} / {{ channels.length }}</span
        ></label
      >
      <label class="channel" v-for="channel in channels" :key="channel.id">
        <input type="checkbox" v-model="selected" :value="channel.id" />{{
          channel.name
        }}
      </label>
    </section>
  </main>
  <footer v-if="!running">
    <template v-if="report">
      <button @click="report = null">重新选择</button>
      <button class="right primary" @click="emit('done')">查看收件箱</button>
    </template>
    <button
      v-else
      class="right primary"
      :disabled="!selected.length"
      @click="start"
    >
      开始补拉
    </button>
  </footer>
</template>
<style scoped>
.channel {
  padding: 5px 0;
}
.channel span {
  color: var(--quiet);
}
</style>
