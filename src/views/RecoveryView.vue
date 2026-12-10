<template>
  <section class="recovery-view">
    <header>
      <h2>{{ $t('appFlow.recoveryTitle') }}</h2>
      <router-link :to="{ name: 'stash' }">{{ $t('appFlow.stashTab') }}</router-link>
      <el-button size="small" :disabled="busy || loading" @click="load()">{{ $t('menu.refresh') }}</el-button>
    </header>
    <p class="muted">{{ $t('appFlow.recoveryHelp') }}</p>
    <p v-if="notice" role="status">{{ notice }}</p>
    <p v-if="error" role="alert" class="error">{{ error }}</p>
    <p v-if="loading" role="status">{{ $t('common.loading') }}</p>
    <p v-else-if="!records.length && !error">{{ $t('appFlow.recoveryEmpty') }}</p>
    <div v-if="records.length" class="recovery-columns">
      <div class="record-list">
        <button v-for="item in records" :key="item.id" type="button" :aria-pressed="selectedIds.includes(item.id)"
          :class="{ 'current-record': item.id === selectedId }" :disabled="busy"
          @click="selectRecord(item.id, $event)" @contextmenu.prevent.stop="openMenu(item.id, $event)">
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
          <el-button type="danger" plain size="small" :disabled="busy || flow.busy" @click="deleteRecords">
            {{ deleteLabel }}…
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
    <FileContextMenu v-if="menu" :x="menu.x" :y="menu.y"
      :items="[{ id: 'remove', label: deleteLabel + '…', danger: true, disabled: busy || flow.busy }]"
      @close="menu = null" @action="deleteRecords" />
  </section>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { open } from '@tauri-apps/plugin-dialog'
import { ElMessageBox } from 'element-plus'
import { useI18n } from 'vue-i18n'
import { openWorkspaceTarget } from '@/api/svn'
import FileContextMenu from '@/components/FileContextMenu.vue'
import {
  treeRecoveryDelete, treeRecoveryExport, treeRecoveryFiles, treeRecoveryFolder, treeRecoveryList,
  treeRecoveryRetry, type TreeRecoveryFile, type TreeRecoveryRecord,
} from '@/api/workflows'
import { useWorkspace } from '@/composables/useWorkspace'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkflowStore } from '@/stores/workflows'
import { selectChangeRows } from '@/utils/changeSelection'

const workspace = useWorkspaceStore()
const flow = useWorkflowStore()
const route = useRoute()
const { t } = useI18n()
const records = ref<TreeRecoveryRecord[]>([])
const files = ref<TreeRecoveryFile[]>([])
const selectedId = ref('')
const selectedIds = ref<string[]>([])
const anchorId = ref<string | null>(null)
const menu = ref<{ x: number; y: number } | null>(null)
const chosen = ref<string[]>([])
const filter = ref('')
const limit = ref(100)
const loading = ref(false)
const busy = ref(false)
const error = ref('')
const notice = ref('')
let generation = 0

const record = computed(() => records.value.find((item) => item.id === selectedId.value))
const deleteLabel = computed(() => selectedIds.value.length > 1
  ? t('appFlow.deleteRecoveryCount', { count: selectedIds.value.length })
  : t('appFlow.deleteRecovery'))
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

function selectRecord(id: string, event: MouseEvent) {
  const { selected, anchor } = selectChangeRows(
    records.value.map((item) => item.id), selectedIds.value, id, anchorId.value,
    event.ctrlKey || event.metaKey, event.shiftKey,
  )
  selectedIds.value = selected
  anchorId.value = anchor
  selectedId.value = selected.includes(id) ? id : (selected[selected.length - 1] ?? '')
}

function openMenu(id: string, event: MouseEvent) {
  if (busy.value || loading.value) return
  if (!selectedIds.value.includes(id)) {
    selectedIds.value = [id]
    anchorId.value = id
  }
  selectedId.value = id
  const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect()
  menu.value = { x: event.clientX || bounds.left, y: event.clientY || bounds.bottom }
}

async function load(preferredId?: string) {
  const current = ++generation
  const root = workspace.currentPath
  records.value = []
  files.value = []
  error.value = ''
  menu.value = null
  if (!root) {
    loading.value = false
    return
  }
  loading.value = true
  try {
    const items = await treeRecoveryList(root)
    if (current !== generation) return
    records.value = items
    const available = new Set(items.map((item) => item.id))
    const remaining = selectedIds.value.filter((id) => available.has(id))
    const preferred = preferredId && available.has(preferredId) ? preferredId : ''
    selectedIds.value = preferred ? [preferred] : remaining
    if (!selectedIds.value.length && items.length) selectedIds.value = [items[0].id]
    if (!selectedIds.value.includes(selectedId.value)) {
      selectedId.value = selectedIds.value[0] ?? ''
    }
    if (!anchorId.value || !available.has(anchorId.value)) {
      anchorId.value = selectedId.value || null
    }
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

async function deleteRecords() {
  menu.value = null
  const root = workspace.currentPath
  const selected = new Set(selectedIds.value)
  const items = records.value.filter((item) => selected.has(item.id))
  if (!items.length || !root || busy.value || loading.value || flow.busy) return
  const title = deleteLabel.value
  const message = items.length === 1
    ? t('appFlow.deleteRecoveryConfirm', { path: items[0].path, revision: items[0].revision })
    : t('appFlow.deleteRecoveryBatchConfirm', { count: items.length })
  busy.value = true
  try {
    const confirmed = await ElMessageBox.confirm(
      message,
      title,
      {
        type: 'warning',
        confirmButtonClass: 'el-button--danger',
        confirmButtonText: title,
        cancelButtonText: t('common.cancel'),
      },
    ).then(() => true, () => false)
    if (!confirmed || workspace.currentPath !== root || flow.busy) return
    error.value = ''
    notice.value = ''
    const result = await treeRecoveryDelete(items.map((item) => item.id), root)
    if (workspace.currentPath === root) {
      await load()
      if (workspace.currentPath !== root) return
      if (result.deleted) notice.value = t('appFlow.recoveryDeleted', { count: result.deleted })
      if (result.failures.length) {
        const labels = new Map(items.map((item) => [item.id, `${item.path} · r${item.revision}`]))
        const details = result.failures.map(({ id, error }) => `${labels.get(id) ?? id} — ${error}`)
        error.value = [error.value, t('appFlow.recoveryDeleteFailed', { count: details.length }), ...details]
          .filter(Boolean).join('\n')
      }
    }
  } catch (e) {
    if (workspace.currentPath === root) error.value = String(e)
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

watch([() => workspace.currentPath, () => route.query.id], ([, id]) => {
  selectedIds.value = []
  selectedId.value = ''
  anchorId.value = null
  notice.value = ''
  void load(typeof id === 'string' ? id : undefined)
}, { immediate: true })
watch(selectedId, (id) => { if (!loading.value) void loadFiles(id) })
</script>

<style scoped>
.recovery-view { height: 100%; overflow: auto; padding: 16px; min-width: 0; }
header, .recovery-actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
header h2 { margin: 0; }
header a { margin-left: auto; color: var(--md-sys-color-primary); }
.recovery-columns { display: grid; grid-template-columns: minmax(180px, 1fr) minmax(0, 2fr); gap: 16px; }
.record-list { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
.record-list button { text-align: left; padding: 9px; border: 1px solid transparent; border-radius: var(--workbench-control-radius);
  background: var(--workbench-glass-control); box-shadow: var(--workbench-glass-rim); color: inherit; cursor: pointer; overflow-wrap: anywhere; }
.record-list button:hover:enabled { background: var(--workbench-glass-hover); }
.record-list button[aria-pressed='true'] {
  background: var(--workbench-glass-selected);
  color: var(--md-sys-color-on-primary-container);
}
.record-list button.current-record { border-color: var(--md-sys-color-primary); }
.record-list small { display: block; }
.record-detail {
  min-width: 0;
  padding: 12px;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--workbench-frame-radius);
  background: var(--md-sys-color-surface-container-low);
  overflow-wrap: anywhere;
}
.muted, small { color: var(--md-sys-color-on-surface-variant); }
.error { color: var(--md-sys-color-error); white-space: pre-wrap; overflow-wrap: anywhere; }
.saved-files { display: flex; flex-direction: column; max-height: 35vh; overflow: auto; }
.recovery-actions .el-input { flex: 1 1 140px; max-width: 360px; }
@media (max-width: 750px) { .recovery-columns { grid-template-columns: minmax(0, 1fr); } }
</style>
