<script setup lang="ts">
import { STATUS_LABEL } from '~/utils/desk'
import type { Status } from '~/utils/types'

defineProps<{ status: Status }>()
const TONE: Record<Status, string> = { proposed: 'open', needs_reconfirm: 'open', confirmed: 'ok', superseded: '', withdrawn: '' }
</script>

<template>
  <span class="tag" :class="TONE[status]" :data-status="status">{{ STATUS_LABEL[status] }}</span>
</template>
