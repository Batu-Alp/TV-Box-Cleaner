<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { api } from "../api";
import { chat, checkAssistant, reset, send } from "../assistant";
import ProposalCard from "../components/ProposalCard.vue";
import { store } from "../store";
import { s } from "../strings";

const message = ref("");
const end = ref<HTMLElement>();
const blocked = computed(
  () => store.link !== "connected" || !!chat.unavailable || chat.checking || !!chat.progress,
);

onMounted(checkAssistant);
watch(
  () => [chat.entries.length, chat.progress],
  async () => {
    await nextTick();
    end.value?.scrollIntoView({ block: "end" });
  },
);

function submit() {
  const text = message.value.trim();
  if (!text || blocked.value) return;
  message.value = "";
  void send(text);
}
</script>

<template>
  <header class="page-header">
    <div>
      <h2>{{ s.assistant.title }}</h2>
      <p>{{ s.assistant.subtitle }}</p>
    </div>
    <div class="actions">
      <button v-if="chat.entries.length" :disabled="!!chat.progress" @click="reset">
        {{ s.assistant.reset }}
      </button>
      <button class="primary" :disabled="blocked" @click="send(null)">{{ s.assistant.inspect }}</button>
    </div>
  </header>
  <p v-if="chat.unavailable" class="alert" role="alert">
    {{ chat.unavailable }}
    <button :disabled="chat.checking" @click="checkAssistant">{{ s.assistant.checkAgain }}</button>
  </p>
  <p v-else-if="store.link !== 'connected'" class="alert">{{ s.common.notConnected }}</p>

  <div class="chat" aria-live="polite">
    <p v-if="!chat.entries.length" class="card note empty">{{ s.assistant.empty }}</p>
    <template v-for="(entry, index) in chat.entries" :key="index">
      <ProposalCard v-if="entry.type === 'card'" :card="entry" />
      <p v-else class="bubble" :data-from="entry.type">{{ entry.text }}</p>
    </template>
    <p v-if="chat.progress" class="progress">
      <span class="dot" aria-hidden="true" />{{ chat.progress }}
      <button @click="api.assistantStop()">{{ s.assistant.stop }}</button>
    </p>
    <p v-if="chat.error" class="alert" role="alert">{{ chat.error }}</p>
    <div ref="end" class="chat-end" />
  </div>

  <form class="composer" @submit.prevent="submit">
    <textarea
      v-model="message"
      rows="2"
      maxlength="4000"
      :placeholder="s.assistant.placeholder"
      :aria-label="s.assistant.placeholder"
      @keydown.enter.exact.prevent="submit"
    />
    <button class="primary" type="submit" :disabled="blocked || !message.trim()">
      {{ s.assistant.send }}
    </button>
    <small>{{ s.assistant.privacy }}</small>
  </form>
</template>
