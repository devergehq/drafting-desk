<script setup lang="ts">
import { sectionLabel } from '~/utils/board'
import { STATUS_LABEL } from '~/utils/desk'
import type { ReviewItem } from '~/utils/review'
import { reasons } from '~/utils/whatChanged'

// One item in Review and confirm: what it is, where it lives, and its own Confirm. A disabled
// Confirm always says why. The slot holds why the item is here.
defineProps<{ item: ReviewItem, done: boolean, blocked: string, changed?: boolean, around?: (send: () => Promise<boolean>) => Promise<boolean> }>()
const emit = defineEmits<{ confirm: [], go: [] }>()
const s = useSession()
/** Why a sheet or decision was redrawn or replaced. A requirement's own reasons are in the slot. */
const why = (i: ReviewItem) => {
  const what = i.kind === 'Requirement' ? undefined : s.pkg.value?.what_changed?.[i.ref]
  return what ? reasons(what) : []
}
</script>

<template>
  <li v-shows="readOf(s.slug.value, [item])" class="row" :class="{ done }" :data-review-item="item.ref">
    <div class="what">
      <span class="mono ref">{{ item.ref }}</span>
      <span class="faint kind">{{ item.kind }}</span>
      <InlineText class="text" data-field="review-row" :text="item.text" />
    </div>
    <div class="where">
      <span class="tag" :class="item.status === 'needs_reconfirm' ? 'open' : ''">{{ STATUS_LABEL[item.status] }}</span>
      <button class="link" :data-review-go="item.ref" @click="emit('go')">{{ s.desk.value ? sectionLabel(s.desk.value, item.section) : item.section }} →</button>
      <span v-if="changed && !done" class="tag open" data-test="row-changed">Changed</span>
      <span v-if="done" class="tag ok">{{ item.change ? 'Answered' : 'Confirmed' }}</span>
      <template v-else-if="!item.change">
        <span v-if="blocked" class="blocked" :data-review-blocked="item.ref">{{ blocked }}</span>
        <button
          class="btn accept small" :disabled="!!blocked" :data-busy="s.busy.value || null" :title="blocked"
          :data-review-confirm="item.ref" v-signs:review-one="{ items: readOf(s.slug.value, [item]) }" @click="emit('confirm')"
        >✓ Confirm</button>
      </template>
    </div>
    <OtherChoice v-if="!done" :of="item.other" />
    <ItemChange v-if="item.change && !done" class="wide" :item="item.ref" :shown="item.change" :around="around" />
    <ChangedNote v-else-if="!done" :items="readOf(s.slug.value, [item])" />
    <p v-for="(r, i) in why(item)" :key="i" class="reason" data-test="review-reason">Changed because: <InlineText :text="r" /></p>
    <div v-if="$slots.default" class="why" data-test="review-why">
      <slot />
    </div>
  </li>
</template>

<style scoped>
.row { display: grid; gap: 6px; padding: 10px 16px; border-bottom: 1px solid var(--line) }
.row.done { opacity: .55 }
.what { display: flex; gap: 8px; align-items: baseline; min-width: 0 }
.ref { color: var(--agent); flex: none }
.kind { flex: none; font-size: 12px }
.text { min-width: 0 }
.where { display: flex; gap: 10px; align-items: center; flex-wrap: wrap }
.link { font: inherit; font-size: 12.5px; color: var(--agent); background: none; border: 0; padding: 0; cursor: pointer }
.link:hover { text-decoration: underline }
.small { padding: 3px 10px; font-size: 12px; margin-left: auto }
.blocked { margin-left: auto; font-size: 12.5px; color: var(--open) }
.blocked + .small { margin-left: 0 }
.reason { margin: 0; font-size: 13px; overflow-wrap: anywhere }
.why { padding: 8px 10px; background: var(--open-soft); border-radius: 8px; display: grid; gap: 6px; font-size: 13px }
</style>
