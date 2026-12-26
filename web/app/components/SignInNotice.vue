<script setup lang="ts">
// What became of a sign-in link that was opened on this page. It lies over the page, so
// nothing on it moves or is lost.
const { linkNotice } = useSignIn()
/** Every second part is a command: the server writes those between backticks. */
const parts = computed(() => (linkNotice.value ?? '').split('`'))
</script>

<template>
  <!-- Always there, so that a screen reader announces what appears in it. -->
  <div class="hold" aria-live="polite">
    <p v-if="linkNotice" class="link-notice" data-test="sign-in-notice">
      <span><template v-for="(p, i) in parts" :key="i"><code v-if="i % 2">{{ p }}</code><template v-else>{{ p }}</template></template></span>
      <button type="button" class="btn small" @click="linkNotice = null">Close</button>
    </p>
  </div>
</template>

<style scoped>
.hold { position: fixed; top: calc(var(--top) + 12px); left: 0; right: 0; z-index: 40; display: flex; justify-content: center; padding: 0 14px; pointer-events: none }
.link-notice { pointer-events: auto; display: flex; align-items: center; gap: 14px; max-width: 620px; padding: 9px 10px 9px 14px; background: var(--panel); border: 1px solid var(--line-strong); border-left: 3px solid var(--agent); border-radius: 8px; box-shadow: 0 6px 24px rgb(0 0 0 / .14) }
</style>
