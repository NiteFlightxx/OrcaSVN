<template>
  <el-dialog
    :model-value="true"
    :title="$t('experience.compare')"
    width="min(1100px,96vw)"
    :before-close="() => $emit('close')"
    ><div class="compare-controls">
      <label
        >{{ $t('experience.from') }}
        <el-input-number v-model="old" :min="0" :precision="0" :disabled="loading" /></label
      ><label v-if="allowLocal">
        {{ $t('experience.to') }}
        <select v-model="target" :disabled="loading">
          <option value="revision">{{ $t('common.version') }}</option>
          <option value="base">{{ $t('experience.localBase') }}</option>
          <option value="working">{{ $t('experience.working') }}</option>
        </select>
      </label>
      <label v-if="target === 'revision'">
        <span v-if="!allowLocal">{{ $t('experience.to') }}</span>
        <el-input-number v-model="next" :min="0" :precision="0" :disabled="loading" :aria-label="$t('experience.to')" />
      </label>
      <el-button :loading="loading" :disabled="!valid" @click="compare">{{ $t('common.diff') }}</el-button>
    </div>
    <p>
      <code>{{ source }}</code>
    </p>
    <p v-if="error" role="alert">{{ error }}</p>
    <div class="comparison"><DiffViewer :text="diff" compact /></div
  ></el-dialog>
</template>
<script setup lang="ts">
import { computed, ref, onBeforeUnmount, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { useWorkspaceStore } from '@/stores/workspace'
import DiffViewer from './DiffViewer.vue'
import type { RevisionComparisonTarget } from '@/utils/historyMenu'
const props = defineProps<{
  source: string
  revisions: number[]
  allowLocal: boolean
  initialTarget: RevisionComparisonTarget
}>()
defineEmits<{ close: [] }>()
const workspace = useWorkspaceStore(),
  path = workspace.currentPath,
  branch = workspace.svnInfo?.url,
  old = ref<number | undefined>(Math.min(...props.revisions)),
  next = ref<number | undefined>(Math.max(...props.revisions)),
  target = ref<RevisionComparisonTarget>(props.initialTarget),
  diff = ref(''),
  error = ref(''),
  loading = ref(false)
let generation = 0
const validRevision = (value: number | undefined) => value !== undefined && Number.isSafeInteger(value) && value >= 0
const sameWorkspace = () => path === workspace.currentPath && branch === workspace.svnInfo?.url
const valid = computed(() => Boolean(path) && sameWorkspace() &&
  validRevision(old.value) && (target.value === 'revision' ? validRevision(next.value) : props.allowLocal))
async function compare() {
  if (!valid.value || loading.value) return
  const request = ++generation
  loading.value = true
  error.value = ''
  diff.value = ''
  try {
    const result = await invoke<string>('workspace_compare', {
      path,
      source: props.source,
      old: old.value,
      new: target.value === 'revision' ? next.value : null,
      target: target.value,
    })
    if (request === generation && sameWorkspace()) diff.value = result
  } catch (e) {
    if (request === generation && sameWorkspace()) error.value = String(e)
  } finally {
    if (request === generation) loading.value = false
  }
}
watch(target, () => { void compare() })
onBeforeUnmount(() => {
  generation++
})
void compare()
</script>
<style scoped>
.compare-controls {
  display: flex;
  gap: 12px;
  align-items: center;
  flex-wrap: wrap;
  font-size: 12px;
}
.compare-controls select {
  min-height: var(--app-size-control-sm);
  padding: 0 6px;
  color: inherit;
  background: var(--workbench-glass-control);
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--workbench-control-radius);
}
.comparison {
  height: 58vh;
  display: flex;
  min-height: 0;
}
code {
  overflow-wrap: anywhere;
}
</style>
