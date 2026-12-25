<script setup lang="ts">
import { ref, watch } from "vue";
import { pending } from "../confirm";
import { s } from "../strings";

const dialog = ref<HTMLDialogElement>();
watch(
  pending,
  (question) => {
    if (question && !dialog.value?.open) dialog.value?.showModal();
    else if (!question) dialog.value?.close();
  },
  { flush: "post" },
);
</script>

<template>
  <dialog ref="dialog" aria-labelledby="confirm-title" @cancel.prevent="pending?.answer(false)">
    <template v-if="pending">
      <h2 id="confirm-title">{{ pending.title }}</h2>
      <p>{{ pending.text }}</p>
      <div class="actions">
        <button autofocus @click="pending.answer(false)">{{ s.common.cancel }}</button>
        <button class="primary" :class="{ danger: pending.danger }" @click="pending.answer(true)">
          {{ pending.yes }}
        </button>
      </div>
    </template>
  </dialog>
</template>
