<script setup lang="ts">
import { isIssue, ticketTone } from '~/utils/linear'
import { plainText } from '~/utils/markdown'
import { safeUrl, whoText } from '~/utils/project'
import type { LinearLink } from '~/utils/types'

// What one link points at: its id (opening Linear), the state, title, assignee and milestone
// it had when last read, and where this desk's own question or ruling stands.
defineProps<{ link: LinearLink }>()
const REGISTER_TONE: Record<string, string> = { decided: 'ok', answered: 'ok', raised: 'open', draft: 'open' }
</script>

<template>
  <span class="line">
    <a v-if="link.ticket && safeUrl(link.ticket.url)" :href="safeUrl(link.ticket.url)!" target="_blank" rel="noopener noreferrer" class="mono alink">{{ link.linear }}</a>
    <span v-else class="mono">{{ link.linear }}</span>
    <span v-if="link.ticket" class="tag" :class="ticketTone(link.ticket.state_type)" data-test="ticket-state">{{ link.ticket.state }}</span>
    <span v-else-if="isIssue(link.linear)" class="tag open" data-test="ticket-state">state not read</span>
    <span v-else-if="link.kind" class="tag">{{ link.kind }}</span>
    <span v-if="link.register" class="tag" :class="REGISTER_TONE[link.register.state] ?? ''" :title="`This desk's own record${link.register.who ? `: ${whoText(link.register.who, link.register.by_agent ? { by: 'agent' } : undefined)}` : ''}`">desk: {{ link.register.state }}</span>
  </span>
  <span v-if="link.ticket" class="tt">{{ plainText(link.ticket.title) }}</span>
  <span v-if="link.ticket" class="faint who">{{ link.ticket.assignee ?? 'Unassigned' }} · {{ link.ticket.milestone ?? 'no milestone' }}</span>
</template>

<style scoped>
.line { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; font-size: 13px }
.tt { font-size: 13.5px }
.who { font-size: 12.5px }
.alink { color: var(--agent); text-decoration: none }
.alink:hover { text-decoration: underline }
</style>
