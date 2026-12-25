<script setup lang="ts">
import { computed } from "vue";
import type { Proposal } from "../api";
import { approve, type Card } from "../assistant";
import { store } from "../store";
import { s } from "../strings";

const props = defineProps<{ card: Card }>();
const text = s.assistant.card;
const locked = computed(() => store.link !== "connected" || store.running !== null);

function title({ action, appName }: Proposal) {
  const name = s.history.attempts[action.kind](appName ?? "");
  if (action.kind !== "setAnimation") return name;
  const choices = s.actions.animationChoices;
  const label = { 0: choices.off, 0.5: choices.fast, 1: choices.normal }[action.values[0] ?? 1];
  return `${name}: ${label ?? s.common.unknown}`;
}
</script>

<template>
  <article class="card proposal">
    <small>{{ text.label }}</small>
    <h3>{{ title(props.card.proposal) }}</h3>
    <small v-if="'package' in props.card.proposal.action">{{ props.card.proposal.action.package }}</small>
    <dl>
      <dt>{{ text.reason }}</dt>
      <dd>{{ props.card.proposal.reason }}</dd>
      <dt>{{ text.effect }}</dt>
      <dd>{{ props.card.proposal.expectedEffect }}</dd>
      <dt>{{ text.risk }}</dt>
      <dd>
        <span class="badge" :data-risk="props.card.proposal.risk">
          {{ text.risks[props.card.proposal.risk] }}
        </span>
        {{ props.card.proposal.riskNote }}
      </dd>
    </dl>
    <p v-if="props.card.result" :class="props.card.result.good ? 'notice' : 'alert'" role="status">
      {{ props.card.result.text }}
    </p>
    <div v-if="props.card.state === 'open'" class="actions">
      <button class="primary" :disabled="locked" @click="approve(props.card)">{{ text.approve }}</button>
      <button @click="props.card.state = 'skipped'">{{ text.skip }}</button>
    </div>
    <p v-else-if="props.card.state !== 'done'" class="muted">
      {{ props.card.state === "running" ? text.running : text.skipped }}
    </p>
  </article>
</template>
