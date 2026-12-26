<script setup lang="ts">
const { signIn, lookAgain } = useSignIn()
onMounted(() => {
  signIn()
  window.addEventListener('focus', lookAgain)
})
onUnmounted(() => window.removeEventListener('focus', lookAgain))
usePageUse()
</script>

<template>
  <NuxtPage />
  <SignInNotice />
  <PressNote />
</template>
