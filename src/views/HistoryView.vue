<script setup lang="ts">
import { computed, onMounted } from "vue";
import type { HistoryRecord, Snapshot } from "../api";
import { formatBytes, formatDateTime } from "../format";
import { describe, refreshHistory, store, undo } from "../store";
import { s } from "../strings";

onMounted(refreshHistory);

const records = computed(() => [...(store.history?.records ?? [])].reverse());
const locked = computed(() => store.link !== "connected" || store.running !== null);
const measures = [
  { key: "freeStorageBytes", label: s.history.storage },
  { key: "freeRamBytes", label: s.history.ram },
] as const;

function outcome(record: HistoryRecord) {
  return record.finished?.outcome ?? "pending";
}

function size(snapshot: Snapshot | undefined, key: keyof Snapshot) {
  const bytes = snapshot?.[key] ?? null;
  return bytes === null ? s.common.unknown : formatBytes(bytes);
}
</script>

<template>
  <header class="page-header">
    <div>
      <h2>{{ s.history.title }}</h2>
      <p>{{ s.history.subtitle }}</p>
    </div>
  </header>
  <p v-if="store.history?.unreadableLines" class="alert">
    {{ s.history.unreadable(store.history.unreadableLines) }}
  </p>
  <p v-if="store.history && !records.length" class="card note empty">{{ s.history.empty }}</p>
  <section v-if="records.length" class="card">
    <article v-for="record in records" :key="record.id" class="record">
      <div>
        <strong>{{ describe(record) }}</strong>
        <small>
          {{ formatDateTime(record.atMs) }}<template v-if="record.undoOf"> · {{ s.history.undone }}</template>
        </small>
        <p v-if="record.action.kind !== 'keepEnabled'" class="numbers">
          <template v-for="(measure, index) in measures" :key="measure.key">
            <template v-if="index"> · </template>
            {{ measure.label }}: {{ size(record.before, measure.key) }} →
            {{ size(record.finished?.after, measure.key) }}
          </template>
        </p>
      </div>
      <div class="side">
        <span class="badge" :data-outcome="outcome(record)">{{ s.history.outcomes[outcome(record)] }}</span>
        <button v-if="record.canUndo" :disabled="locked" @click="undo(record)">{{ s.history.undo }}</button>
        <small v-else-if="record.action.kind === 'clearCaches' || record.action.kind === 'uninstall'">
          {{ s.history.cannotUndo }}
        </small>
      </div>
    </article>
  </section>
</template>
