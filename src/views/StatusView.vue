<script setup lang="ts">
import { onMounted, onUnmounted } from "vue";
import CleaningCard from "../components/CleaningCard.vue";
import ConnectionCard from "../components/ConnectionCard.vue";
import ReturnedApps from "../components/ReturnedApps.vue";
import UsageCard from "../components/UsageCard.vue";
import { formatTime } from "../format";
import { refreshDetails, refreshStatus, store } from "../store";
import { s } from "../strings";

// Also notices by itself when the box is unplugged.
const AUTO_REFRESH_MS = 30_000;
let timer: number | undefined;
onMounted(() => {
  timer = window.setInterval(() => {
    if (store.link === "connected") void refreshStatus();
  }, AUTO_REFRESH_MS);
});
onUnmounted(() => window.clearInterval(timer));

function refresh() {
  void refreshStatus();
  void refreshDetails();
}
</script>

<template>
  <header class="page-header">
    <div>
      <h2>{{ s.status.title }}</h2>
      <p>{{ s.status.subtitle }}</p>
    </div>
    <button :disabled="store.link !== 'connected' || store.statusBusy || !!store.running" @click="refresh">
      {{ store.statusBusy ? s.common.refreshing : s.common.refresh }}
    </button>
  </header>
  <ConnectionCard />
  <p v-if="store.link === 'connected' && store.returnedCheckFailed" class="alert">
    {{ s.returned.checkFailed }}
  </p>
  <ReturnedApps v-if="store.returned.length" />
  <template v-if="store.status">
    <div class="usage-grid" :class="{ stale: store.link !== 'connected' }">
      <UsageCard :title="s.status.storage" :hint="s.status.storageHint" :usage="store.status.storage" />
      <UsageCard :title="s.status.ram" :hint="s.status.ramHint" :usage="store.status.ram" />
      <UsageCard
        :title="s.status.swap"
        :hint="s.status.swapHint"
        :usage="store.status.swap"
        :empty-text="s.status.swapOff"
      />
    </div>
    <p class="note">{{ s.common.readAt(formatTime(store.status.readAtMs)) }}</p>
    <CleaningCard />
  </template>
</template>
