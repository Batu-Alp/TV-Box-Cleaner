<script setup lang="ts">
import type { Theme } from "../api";
import { setTheme, store } from "../store";
import { s } from "../strings";

const themes: Theme[] = ["system", "light", "dark"];
</script>

<template>
  <header class="page-header">
    <h2>{{ s.nav.settings }}</h2>
  </header>
  <section class="card rows">
    <div>
      <span>
        {{ s.theme.label }}
        <small>{{ s.theme.hint }}</small>
      </span>
      <span class="segments" role="group" :aria-label="s.theme.label">
        <button
          v-for="theme in themes"
          :key="theme"
          :aria-pressed="(store.settings?.theme ?? 'system') === theme"
          @click="setTheme(theme)"
        >
          {{ s.theme[theme] }}
        </button>
      </span>
    </div>
  </section>
</template>
