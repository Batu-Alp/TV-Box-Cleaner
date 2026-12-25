<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { App } from "../api";
import { ask } from "../confirm";
import { formatBytes, formatTime } from "../format";
import { refreshApps, runAction, setInUse, store } from "../store";
import { s } from "../strings";

type Column = keyof typeof s.apps.columns;
type Filter = keyof typeof s.apps.filters;
const columns = Object.keys(s.apps.columns) as Column[];
const filters = Object.keys(s.apps.filters) as Filter[];

const search = ref("");
const filter = ref<Filter>("all");
const sortBy = ref<Column>("storage");
const descending = ref(true);

watch(
  () => store.link,
  (link) => {
    if (link === "connected" && !store.apps) void refreshApps();
  },
  { immediate: true },
);

function storageTotal(app: App): number | null {
  if (!app.storage) return null;
  return app.storage.appBytes + app.storage.dataBytes + app.storage.cacheBytes;
}

/** `null` is unknown, zero means not running. */
function memory(app: App): number | null {
  if (!store.memory) return null;
  const bytes = store.memory.bytes[app.package];
  if (bytes !== undefined) return bytes;
  // An enabled system app can run inside another process, so its absence proves nothing.
  return app.system && app.enabled !== false ? null : 0;
}

function sortValue(app: App): string | number | null {
  switch (sortBy.value) {
    case "name":
      return app.name;
    case "storage":
      return storageTotal(app);
    case "memory":
      return memory(app);
    case "enabled":
      return app.enabled === null ? null : Number(app.enabled);
    case "inUse":
      return Number(app.inUse);
  }
}

const rows = computed(() => {
  const term = search.value.trim().toLocaleLowerCase(s.locale);
  const matches = (store.apps ?? []).filter(
    (app) =>
      (filter.value === "all" || app.system === (filter.value === "system")) &&
      (app.name.toLocaleLowerCase(s.locale).includes(term) || app.package.toLowerCase().includes(term)),
  );
  const direction = descending.value ? -1 : 1;
  return matches
    .map((app) => ({ app, value: sortValue(app) }))
    .sort((a, b) => {
      // Unknown values stay at the bottom in both directions.
      if (a.value === null || b.value === null) {
        if (a.value !== b.value) return a.value === null ? 1 : -1;
      } else {
        const order =
          typeof a.value === "string"
            ? a.value.localeCompare(String(b.value), s.locale)
            : a.value - Number(b.value);
        if (order) return order * direction;
      }
      return a.app.name.localeCompare(b.app.name, s.locale);
    })
    .map((row) => row.app);
});

function sort(column: Column) {
  if (sortBy.value === column) descending.value = !descending.value;
  else {
    sortBy.value = column;
    descending.value = column !== "name";
  }
}

function ariaSort(column: Column) {
  if (sortBy.value !== column) return "none";
  return descending.value ? "descending" : "ascending";
}

function memoryText(app: App) {
  const bytes = memory(app);
  if (bytes === null) return store.memoryBusy ? s.apps.memoryLoading : s.common.unknown;
  return bytes ? formatBytes(bytes) : s.apps.notRunning;
}

const canAct = computed(() => store.link === "connected" && !store.running && !store.appsBusy);

/** The same rules are enforced again by the core before anything runs. */
function lockReason(app: App) {
  if (app.disableBlock) return app.disableBlock;
  return app.inUse ? "inUse" : null;
}

async function disable(app: App) {
  if (await ask(s.confirm.disable(app.name))) {
    await runAction({ kind: "disableApp", package: app.package });
  }
}

async function uninstall(app: App) {
  if (await ask({ ...s.confirm.uninstall(app.name), danger: true })) {
    const { package: name } = app;
    await runAction({ kind: "uninstall", package: name }, { kind: "uninstallAndLoseData", package: name });
  }
}

function storageTitle(app: App) {
  if (!app.storage) return undefined;
  const { appBytes, dataBytes, cacheBytes } = app.storage;
  return s.apps.storageParts(formatBytes(appBytes), formatBytes(dataBytes), formatBytes(cacheBytes));
}
</script>

<template>
  <header class="page-header">
    <div>
      <h2>{{ s.apps.title }}</h2>
      <p v-if="store.apps">
        {{ s.apps.subtitle(rows.length) }} · {{ s.common.readAt(formatTime(store.appsReadAtMs)) }}
      </p>
    </div>
    <button
      :disabled="store.link !== 'connected' || store.appsBusy || store.memoryBusy || !!store.running"
      @click="refreshApps"
    >
      {{ store.appsBusy || store.memoryBusy ? s.common.refreshing : s.common.refresh }}
    </button>
  </header>

  <p v-if="store.link !== 'connected'" class="alert">
    {{ store.link === "lost" ? s.connection.states.lost.title + ". " : "" }}{{ s.common.notConnected }}
  </p>
  <p v-else-if="!store.apps && store.appsBusy" class="note">{{ s.apps.loading }}</p>

  <template v-if="store.apps">
    <div class="toolbar">
      <input v-model="search" type="search" :placeholder="s.apps.search" :aria-label="s.apps.search" />
      <div class="segments">
        <button v-for="key in filters" :key="key" :aria-pressed="filter === key" @click="filter = key">
          {{ s.apps.filters[key] }}
        </button>
      </div>
    </div>
    <div class="card table-card">
      <table>
        <thead>
          <tr>
            <th v-for="column in columns" :key="column" :class="column" :aria-sort="ariaSort(column)">
              <button @click="sort(column)">
                {{ s.apps.columns[column] }}
                <span aria-hidden="true">{{ sortBy === column ? (descending ? "↓" : "↑") : "" }}</span>
              </button>
            </th>
            <th class="act">{{ s.apps.actions }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="app in rows" :key="app.package">
            <td class="name">
              <strong>{{ app.name }}</strong>
              <small v-if="app.name !== app.package">{{ app.package }}</small>
            </td>
            <td class="storage" :title="storageTitle(app)" :class="{ muted: !app.storage }">
              {{ app.storage ? formatBytes(storageTotal(app)!) : s.common.unknown }}
            </td>
            <td class="memory" :class="{ muted: !memory(app) }">{{ memoryText(app) }}</td>
            <td class="enabled">
              <span class="badge" :data-enabled="app.enabled">
                {{ app.enabled === null ? s.common.unknown : app.enabled ? s.apps.enabled : s.apps.disabled }}
              </span>
            </td>
            <td class="inUse">
              <input
                type="checkbox"
                role="switch"
                class="switch"
                :checked="app.inUse"
                :aria-label="`${app.name}: ${s.apps.columns.inUse}`"
                @change="setInUse(app, ($event.target as HTMLInputElement).checked)"
              />
            </td>
            <td class="act">
              <button
                v-if="app.enabled === false"
                :disabled="!canAct"
                @click="runAction({ kind: 'enableApp', package: app.package })"
              >
                {{ s.apps.enable }}
              </button>
              <button v-else-if="app.enabled && !lockReason(app)" :disabled="!canAct" @click="disable(app)">
                {{ s.apps.disable }}
              </button>
              <button
                v-if="!app.uninstallBlock && !app.inUse"
                class="danger"
                :disabled="!canAct"
                @click="uninstall(app)"
              >
                {{ s.apps.uninstall }}
              </button>
              <span v-if="app.enabled && lockReason(app)" class="muted" :title="s.errors[lockReason(app)!]">
                {{ lockReason(app) === "inUse" ? s.apps.locked.inUse : s.apps.locked.protected }}
              </span>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="!rows.length" class="note empty">{{ s.apps.empty }}</p>
    </div>
    <p class="note">{{ s.apps.storageNote }} {{ s.apps.memoryNote }}</p>
  </template>
</template>
