<script setup lang="ts">
import { safeUrl } from '~/utils/project'
import type { CameIn } from '~/utils/types'

// How a ruling or the answer to a project's question came in. One that an agent brought in is
// never shown like one the user gave here; its source is a link, or it is said that none was given.
defineProps<{ of: CameIn | undefined, url: string | null }>()
</script>

<template>
  <span v-if="of" class="in" :data-came-in="of.by">
    <template v-if="of.by === 'agent'">
      <span class="tag agent">brought in by an agent</span>
      <span class="faint small"><template v-if="of.mac_name">on {{ of.mac_name }} · </template><a v-if="safeUrl(url)" :href="safeUrl(url)!" target="_blank" rel="noopener noreferrer" class="alink">source</a><template v-else>no source given</template></span>
    </template>
    <span v-else class="faint small">{{ of.by === 'page' ? 'answered on the page' : 'not recorded how it came in' }}</span>
  </span>
</template>

<style scoped>
.in { display: inline-flex; flex-wrap: wrap; align-items: baseline; gap: 2px 6px }
.small { font-size: 12px }
.agent { white-space: nowrap }
</style>
