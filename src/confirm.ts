import { shallowRef } from "vue";

export interface Question {
  title: string;
  text: string;
  yes: string;
  danger?: boolean;
}

export const pending = shallowRef<(Question & { answer: (yes: boolean) => void }) | null>(null);

/** Shows the dialog and waits for the answer. */
export function ask(question: Question): Promise<boolean> {
  pending.value?.answer(false);
  return new Promise((resolve) => {
    pending.value = {
      ...question,
      answer(yes) {
        pending.value = null;
        resolve(yes);
      },
    };
  });
}
