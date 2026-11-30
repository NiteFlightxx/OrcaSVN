<template>
  <section>
    <el-button v-if="!preview" size="small" :loading="loading" :disabled="flow.busy" @click="load">
      {{ $t('treeResolution.properties') }}
    </el-button>
    <template v-if="preview">
      <p v-if="!preview.rows.length">{{ $t('treeResolution.manual') }}</p>
      <fieldset v-for="row in preview.rows" :key="row.name" :disabled="flow.busy">
        <legend>{{ row.name }}</legend>
        <details v-if="row.base">
          <summary>{{ $t('flow.base') }}</summary>
          <pre>{{ row.base.text }}</pre>
        </details>
        <div class="property-sides">
          <label>
            <input v-model="selected[row.name]" type="radio" :name="row.name" value="local" />
            {{ $t('flow.local') }}
            <pre>{{ row.local?.text ?? $t('treeResolution.absent') }}</pre>
          </label>
          <label>
            <input v-model="selected[row.name]" type="radio" :name="row.name" value="incoming" />
            {{ $t('flow.incoming') }}
            <pre>{{ row.incoming?.text ?? $t('treeResolution.absent') }}</pre>
          </label>
        </div>
      </fieldset>
      <el-button size="small" :loading="loading" :disabled="flow.busy" @click="load">{{ $t('menu.refresh') }}</el-button>
      <el-button
        type="primary"
        size="small"
        :disabled="!preview.rows.length || flow.busy || loading || preview.rows.some((row) => !selected[row.name])"
        @click="apply"
      >{{ $t('conflictDialog.apply') }}</el-button>
    </template>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <el-button v-if="recovery" size="small" @click="openRecovery">{{ $t('treeResolution.recovery') }}</el-button>
  </section>
</template>

<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { openWorkspaceTarget } from '@/api/svn'
import {
  executePropertyResolution,
  previewPropertyResolution,
  type PropertyResolutionPreview,
} from '@/api/workflows'
import { useWorkspace } from '@/composables/useWorkspace'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkflowStore } from '@/stores/workflows'

const props = defineProps<{ workspace: string; branch: string; file: string }>()
const { t } = useI18n()
const workspace = useWorkspaceStore()
const flow = useWorkflowStore()
const preview = ref<PropertyResolutionPreview>()
const selected = ref<Record<string, string>>(Object.create(null))
const loading = ref(false)
const error = ref('')
const recovery = ref('')
let disposed = false
const current = () => !disposed && workspace.currentPath === props.workspace && workspace.svnInfo?.url === props.branch

async function load() {
  if (loading.value || flow.busy || !current()) return
  loading.value = true
  error.value = ''
  selected.value = Object.create(null)
  try {
    const result = await previewPropertyResolution(props.workspace, props.file)
    if (current()) preview.value = result
  } catch (e) {
    if (current()) error.value = String(e)
  } finally {
    loading.value = false
  }
}

async function apply() {
  const plan = preview.value
  if (!plan || !current() || flow.busy || !plan.rows.length || plan.rows.some((row) => !selected.value[row.name])) return
  error.value = ''
  try {
    await flow.perform(t('treeResolution.properties'), async () => {
      const result = await executePropertyResolution(
        props.workspace, props.file, plan.fingerprint,
        plan.rows.map(({ name }) => ({ name, useIncoming: selected.value[name] === 'incoming' }))
      )
      if (current()) {
        error.value = result.error || ''
        recovery.value = result.recovery || ''
        if (!(await useWorkspace().applyStatusPatch(result.status))) flow.refreshWarning = true
      }
      return { ...result, output: result.recovery }
    }, true, false)
  } catch (e) {
    error.value = String(e)
  } finally {
    selected.value = Object.create(null)
  }
}

async function openRecovery() {
  try {
    await openWorkspaceTarget(recovery.value, 'explorer')
  } catch (e) {
    error.value = String(e)
  }
}

onBeforeUnmount(() => { disposed = true })
</script>

<style scoped>
fieldset {
  margin: 8px 0;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: 6px;
}
.property-sides {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}
pre {
  max-height: 160px;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.error {
  color: var(--md-sys-color-error);
}
</style>
