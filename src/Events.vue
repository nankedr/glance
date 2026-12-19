<script setup lang="ts">
import { kinds } from "./api";
const events = defineModel<string[]>({ required: true });
</script>
<template>
  <label v-for="(text, k) in kinds" :key="k"
    ><input
      type="checkbox"
      v-model="events"
      :value="k"
      :disabled="events.length === 1 && events.includes(k)"
    />{{ text }}</label
  >
</template>
