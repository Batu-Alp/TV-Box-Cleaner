<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { connect, saveConnection, store } from "../store";
import { s } from "../strings";

const editing = ref(false);
const host = ref("");
const port = ref(5555);
const adbPath = ref("");
const formError = ref("");

const state = computed(() => s.connection.states[store.link]);
const showForm = computed(() => editing.value || (store.settings !== null && !store.settings.host));
const canRetry = computed(() =>
  ["unreachable", "offline", "lost", "adbMissing"].includes(store.link),
);
const text = computed(() => {
  if (!store.device || store.link !== "connected") return state.value.text;
  const { model, androidVersion } = store.device;
  return [model, androidVersion && s.connection.android(androidVersion)].filter(Boolean).join(" · ");
});

function reset() {
  if (!store.settings) return;
  host.value = store.settings.host;
  port.value = store.settings.port;
  adbPath.value = store.settings.adbPath;
  formError.value = "";
}
watch(() => store.settings, reset, { immediate: true });

function cancel() {
  reset();
  editing.value = false;
}

async function submit() {
  const validPort = Number.isInteger(port.value) && port.value > 0 && port.value < 65536;
  formError.value = validPort
    ? await saveConnection(host.value, port.value, adbPath.value.trim())
    : s.errors.invalidAddress;
  if (!formError.value) editing.value = false;
}
</script>

<template>
  <section class="card connection" :data-state="store.link" :aria-label="s.connection.title">
    <div class="connection-row">
      <span class="dot" aria-hidden="true" />
      <div class="connection-text" aria-live="polite">
        <strong>{{ state.title }}</strong>
        <p v-if="text">{{ text }}</p>
      </div>
      <button v-if="canRetry && !showForm" class="primary" @click="connect()">
        {{ s.connection.retry }}
      </button>
      <button v-if="!showForm" @click="editing = true">{{ s.connection.edit }}</button>
    </div>
    <p v-if="store.link === 'connected' && store.device && !store.device.expectedModel" class="alert">
      {{ s.connection.wrongModel(store.device.model) }}
    </p>
    <form v-if="showForm" class="connection-form" @submit.prevent="submit">
      <label class="grow">
        <span>{{ s.connection.host }}</span>
        <input v-model="host" required spellcheck="false" autocomplete="off" />
        <small>{{ s.connection.hostHint }}</small>
      </label>
      <label class="port">
        <span>{{ s.connection.port }}</span>
        <input v-model.number="port" type="number" min="1" max="65535" required />
      </label>
      <label class="full">
        <span>{{ s.connection.adbPath }}</span>
        <input v-model="adbPath" required spellcheck="false" />
      </label>
      <p v-if="formError" class="alert full" role="alert">{{ formError }}</p>
      <div class="actions full">
        <button class="primary" type="submit" :disabled="store.link === 'connecting'">
          {{ store.link === "connecting" ? s.connection.connecting : s.connection.connect }}
        </button>
        <button v-if="editing" type="button" @click="cancel">{{ s.connection.cancel }}</button>
      </div>
    </form>
  </section>
</template>
