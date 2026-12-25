<script setup lang="ts">
import type { Language, Theme } from "../api";
import { setLanguage, setTheme, store } from "../store";
import { s } from "../strings";

const themes: Theme[] = ["light", "dark"];
/** Each language is written in itself, so it can always be found. */
const languages: Record<Language, string> = { tr: "Türkçe", en: "English" };
</script>

<template>
  <header class="page-header">
    <h2>{{ s.nav.settings }}</h2>
  </header>
  <section class="card rows">
    <div>
      <span>{{ s.theme.label }}</span>
      <span class="segments" role="group" :aria-label="s.theme.label">
        <button
          v-for="theme in themes"
          :key="theme"
          :aria-pressed="store.settings?.theme === theme"
          @click="setTheme(theme)"
        >
          {{ s.theme[theme] }}
        </button>
      </span>
    </div>
    <div>
      <span>
        {{ s.language.label }}
        <small>{{ s.language.hint }}</small>
      </span>
      <span class="segments" role="group" :aria-label="s.language.label">
        <button
          v-for="(name, language) in languages"
          :key="language"
          :lang="language"
          :aria-pressed="store.settings?.language === language"
          @click="setLanguage(language)"
        >
          {{ name }}
        </button>
      </span>
    </div>
  </section>
</template>
