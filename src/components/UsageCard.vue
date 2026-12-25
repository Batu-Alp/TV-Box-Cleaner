<script setup lang="ts">
import { computed } from "vue";
import type { Usage } from "../api";
import { formatBytes } from "../format";
import { s } from "../strings";

const props = defineProps<{ title: string; hint: string; usage: Usage | null; emptyText?: string }>();

const percent = computed(() =>
  props.usage?.totalBytes ? Math.round((props.usage.usedBytes / props.usage.totalBytes) * 100) : null,
);
const level = computed(() => ((percent.value ?? 0) >= 90 ? "high" : "normal"));
</script>

<template>
  <section class="card usage">
    <h3>{{ title }}</h3>
    <template v-if="usage && percent !== null">
      <p class="figure">{{ s.status.free(formatBytes(usage.freeBytes)) }}</p>
      <div
        class="meter"
        role="meter"
        :aria-label="title"
        :aria-valuenow="percent"
        aria-valuemin="0"
        aria-valuemax="100"
      >
        <span :data-level="level" :style="{ width: `${percent}%` }" />
      </div>
      <p>{{ s.status.used(formatBytes(usage.usedBytes), formatBytes(usage.totalBytes)) }}</p>
    </template>
    <p v-else class="figure muted">{{ usage ? emptyText : s.common.unknown }}</p>
    <small>{{ hint }}</small>
  </section>
</template>
