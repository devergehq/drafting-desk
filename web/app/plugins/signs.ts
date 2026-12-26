// The one rule for every button that cannot be undone: see composables/usePresses.
export default defineNuxtPlugin((app) => {
  guardPresses()
  app.vueApp.directive('signs', signs)
  app.vueApp.directive('shows', shows)
})
