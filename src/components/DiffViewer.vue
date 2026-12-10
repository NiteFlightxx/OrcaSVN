<template>
  <section class="diff-viewer" :class="{ compact }" @keydown="handleFindShortcut">
    <div class="diff-tools">
      <select v-model="displayMode" :aria-label="$t('sourceUI.viewMode')">
        <option value="unified">{{ $t('experience.unified') }}</option>
        <option value="split">{{ $t('experience.sideBySide') }}</option>
      </select>
      <button
        data-glass-button
        :title="$t('experience.previousChange')"
        @click="jumpChange(-1)"
        :aria-label="$t('experience.previousChange')"
      >
        <el-icon><ArrowUp /></el-icon></button
      ><button
        data-glass-button
        :title="$t('experience.nextChange')"
        @click="jumpChange(1)"
        :aria-label="$t('experience.nextChange')"
      >
        <el-icon><ArrowDownToLine /></el-icon>
      </button>
      <label class="diff-search-field">
        <el-icon aria-hidden="true"><Search /></el-icon>
        <input
          ref="searchInput"
          v-model="query"
          class="diff-search"
          type="search"
          :placeholder="$t('diff.findText')"
          :aria-label="$t('diff.findText')"
          :disabled="indexing"
          @keydown.enter.prevent="find($event.shiftKey ? 'previous' : 'next')"
          @keydown.esc.prevent="query = ''"
        />
      </label>
      <span v-if="noMatch" class="search-status" role="status">{{ $t('diff.noMatch') }}</span>
      <button
        type="button"
        data-glass-button
        :disabled="!query || indexing"
        :title="$t('diff.previousMatch')"
        :aria-label="$t('diff.previousMatch')"
        @click="find('previous')"
      >
        <el-icon><ArrowLeft /></el-icon>
      </button>
      <button
        type="button"
        data-glass-button
        :disabled="!query || indexing"
        :title="$t('diff.nextMatch')"
        :aria-label="$t('diff.nextMatch')"
        @click="find('next')"
      >
        <el-icon><ArrowRight /></el-icon>
      </button>
      <button
        type="button"
        data-glass-button
        :disabled="!text || copying"
        :title="$t('diff.copyAll')"
        :aria-label="$t('diff.copyAll')"
        @click="copyAll"
      >
        <el-icon><CopyDocument /></el-icon>
      </button>
    </div>
    <div v-if="indexing" class="indexing-diff" role="status">{{ $t('diff.preparing') }}</div>
    <VirtualViewport
      v-else-if="displayMode === 'split'"
      ref="splitViewport"
      class="diff-lines"
      :item-count="pairs.length"
      :row-height="rowHeight"
      :content-width="splitContentWidth"
      role="table"
      :aria-label="$t('experience.sideBySide')"
      ><template #default="{ start, end }"
        ><div
          v-for="(pair, i) in pairs.slice(start, end)"
          :key="start + i"
          class="diff-pair"
          :class="{
            meta: pair.left === pair.right && !pair.left?.oldLine && !pair.left?.newLine,
            'is-search-match':
              pair.left?.index === matchedLine + 1 || pair.right?.index === matchedLine + 1,
          }"
          :style="{ height: `${rowHeight}px` }"
        >
          <div v-for="(row, side) in [pair.left, pair.right]" :key="side" :class="row?.className">
            <span class="diff-line-number">{{
              side === 0 ? row?.oldLine || '' : row?.newLine || ''
            }}</span
            ><code>{{ row?.text || '' }}</code>
          </div>
        </div></template
      ></VirtualViewport
    >
    <VirtualViewport
      v-else
      ref="viewport"
      class="diff-lines"
      :item-count="documentIndex?.offsets.length || 0"
      :row-height="rowHeight"
      :content-width="contentWidth"
      role="table"
      :aria-label="$t('diff.title')"
      :aria-rowcount="documentIndex?.offsets.length || 0"
    >
      <template #default="{ start, end }">
        <div
          v-for="line in visibleRows(start, end)"
          :key="line.index"
          class="diff-row"
          :class="[line.className, { 'is-search-match': matchedLine === line.index - 1 }]"
          :style="{ height: `${rowHeight}px` }"
          role="row"
          :aria-rowindex="line.index"
        >
          <span class="diff-line-number" role="cell">{{ line.oldLine || '' }}</span>
          <span class="diff-line-number" role="cell">{{ line.newLine || '' }}</span>
          <span class="diff-marker" role="cell">{{ line.marker }}</span>
          <code class="diff-code" role="cell"
            ><template v-for="(part, partIndex) in highlight(line)" :key="partIndex"
              ><mark v-if="part.match">{{ part.text }}</mark
              ><template v-else>{{ part.text }}</template></template
            ></code
          >
        </div>
      </template>
    </VirtualViewport>
  </section>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ElMessage } from 'element-plus/es/components/message/index'
import VirtualViewport from './VirtualViewport.vue'
import {
  findDiffMatch,
  getDiffRows,
  indexDiff,
  lineAtOffset,
  type DiffIndex,
  type DiffRow,
} from '@/utils/diffDocument'
import { pairDiffRows } from '@/utils/diffPairs'
import { writeClipboardText } from '@/utils/clipboard'

const props = withDefaults(defineProps<{ text: string; compact?: boolean }>(), { compact: false })
const emit = defineEmits<{ stats: [stats: { added: number; removed: number }] }>()
const { t } = useI18n()
const displayMode = ref(localStorage.getItem('orcasvn-diff-mode') === 'split' ? 'split' : 'unified')
const pairs = computed(() => (displayMode.value === 'split' ? pairDiffRows(props.text) : []))
const splitContentWidth = computed(() =>
  pairs.value.reduce(
    (max, pair) =>
      Math.max(
        max,
        ...[pair.left, pair.right].map((row) =>
          row && (row.oldLine || row.newLine) ? row.text.length * characterWidth.value * 2 + 128 : 0
        )
      ),
    0
  )
)
const splitViewport = ref<InstanceType<typeof VirtualViewport> | null>(null)
watch(displayMode, (mode) => {
  try {
    localStorage.setItem('orcasvn-diff-mode', mode)
  } catch {}
})
let changeCursor = -1
async function jumpChange(direction: number) {
  const text = props.text,
    offsets = [...text.matchAll(/^@@ /gm)].map((match) => match.index!)
  if (!offsets.length) return
  changeCursor = (changeCursor + direction + offsets.length) % offsets.length
  const row = documentIndex.value ? lineAtOffset(documentIndex.value, offsets[changeCursor]) : 0
  if (displayMode.value === 'split')
    splitViewport.value?.scrollToIndex(pairs.value.findIndex((pair) => pair.source >= row))
  else viewport.value?.scrollToIndex(row)
}
const viewport = ref<InstanceType<typeof VirtualViewport> | null>(null)
const searchInput = ref<HTMLInputElement | null>(null)
const documentIndex = shallowRef<DiffIndex | null>(null)
const indexing = ref(false)
const query = ref('')
const activeOffset = ref(-1)
const noMatch = ref(false)
const copying = ref(false)
const characterWidth = ref(8)
const rowHeight = computed(() => (props.compact ? 26 : 30))
// Must equal the first three `grid-template-columns` of `.diff-row`.
const gutterWidth = computed(() => (props.compact ? 120 : 146))
const contentWidth = computed(
  () => gutterWidth.value + 24 + (documentIndex.value?.maxColumns || 0) * characterWidth.value
)
const matchedLine = computed(() =>
  activeOffset.value >= 0 && documentIndex.value
    ? lineAtOffset(documentIndex.value, activeOffset.value)
    : -1
)
let worker: Worker | undefined
let searchTimer: ReturnType<typeof setTimeout> | undefined
let searchGeneration = 0
let documentGeneration = 0
let disposed = false

function setIndex(index: DiffIndex) {
  documentIndex.value = index
  indexing.value = false
  emit('stats', { added: index.added, removed: index.removed })
}
async function applyMatch(offset: number, generation: number) {
  if (generation !== searchGeneration || disposed) return
  activeOffset.value = offset
  noMatch.value = offset < 0 && query.value.length > 0
  await nextTick()
  if (generation === searchGeneration && offset >= 0) {
    if (displayMode.value === 'split')
      splitViewport.value?.scrollToIndex(
        pairs.value.findIndex(
          (pair) =>
            pair.left?.index === matchedLine.value + 1 ||
            pair.right?.index === matchedLine.value + 1
        ),
        'center'
      )
    else viewport.value?.scrollToIndex(matchedLine.value, 'center')
  }
}
function find(direction: 'next' | 'previous', restart = false) {
  if (indexing.value || !query.value) return
  if (searchTimer !== undefined) clearTimeout(searchTimer)
  searchTimer = undefined
  const id = ++searchGeneration
  const from = restart
    ? 0
    : activeOffset.value < 0
      ? direction === 'next'
        ? 0
        : props.text.length
      : activeOffset.value + (direction === 'next' ? 1 : -1)
  if (worker) worker.postMessage({ type: 'find', id, query: query.value, from, direction })
  else void applyMatch(findDiffMatch(props.text, query.value, from, direction), id)
}
function visibleRows(start: number, end: number) {
  return documentIndex.value ? getDiffRows(props.text, documentIndex.value, start, end) : []
}
function highlight(row: DiffRow) {
  const localOffset = activeOffset.value - row.start
  if (matchedLine.value !== row.index - 1 || localOffset < 0 || !query.value)
    return [{ text: row.text, match: false }]
  return [
    { text: row.text.slice(0, localOffset), match: false },
    { text: row.text.slice(localOffset, localOffset + query.value.length), match: true },
    { text: row.text.slice(localOffset + query.value.length), match: false },
  ]
}
function handleFindShortcut(event: KeyboardEvent) {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
    event.preventDefault()
    event.stopPropagation()
    searchInput.value?.focus()
    searchInput.value?.select()
  }
}
async function copyAll() {
  copying.value = true
  try {
    await writeClipboardText(props.text)
    ElMessage.success(t('diff.copied'))
  } catch {
    ElMessage.error(t('diff.copyFailed'))
  } finally {
    copying.value = false
  }
}
watch(
  () => props.text,
  (text) => {
    const generation = ++documentGeneration
    worker?.terminate()
    worker = undefined
    if (searchTimer !== undefined) clearTimeout(searchTimer)
    searchGeneration++
    query.value = ''
    activeOffset.value = -1
    noMatch.value = false
    documentIndex.value = null
    viewport.value?.resetScroll()
    splitViewport.value?.resetScroll()
    changeCursor = -1
    emit('stats', { added: 0, removed: 0 })
    if (text.length < 200_000) {
      setIndex(indexDiff(text))
      return
    }
    indexing.value = true
    try {
      worker = new Worker(new URL('../workers/diff.worker.ts', import.meta.url), { type: 'module' })
      worker.onmessage = (
        event: MessageEvent<{ type: string; index: DiffIndex; id: number; offset: number }>
      ) => {
        if (disposed || generation !== documentGeneration) return
        if (event.data.type === 'index') setIndex(event.data.index)
        else void applyMatch(event.data.offset, event.data.id)
      }
      worker.onerror = () => {
        if (disposed || generation !== documentGeneration) return
        worker?.terminate()
        worker = undefined
        if (!disposed) setIndex(indexDiff(props.text))
      }
      worker.postMessage({ type: 'index', text })
    } catch {
      worker?.terminate()
      worker = undefined
      setIndex(indexDiff(text))
    }
  },
  { immediate: true, flush: 'sync' }
)
watch(query, () => {
  searchGeneration++
  activeOffset.value = -1
  noMatch.value = false
  if (searchTimer !== undefined) clearTimeout(searchTimer)
  if (query.value) searchTimer = setTimeout(() => find('next', true), 150)
})
onMounted(() => {
  const measureFont = () => {
    if (disposed || !viewport.value?.element) return
    const canvas = document.createElement('canvas')
    const context = canvas.getContext('2d')
    if (context) {
      context.font = getComputedStyle(viewport.value.element).font
      characterWidth.value = Math.ceil(context.measureText('M').width) || 8
    }
  }
  measureFont()
  void document.fonts.ready.then(measureFont)
})
onBeforeUnmount(() => {
  disposed = true
  searchGeneration++
  worker?.terminate()
  if (searchTimer !== undefined) clearTimeout(searchTimer)
})
</script>

<style scoped>
.diff-tools select {
  max-width: 130px;
  border: 0;
  height: 28px;
  padding-inline: 5px;
  border-radius: var(--workbench-control-radius);
  background: var(--workbench-glass-control);
  box-shadow: var(--workbench-glass-rim);
  color: inherit;
  font-size: var(--app-font-size-xs);
}
.diff-pair {
  display: grid;
  grid-template-columns: 1fr 1fr;
  font: inherit;
}
.diff-pair > div {
  display: flex;
  min-width: 0;
  border-right: 1px solid var(--md-sys-color-outline-variant);
}
.diff-pair.meta > div:first-child {
  grid-column: 1/-1;
}
.diff-pair.meta > div:last-child {
  display: none;
}
.diff-pair code {
  white-space: pre;
  padding: 1px 8px;
  font: inherit;
}
.diff-pair .diff-line-number {
  min-width: 44px;
  box-sizing: border-box;
}

.diff-viewer {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--app-radius-md);
  background: var(--md-sys-color-surface-container-lowest);
}
.diff-tools {
  display: flex;
  align-items: center;
  flex-shrink: 0;
  gap: 4px;
  padding: 5px 8px;
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
  background: var(--md-sys-color-surface-container-low);
}
.diff-search-field {
  display: flex;
  align-items: center;
  gap: 5px;
  flex: 1;
  min-width: 60px;
  height: 28px;
  padding: 0 7px;
  border-radius: var(--workbench-control-radius);
  background: var(--workbench-glass-control);
  box-shadow: var(--workbench-glass-rim);
}
.diff-search-field .el-icon {
  flex-shrink: 0;
  color: var(--md-sys-color-on-surface-variant);
}
.diff-search-field:focus-within {
  background: var(--workbench-popover);
  box-shadow: var(--workbench-focus);
}
.diff-search-field .diff-search {
  width: 100%;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  font-size: var(--app-font-size-sm);
}
.diff-search-field .diff-search:focus-visible {
  outline: 0;
}
.diff-tools button {
  display: grid;
  place-items: center;
  flex-shrink: 0;
  width: 28px;
  height: 28px;
  border: 0;
  border-radius: var(--app-radius-sm);
  background: transparent;
  cursor: pointer;
}
.diff-tools button:hover:enabled {
  background: var(--md-sys-state-hover);
}
.diff-tools button:disabled {
  opacity: 0.4;
  cursor: default;
}
.search-status {
  font-size: var(--app-font-size-xs);
  color: var(--md-sys-color-on-surface-variant);
}
.indexing-diff {
  padding: 16px;
  color: var(--md-sys-color-on-surface-variant);
}
.diff-lines {
  font-family: var(--app-font-family-mono);
  font-size: var(--app-font-size-label);
  line-height: 22px;
}
.compact .diff-lines {
  font-size: var(--app-font-size-sm);
}
.diff-row {
  display: grid;
  grid-template-columns: 56px 56px 34px minmax(0, 1fr);
}
.compact .diff-row {
  grid-template-columns: 48px 48px 24px minmax(0, 1fr);
}
.diff-line-number,
.diff-marker {
  user-select: none;
  padding: 3px 8px;
  color: var(--md-sys-color-on-surface-variant);
  background: var(--md-sys-color-surface-container-low);
  text-align: right;
}
.diff-marker {
  text-align: center;
  font-weight: 700;
}
.diff-code {
  padding: 3px 12px;
  white-space: pre;
  tab-size: 8;
  color: var(--md-sys-color-on-surface);
  font: inherit;
}
.compact .diff-line-number,
.compact .diff-marker,
.compact .diff-code {
  padding-top: 1px;
  padding-bottom: 1px;
}
.compact .diff-line-number {
  padding-left: 6px;
  padding-right: 6px;
}
.diff-added {
  background: var(--app-color-status-added-bg);
}
.diff-added .diff-code {
  color: var(--app-color-status-added-text);
}
.diff-added .diff-line-number,
.diff-added .diff-marker {
  background: var(--app-color-status-added-bg);
  color: var(--app-color-status-added-text);
}
.diff-removed {
  background: var(--app-color-status-error-bg);
}
.diff-removed .diff-code {
  color: var(--app-color-status-error-text);
}
.diff-removed .diff-line-number,
.diff-removed .diff-marker {
  background: var(--app-color-status-error-bg);
  color: var(--app-color-status-error-text);
}
.diff-meta {
  background: var(--app-color-diff-meta-bg);
}
.diff-meta .diff-code,
.diff-meta .diff-marker {
  color: var(--app-color-diff-meta-text);
  font-weight: 500;
}
.is-search-match {
  box-shadow: inset 3px 0 var(--md-sys-color-primary);
}
mark {
  background: var(--app-color-status-modified-bg);
  color: var(--app-color-status-modified-text);
}
</style>
