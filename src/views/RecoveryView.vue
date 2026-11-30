<template>
  <section class="recovery-view">
    <header>
      <h2>{{ $t('appFlow.recoveryTitle') }}</h2>
      <router-link :to="{ name: 'stash' }">{{ $t('appFlow.stashTab') }}</router-link>
      <el-button size="small" :disabled="busy || loading" @click="load">{{ $t('menu.refresh') }}</el-button>
    </header>
    <p class="muted">{{ $t('appFlow.recoveryHelp') }}</p>
    <p v-if="notice" role="status">{{ notice }}</p>
    <p v-if="error" role="alert" class="error">{{ error }}</p>
    <p v-if="loading" role="status">{{ $t('common.loading') }}</p>
    <p v-else-if="!records.length && !error">{{ $t('appFlow.recoveryEmpty') }}</p>
    <div v-if="records.length" class="recovery-columns">
      <div class="record-list">
        <button v-for="item in records" :key="item.id" :aria-pressed="item.id === selectedId"
          :disabled="busy" @click="selectedId = item.id">
          <strong>{{ item.path }}</strong>
          <small>{{ $t(phaseLabel(item.phase)) }} · r{{ item.revision }}</small>
        </button>
      </div>
      <div v-if="record" class="record-detail">
        <h3>{{ record.path }}</h3>
        <p class="muted">{{ record.branch }} · r{{ record.revision }} · {{ new Date(record.created).toLocaleString() }}</p>
        <p>{{ $t(phaseLabel(record.phase)) }}</p>
        <p v-if="record.error" class="error">{{ record.error }}</p>
        <div class="recovery-actions">
          <el-button size="small" :disabled="busy" @click="reveal">{{ $t('appFlow.recoveryFiles') }}</el-button>
          <el-button v-if="canRetry" type="primary" size="small" :disabled="busy || flow.busy" @click="retry">
            {{ $t('appFlow.retryPinned') }}
          </el-button>
        </div>
        <p v-if="canRetry" class="muted">{{ $t('appFlow.retryPinnedHint') }}</p>
        <template v-if="files.length">
          <div class="recovery-actions">
            <el-input v-model="filter" :placeholder="$t('appFlow.fileFilter')" :aria-label="$t('appFlow.fileFilter')" />
            <el-button :disabled="busy || !chosen.length" @click="exportFiles">{{ $t('appFlow.exportOriginal') }} ({{ chosen.length }})</el-button>
          </div>
          <el-checkbox-group v-model="chosen" :disabled="busy" class="saved-files">
            <el-checkbox v-for="file in visibleFiles.slice(0, limit)" :key="file.path" :value="file.path">
              <span :title="file.path">{{ file.path }}</span><small> ({{ file.bytes.toLocaleString() }} B)</small>
            </el-checkbox>
          </el-checkbox-group>
          <el-button v-if="visibleFiles.length > limit" text @click="limit += 100">+ {{ Math.min(100, visibleFiles.length - limit) }}</el-button>
        </template>
      </div>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from 'vue-i18n'
import { openWorkspaceTarget } from '@/api/svn'
import {
  treeRecoveryExport, treeRecoveryFiles, treeRecoveryFolder, treeRecoveryList,
  treeRecoveryRetry, type TreeRecoveryFile, type TreeRecoveryRecord,
} from '@/api/workflows'
import { useWorkspace } from '@/composables/useWorkspace'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkflowStore } from '@/stores/workflows'

const workspace = useWorkspaceStore()
const flow = useWorkflowStore()
const route = useRoute()
const { t } = useI18n()
const records = ref<TreeRecoveryRecord[]>([])
const files = ref<TreeRecoveryFile[]>([])
const selectedId = ref('')
const chosen = ref<string[]>([])
const filter = ref('')
const limit = ref(100)
const loading = ref(false)
const busy = ref(false)
const error = ref('')
const notice = ref('')
let generation = 0

const record = computed(() => records.value.find((item) => item.id === selectedId.value))
const canRetry = computed(() => Boolean(record.value?.retryable && record.value.phase === 'updating' &&
  record.value.workspace === workspace.currentPath && record.value.branch === workspace.svnInfo?.url))
const visibleFiles = computed(() => files.value.filter((file) => file.path.toLowerCase().includes(filter.value.toLowerCase().trim())))

function phaseLabel(phase: string) {
  const names: Record<string, string> = {
    preparing: 'phasePreparing', removing: 'phaseRemoving', reverting: 'phaseReverting',
    updating: 'phaseUpdating', verifying: 'phaseVerifying', finished: 'phaseFinished', saved: 'phaseSaved',
  }
  return 'appFlow.' + (names[phase] || 'phaseFailed')
}

async function load() {
  const current = ++generation
  const root = workspace.currentPath
  records.value = []
  files.value = []
  error.value = ''
  if (!root) {
    loading.value = false
    return
  }
  loading.value = true
  try {
    const items = await treeRecoveryList(root)
    if (current !== generation) return
    const desired = typeof route.query.id === 'string' ? route.query.id : selectedId.value
    records.value = items
    selectedId.value = items.some((item) => item.id === desired) ? desired : (items[0]?.id || '')
    await loadFiles(selectedId.value)
  } catch (e) {
    if (current === generation) error.value = String(e)
  } finally {
    if (current === generation) loading.value = false
  }
}

async function loadFiles(id: string) {
  const current = generation
  files.value = []
  chosen.value = []
  limit.value = 100
  const item = records.value.find((candidate) => candidate.id === id)
  if (!id || !item || item.phase === 'preparing') return
  try {
    const result = await treeRecoveryFiles(id)
    if (current === generation && selectedId.value === id) files.value = result
  } catch (e) {
    if (current === generation && selectedId.value === id) error.value = String(e)
  }
}

async function reveal() {
  try {
    await openWorkspaceTarget(await treeRecoveryFolder(selectedId.value), 'explorer')
  } catch (e) {
    error.value = String(e)
  }
}

async function exportFiles() {
  const id = selectedId.value
  const selection = [...chosen.value]
  busy.value = true
  try {
    const folder = await open({ directory: true, multiple: false, title: t('appFlow.chooseExport') })
    if (typeof folder !== 'string' || id !== selectedId.value) return
    const count = await treeRecoveryExport(id, selection, folder)
    notice.value = t('appFlow.exportOriginal') + ' · ' + count
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function retry() {
  if (!canRetry.value || busy.value || !workspace.currentPath) return
  const root = workspace.currentPath
  const id = selectedId.value
  busy.value = true
  let failure = ''
  try {
    const result = await flow.perform(t('appFlow.retryPinned'), async () => {
      const next = await treeRecoveryRetry(id, root)
      if (workspace.currentPath === root && !await useWorkspace().applyStatusPatch(next.status)) {
        flow.refreshWarning = true
      }
      return next
    }, true, false)
    if (result.error) failure = result.error
    else notice.value = t('appFlow.restored')
  } catch (e) {
    failure = String(e)
  } finally {
    busy.value = false
    if (workspace.currentPath === root) {
      await load()
      if (failure) error.value = failure
    }
  }
}

watch([() => workspace.currentPath, () => route.query.id], () => { void load() }, { immediate: true })
watch(selectedId, (id) => { if (!loading.value) void loadFiles(id) })
</script>

<style scoped>
.recovery-view { height: 100%; overflow: auto; padding: 16px; min-width: 0; }
header, .recovery-actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
header h2 { margin: 0; }
header a { margin-left: auto; color: var(--md-sys-color-primary); }
.recovery-columns { display: grid; grid-template-columns: minmax(180px, 1fr) minmax(0, 2fr); gap: 16px; }
.record-list { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
.record-list button { text-align: left; padding: 9px; border: 1px solid transparent; border-radius: 6px;
  background: var(--md-sys-color-surface-container-low); color: inherit; cursor: pointer; overflow-wrap: anywhere; }
.record-list button[aria-pressed='true'] { border-color: var(--md-sys-color-primary); }
.record-list small { display: block; }
.record-detail { min-width: 0; overflow-wrap: anywhere; }
.muted, small { color: var(--md-sys-color-on-surface-variant); }
.error { color: var(--md-sys-color-error); white-space: pre-wrap; overflow-wrap: anywhere; }
.saved-files { display: flex; flex-direction: column; max-height: 35vh; overflow: auto; }
.recovery-actions .el-input { flex: 1 1 140px; max-width: 360px; }
@media (max-width: 750px) { .recovery-columns { grid-template-columns: minmax(0, 1fr); } }
</style>
