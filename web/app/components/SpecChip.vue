<script setup lang="ts">
import { SPEC_STATUS_LABEL, SPEC_STATUS_TONE } from '~/utils/project'
import type { SpecStatus } from '~/utils/types'

// A keyed requirement's standing against the spec: as spec, varied by a ruling, open on a
// question, or held (the spec marks it Proposed). Held is drawn dashed, as held areas are.
defineProps<{ status: SpecStatus }>()
</script>

<template>
  <span class="tag" :class="SPEC_STATUS_TONE[status]" :data-spec-status="status">{{ SPEC_STATUS_LABEL[status] }}</span>
</template>

<style scoped>
.tag.held { background: transparent; border: 1px dashed var(--line-strong) }
</style>
