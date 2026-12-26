<script setup lang="ts">
import { wordDiff } from '~/utils/diff'
import { stepsLine } from '~/utils/review'
import type { AmendedCause } from '~/utils/types'

// A requirement's change since the last confirm: only the words that changed, each
// amendment named, and the full text a click away.
const props = defineProps<{ cause: AmendedCause }>()
const parts = computed(() => wordDiff(props.cause.previous_text, props.cause.new_text))
</script>

<template>
  <div class="cdiff" data-test="cause-diff">
    <p class="words" data-test="word-diff">
      <template v-for="(p, i) in parts" :key="i">
        <del v-if="p.op === 'del'">{{ p.text }}</del><ins v-else-if="p.op === 'add'">{{ p.text }}</ins><span v-else>{{ p.text }}</span>
      </template>
    </p>
    <p class="steps faint" data-test="amend-steps">{{ stepsLine(cause) }}</p>
    <details class="full" data-test="full-text">
      <summary>show full text</summary>
      <dl>
        <dt>Before</dt><dd>{{ cause.previous_text }}</dd>
        <dt>Now</dt><dd>{{ cause.new_text }}</dd>
      </dl>
    </details>
  </div>
</template>

<style scoped>
.cdiff { display: grid; gap: 4px }
.words { margin: 0; line-height: 1.55 }
.words del { color: var(--gap); text-decoration-color: var(--gap); background: var(--gap-soft); border-radius: 3px; padding: 0 3px }
.words ins { text-decoration: none; color: var(--accept); background: var(--accept-soft); border-radius: 3px; font-weight: 500; padding: 0 3px }
/* A removal and its replacement side by side stay two separate marks. */
.words del + ins { margin-left: 3px }
.steps { margin: 0; font-size: 12px }
.full summary { cursor: pointer; font-size: 12px; color: var(--agent); width: max-content }
.full dl { margin: 6px 0 0; display: grid; grid-template-columns: auto 1fr; gap: 4px 10px; font-size: 12.5px }
.full dt { color: var(--faint) }
.full dd { margin: 0 }
</style>
