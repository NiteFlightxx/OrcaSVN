<template>
  <el-config-provider :locale="elementLocale">
    <router-view />
  </el-config-provider>
</template>

<script setup lang="ts">
import { onMounted, onBeforeUnmount } from 'vue'
import { useLocale } from './composables/useLocale'

const { elementLocale } = useLocale()

const restrictContextMenu = (event: MouseEvent) => {
  const target = event.target
  if (!(target instanceof HTMLElement)) {
    event.preventDefault()
    return
  }

  // Preserve native editing actions; file rows provide their own menu.
  const input = target.closest('input, textarea')
  if ((input && !input.matches(':disabled')) || target.isContentEditable) return
  event.preventDefault()
}

function positionButtonLight(event: PointerEvent) {
  if (!(event.target instanceof Element) || (event.type === 'pointerdown' && event.button !== 0)) return
  const button = event.target.closest<HTMLButtonElement>(
    'button:is(.el-button, [data-glass-button]):not(:disabled, .is-disabled, .is-loading, [aria-disabled="true"], [aria-busy="true"])'
  )
  if (!button || (event.type === 'pointerover' && event.relatedTarget instanceof Node && button.contains(event.relatedTarget))) return
  const rect = button.getBoundingClientRect()
  if (!rect.width || !rect.height) return
  button.style.setProperty('--glass-light-x', `${event.clientX - rect.left}px`)
  button.style.setProperty('--glass-light-y', `${event.clientY - rect.top}px`)
}

onMounted(() => {
  document.addEventListener('contextmenu', restrictContextMenu, true)
  document.addEventListener('pointerover', positionButtonLight, true)
  document.addEventListener('pointerdown', positionButtonLight, true)
})
onBeforeUnmount(() => {
  document.removeEventListener('contextmenu', restrictContextMenu, true)
  document.removeEventListener('pointerover', positionButtonLight, true)
  document.removeEventListener('pointerdown', positionButtonLight, true)
})
</script>

<style>
html, body, #app {
  margin: 0;
  padding: 0;
  height: 100%;
  overflow: hidden;
}
</style>
