<script setup lang="ts">
import { onMounted, ref } from "vue";
import type { Theme } from "./api";
import { setTheme, start, store } from "./store";
import { s } from "./strings";
import AppsView from "./views/AppsView.vue";
import StatusView from "./views/StatusView.vue";

const views = { status: StatusView, apps: AppsView };
type View = keyof typeof views;
const view = ref<View>("status");
const themes: Theme[] = ["system", "light", "dark"];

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
        v-for="(_, key) in views"
        :key="key"
        class="nav-item"
        :aria-current="view === key ? 'page' : undefined"
        @click="view = key"
      >
        {{ s.nav[key] }}
      </button>
    </nav>
    <label class="theme">
      <span>{{ s.theme.label }}</span>
      <select
        :value="store.settings?.theme ?? 'system'"
        @change="setTheme(($event.target as HTMLSelectElement).value as Theme)"
      >
        <option v-for="theme in themes" :key="theme" :value="theme">{{ s.theme[theme] }}</option>
      </select>
    </label>
  </aside>
  <main>
    <p v-if="store.error" class="alert" role="alert">{{ store.error }}</p>
    <component :is="views[view]" />
  </main>
</template>
