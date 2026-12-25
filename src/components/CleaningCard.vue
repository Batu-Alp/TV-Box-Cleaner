<script setup lang="ts">
import { computed } from "vue";
import type { AnimationValues } from "../api";
import { ask } from "../confirm";
import { runAction, store } from "../store";
import { s } from "../strings";

type Choice = keyof typeof s.actions.animationChoices;
const scales: Record<Choice, number> = { off: 0, fast: 0.5, normal: 1 };

const locked = computed(() => store.link !== "connected" || store.running !== null);
/** A value that was never set means the Android default, which is 1. */
const current = computed(() => {
  const values = store.animation?.map((value) => value ?? 1);
  if (!values) return null;
  return (Object.keys(scales) as Choice[]).find((key) => values.every((v) => v === scales[key])) ?? null;
});

async function clearCaches() {
  if (await ask(s.confirm.clearCaches)) await runAction({ kind: "clearCaches" });
}

async function reboot() {
  if (await ask(s.confirm.reboot)) await runAction({ kind: "reboot" }, { kind: "reboot" });
}

function setAnimation(choice: Choice) {
  if (choice === current.value) return;
  const scale = scales[choice];
  const values: AnimationValues = [scale, scale, scale];
  void runAction({ kind: "setAnimation", values });
}
</script>

<template>
  <section class="card rows">
    <h3>{{ s.actions.title }}</h3>
    <div>
      <span>
        {{ s.actions.clearCaches }}
        <small>{{ s.actions.clearCachesHint }}</small>
      </span>
      <button class="primary" :disabled="locked" @click="clearCaches">{{ s.confirm.clearCaches.yes }}</button>
    </div>
    <div>
      <span>
        {{ s.actions.animation }}
        <small>{{ s.actions.animationHint }}</small>
      </span>
      <span class="segments">
        <button
          v-for="(label, key) in s.actions.animationChoices"
          :key="key"
          :aria-pressed="current === key"
          :disabled="locked || !store.animation"
          @click="setAnimation(key)"
        >
          {{ label }}
        </button>
      </span>
    </div>
    <div>
      <span>
        {{ s.actions.reboot }}
        <small>{{ s.actions.rebootHint }}</small>
      </span>
      <button :disabled="locked" @click="reboot">{{ s.confirm.reboot.yes }}</button>
    </div>
  </section>
</template>
