<script setup lang="ts">
import { computed } from "vue";
import { runAction, store } from "../store";
import { s } from "../strings";

const locked = computed(() => store.link !== "connected" || store.running !== null);
</script>

<template>
  <section class="card rows returned">
    <h3>{{ s.returned.title }}</h3>
    <p>{{ s.returned.text }}</p>
    <div v-for="app in store.returned" :key="app.package">
      <strong>{{ app.name }}</strong>
      <span class="actions">
        <button :disabled="locked" @click="runAction({ kind: 'keepEnabled', package: app.package })">
          {{ s.returned.keep }}
        </button>
        <button
          class="primary"
          :disabled="locked"
          @click="runAction({ kind: 'disableApp', package: app.package })"
        >
          {{ s.returned.disable }}
        </button>
      </span>
    </div>
  </section>
</template>
