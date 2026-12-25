<script setup lang="ts">
import { onMounted, ref } from "vue";
import { start, store } from "./store";
import { s } from "./strings";
import ConfirmDialog from "./components/ConfirmDialog.vue";
import AppsView from "./views/AppsView.vue";
import AssistantView from "./views/AssistantView.vue";
import HistoryView from "./views/HistoryView.vue";
import SettingsView from "./views/SettingsView.vue";
import StatusView from "./views/StatusView.vue";

const mainViews = { status: StatusView, apps: AppsView, assistant: AssistantView, history: HistoryView };
const views = { ...mainViews, settings: SettingsView };
type View = keyof typeof views;
const view = ref<View>("status");

onMounted(async () => {
  try {
    await start();
  } catch {
    store.error = s.errors.failed;
  }
});
</script>

<template>
  <aside class="sidebar">
    <h1 class="brand">{{ s.appName }}</h1>
    <nav>
      <button
        v-for="(_, key) in mainViews"
        :key="key"
        class="nav-item"
        :aria-current="view === key ? 'page' : undefined"
        @click="view = key"
      >
        {{ s.nav[key] }}
      </button>
    </nav>
    <button
      class="nav-item settings-item"
      :aria-current="view === 'settings' ? 'page' : undefined"
      @click="view = 'settings'"
    >
      <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" aria-hidden="true">
        <circle cx="12" cy="12" r="6.5" stroke-width="2" />
        <circle cx="12" cy="12" r="9" stroke-width="3" stroke-dasharray="3.5 3.57" />
        <circle cx="12" cy="12" r="2" stroke-width="2" />
      </svg>
      {{ s.nav.settings }}
    </button>
  </aside>
  <main>
    <p v-if="store.error" class="alert" role="alert">{{ store.error }}</p>
    <p v-if="store.running" class="notice" role="status">
      {{ store.running === "reboot" ? s.actions.rebooting : s.actions.running }}
    </p>
    <p v-else-if="store.notice" :class="store.notice.good ? 'notice' : 'alert'" role="status">
      {{ store.notice.text }}
      <button @click="store.notice = null">{{ s.common.dismiss }}</button>
    </p>
    <component :is="views[view]" />
  </main>
  <ConfirmDialog />
</template>
