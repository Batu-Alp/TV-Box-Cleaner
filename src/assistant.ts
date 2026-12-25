import { reactive } from "vue";
import { api, type AssistantEvent, type Confirmation, type Proposal } from "./api";
import { ask } from "./confirm";
import { errorKind, resultNotice, runAction, store } from "./store";
import { s } from "./strings";

export interface Card {
  type: "card";
  id: string;
  proposal: Proposal;
  state: "open" | "running" | "skipped" | "done";
  result: { text: string; good: boolean } | null;
}

type Entry = { type: "user" | "text"; text: string } | Card;

export const chat = reactive({
  entries: [] as Entry[],
  /** What the assistant is doing now, or empty. */
  progress: "",
  /** Why the assistant cannot be used at all. */
  unavailable: "",
  checking: false,
  error: "",
});

export async function checkAssistant() {
  chat.checking = true;
  try {
    await api.assistantReady();
    chat.unavailable = "";
  } catch (error) {
    chat.unavailable = s.errors[errorKind(error)];
  } finally {
    chat.checking = false;
  }
}

function onEvent(event: AssistantEvent) {
  if (event.type === "tool") {
    chat.progress = s.assistant.tools[event.name];
    return;
  }
  chat.progress = s.assistant.thinking;
  if (event.type === "text") chat.entries.push({ type: "text", text: event.text });
  else {
    const { id, proposal } = event;
    chat.entries.push({ type: "card", id, proposal, state: "open", result: null });
  }
}

/** Without a message the assistant inspects the box. */
export async function send(message: string | null) {
  if (chat.progress) return;
  chat.error = "";
  chat.progress = s.assistant.thinking;
  chat.entries.push({ type: "user", text: message ?? s.assistant.inspectMessage });
  try {
    await api.assistantSend(message, onEvent);
  } catch (error) {
    const kind = errorKind(error);
    if (kind === "signedOut" || kind === "claudeMissing") chat.unavailable = s.errors[kind];
    else chat.error = s.errors[kind];
  } finally {
    chat.progress = "";
  }
}

export async function reset() {
  await api.assistantReset();
  chat.entries = [];
  chat.error = "";
}

export async function approve(card: Card) {
  if (card.state !== "open" || store.running) return;
  const { action, appName } = card.proposal;
  let confirmation: Confirmation | null = null;
  // Approving a card is not enough for these two.
  if (action.kind === "reboot") {
    if (!(await ask(s.confirm.reboot))) return;
    confirmation = { kind: "reboot" };
  } else if (action.kind === "uninstall") {
    const question = s.confirm.uninstall(appName ?? action.package);
    if (!(await ask({ ...question, danger: true }))) return;
    confirmation = { kind: "uninstallAndLoseData", package: action.package };
  }
  if (store.running) return;
  card.state = "running";
  card.result = null;
  const record = await runAction(action, confirmation);
  if (record) {
    card.result = resultNotice(record);
    card.state = "done";
  } else {
    // Refused, so nothing happened and the card can be tried again.
    card.result = { text: store.error || s.errors.disconnected, good: false };
    card.state = "open";
  }
}
