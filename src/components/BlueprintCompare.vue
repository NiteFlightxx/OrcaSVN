<template>
  <dialog ref="dialog" class="asset-compare-dialog" :aria-label="t('experience.blueprint.title')" @close="closeExpanded"></dialog>
  <Teleport :to="dialog ?? 'body'" :disabled="!expanded">
    <section v-if="selected" class="asset-compare" :class="{ expanded }" :aria-label="t('experience.blueprint.title')">
      <div class="asset-compare-toolbar">
        <select v-model="graphKey" class="asset-graph-select" :aria-label="t('experience.blueprint.title')">
          <option v-for="pair in pairs" :key="pair.key" :value="pair.key" :title="(pair.working ?? pair.base)?.key">
            {{ graphLabel(pair) }}
          </option>
        </select>
        <el-button size="small" @click="fit">{{ t('experience.blueprint.fit') }}</el-button>
        <el-button v-if="sides.length > 1" size="small" :type="locked ? 'primary' : undefined" :aria-pressed="locked" @click="toggleLock">
          {{ t('experience.blueprint.lock') }}
        </el-button>
        <el-button ref="expandButton" size="small" @click="toggleExpanded">
          {{ t(expanded ? 'experience.blueprint.close' : 'experience.blueprint.expand') }}
        </el-button>
      </div>
      <div v-if="changes.length" class="asset-compare-toolbar change-navigation">
        <select :value="changeIndex" :aria-label="t('experience.blueprint.changes', { count: changes.length })" @change="chooseChange">
          <option value="-1" disabled>{{ t('experience.blueprint.changes', { count: changes.length }) }}</option>
          <option v-for="(change, index) in changes" :key="index" :value="index">
            {{ t('experience.blueprint.' + change.kind) }} · {{ change.label }}
          </option>
        </select>
        <el-button size="small" :aria-label="t('experience.previousChange')" :title="t('experience.previousChange')" @click="step(-1)">↑</el-button>
        <el-button size="small" :aria-label="t('experience.nextChange')" :title="t('experience.nextChange')" @click="step(1)">↓</el-button>
      </div>
      <p v-else-if="comparable && selected.base && selected.working" class="asset-graph-meta">{{ t('experience.blueprint.noChanges') }}</p>
      <p v-else-if="!comparison.base && !comparison.baseError" class="asset-graph-meta">{{ t('experience.blueprint.noBase') }}</p>
      <div class="asset-compare-panes" :class="{ dual: sides.length > 1 }">
        <section v-for="side in sides" :key="side" class="asset-compare-pane">
          <header><span>{{ sideLabel(side) }}</span><span>{{ Math.round(cameras[side].zoom * 100) }}%</span></header>
          <BlueprintGraphCanvas
            :ref="value => bindCanvas(side, value)"
            :label="sideLabel(side) + ' · ' + selected.name"
            :empty-message="emptyMessage(side)"
            :camera="cameras[side]"
            :scene="scenes[side]"
            :marks="marks[side]"
            :selection="selection"
            @camera="setCamera(side, $event)"
            @select="select"
            @fit="fit"
          />
        </section>
      </div>
      <details v-if="diagnostics.length" class="asset-graph-meta">
        <summary>{{ t('experience.blueprint.diagnostics') }}</summary>
        <pre>{{ diagnostics.join('\n') }}</pre>
      </details>
      <div v-if="selection" class="asset-compare-inspector" :class="{ dual: sides.length > 1 }">
        <section v-for="side in sides" :key="side" class="asset-inspector-side">
          <small>{{ sideLabel(side) }}</small>
          <template v-if="details[side].node">
            <strong>{{ details[side].node?.data.title || details[side].node?.data.name }}</strong>
            <template v-if="details[side].wire">
              <span>{{ details[side].wire }}</span>
            </template>
            <template v-if="selection.pin">
              <span v-if="details[side].pin">{{ details[side].pin?.label }} · {{ details[side].pin?.typeLabel }}</span>
              <span v-if="details[side].pin">{{ t('experience.blueprint.defaultValue') }} {{ details[side].pin?.defaultValue ?? '—' }}</span>
              <span v-else>—</span>
            </template>
            <details v-else>
              <summary>{{ t('experience.properties') }}</summary>
              <code>{{ details[side].node?.data.class }}</code>
              <dl>
                <template v-for="(value, key) in details[side].node?.data.properties" :key="key">
                  <dt>{{ key }}</dt><dd>{{ value }}</dd>
                </template>
              </dl>
            </details>
          </template>
          <span v-else>—</span>
        </section>
      </div>
    </section>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, ref, shallowReactive, watch, type ComponentPublicInstance } from 'vue'
import { useI18n } from 'vue-i18n'
import BlueprintGraphCanvas from './BlueprintGraphCanvas.vue'
import {
  clampZoom, compareScenes, graphChange, makeScene, pairGraphs, pinKey, union,
  type BlueprintComparison, type Bounds, type Camera, type Change, type GraphPair, type Selection, type Side,
} from '@/utils/blueprintCompare'

const props = defineProps<{ comparison: BlueprintComparison }>()
const { t } = useI18n()
const both: Side[] = ['base', 'working']
const pairs = computed(() => pairGraphs(props.comparison))
const graphKey = ref('')
const selected = computed(() => pairs.value.find(pair => pair.key === graphKey.value))
const sides = computed<Side[]>(() => props.comparison.base || props.comparison.baseError ? both : ['working'])
const comparable = computed(() => sides.value.length === 2 && !props.comparison.baseError && !props.comparison.workingError)
const graphStatuses = computed(() => new Map(comparable.value ? pairs.value.map(pair => [pair.key, graphChange(pair)]) : []))
const locked = ref(true)
const lastSide = ref<Side>('working')
const expanded = ref(false)
const dialog = ref<HTMLDialogElement>()
const expandButton = ref<ComponentPublicInstance>()
const selection = ref<Selection>()
const changeIndex = ref(-1)
const canvases: Partial<Record<Side, InstanceType<typeof BlueprintGraphCanvas>>> = {}
const origin = { x: 0, y: 0, zoom: 1 }
const cameras = shallowReactive<Record<Side, Camera>>({ base: origin, working: origin })
const scenes = computed(() => ({ base: makeScene(selected.value?.base), working: makeScene(selected.value?.working) }))
const delta = computed(() => compareScenes(scenes.value.base, scenes.value.working, comparable.value))
const marks = computed(() => delta.value.marks)
const changes = computed<Change[]>(() => {
  const pair = selected.value
  const items = delta.value.changes
  const status = pair && graphStatuses.value.get(pair.key)
  if (pair && status && (!items.length || (pair.base && pair.working && pair.base.name !== pair.working.name))) {
    return [{ kind: status, label: pair.name }, ...items]
  }
  return items
})
const diagnostics = computed(() => both.flatMap(side => {
  const error =sideError(side)
  return [error, ...(props.comparison[side]?.warnings ?? [])].filter(Boolean).map(value => sideLabel(side) + ' · ' + value)
}))
const details = computed(() => {
  const inspect = (side: Side) => {
    const current = selection.value
    const scene = scenes.value[side]
    const node = current ? scene.byNode.get(current.node) : undefined
    const pin = current?.pin && node ? node.data.pins.find(pin => pinKey(node.data.id, pin.id) === current.pin) : undefined
    const link = current?.wire ? scene.byWire.get(current.wire) : undefined
    const wire = link ? link.from.data.label + ' → ' + (scene.byNode.get(link.to.node)?.data.title ?? '') + ' · ' + link.to.data.label : undefined
    return { node, pin, wire }
  }
  return { base: inspect('base'), working: inspect('working') }
})
function sideLabel(side: Side) { return side === 'base' ? 'BASE' : t('experience.working') }
function graphLabel(pair: GraphPair) {
  const status = graphStatuses.value.get(pair.key)
  return status ? pair.name + ' · ' + t('experience.blueprint.' + status) : pair.name
}
function sideError(side: Side) { return side === 'base' ? props.comparison.baseError : props.comparison.workingError }
function emptyMessage(side: Side) {
  return t(sideError(side) ? 'experience.blueprint.unavailable'
    : selected.value?.[side] ? 'experience.blueprint.empty' : 'experience.blueprint.missing')
}

watch(pairs, available => {
  if (available.some(pair => pair.key === graphKey.value)) return
  graphKey.value = available.find(pair => graphStatuses.value.get(pair.key) && pair.working?.name === 'EventGraph')?.key
    ?? available.find(pair => graphStatuses.value.get(pair.key))?.key
    ?? available.find(pair => pair.working?.name === 'EventGraph' && (pair.working.nodes.length || pair.base?.nodes.length))?.key
    ?? available.find(pair => pair.working?.nodes.length || pair.base?.nodes.length)?.key ?? available[0]?.key ?? ''
}, { immediate: true, flush: 'sync' })
watch(selected, async () => {
  select()
  await nextTick()
  fit()
}, { immediate: true, flush: 'post' })

function bindCanvas(side: Side, value: unknown) {
  if (value) canvases[side] = value as InstanceType<typeof BlueprintGraphCanvas>
  else delete canvases[side]
}
function cameraFor(bounds: Bounds | undefined, areas: Side[], maxZoom: number): Camera {
  if (!bounds) return origin
  const sizes = areas.map(side => canvases[side]?.measure())
  const width = Math.min(...sizes.map(size => size?.width ?? 260))
  const height = Math.min(...sizes.map(size => size?.height ?? 320))
  const zoom = clampZoom(Math.min(maxZoom,
    Math.max(36, width - 40) / Math.max(bounds.width, 1),
    Math.max(36, height - 40) / Math.max(bounds.height, 1)))
  return { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2, zoom }
}
function place(base: Bounds | undefined, working: Bounds | undefined, maxZoom: number) {
  if (sides.value.length === 2 && locked.value) {
    cameras.base = cameras.working = cameraFor(union(base, working), both, maxZoom)
    return
  }
  if (base) cameras.base = cameraFor(base, ['base'], maxZoom)
  if (working) cameras.working = cameraFor(working, ['working'], maxZoom)
}
function fit() { place(scenes.value.base.bounds, scenes.value.working.bounds, 1) }
function setCamera(side: Side, camera: Camera) {
  lastSide.value = side
  cameras[side] = camera
  if (locked.value && sides.value.length === 2) cameras[side === 'base' ? 'working' : 'base'] = camera
}
function toggleLock() {
  locked.value = !locked.value
  if (locked.value) setCamera(lastSide.value, cameras[lastSide.value])
}
function select(value?: Selection) {
  selection.value = value
  changeIndex.value = -1
}
function focusSelection() {
  const current = selection.value
  if (!current) return
  const bounds = (side: Side) => {
    const scene = scenes.value[side]
    const node = scene.byNode.get(current.node)
    const target = current.to ? scene.byPin.get(current.to) : undefined
    return union(node, target ? scene.byNode.get(target.node) : undefined)
  }
  place(bounds('base'), bounds('working'), 1.2)
}
function focusChange(index: number) {
  const change = changes.value[index]
  if (!change) return
  changeIndex.value = index
  selection.value = change.selection
  if (change.selection) focusSelection()
  else fit()
}
function chooseChange(event: Event) { focusChange(Number((event.target as HTMLSelectElement).value)) }
function step(delta: number) {
  const count = changes.value.length
  const current = changeIndex.value
  focusChange(current < 0 ? (delta > 0 ? 0 : count - 1) : (current + count + delta) % count)
}
async function toggleExpanded() {
  if (expanded.value) {
    dialog.value?.close()
    return
  }
  dialog.value?.showModal()
  expanded.value = true
  await nextTick()
  if (selection.value) focusSelection()
  else fit()
  expandButton.value?.$el?.focus()
}
async function closeExpanded() {
  expanded.value = false
  await nextTick()
  if (selection.value) focusSelection()
  else fit()
  expandButton.value?.$el?.focus()
}
</script>

<style scoped>
.asset-compare {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  padding: 8px;
  gap: 6px;
}
.asset-compare-dialog {
  box-sizing: border-box;
  margin: auto;
  width: min(96vw, 1680px);
  height: 92vh;
  max-width: none;
  max-height: none;
  padding: 8px;
  overflow: hidden;
  background: var(--workbench-glass-chrome);
  color: var(--md-sys-color-on-surface);
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--workbench-overlay-radius);
  box-shadow: var(--workbench-frame-shadow);
}
.asset-compare-dialog::backdrop { background: var(--workbench-scrim); }
.asset-compare.expanded { height: 100%; }
.asset-compare-toolbar { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.asset-compare-toolbar .el-button + .el-button { margin-left: 0; }
.asset-compare-toolbar select {
  flex: 1 1 140px;
  width: 0;
  min-height: var(--app-size-control-sm);
  padding: 0 8px;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--workbench-control-radius);
  color: inherit;
  background: var(--workbench-glass-control);
}
.asset-compare-panes, .asset-compare-inspector { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; min-width: 0; }
.asset-compare-panes { flex: 1; min-height: 0; }
.dual { grid-template-columns: repeat(2, minmax(0, 1fr)); }
.asset-compare-pane {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--workbench-frame-radius);
}
.asset-compare-pane header {
  display: flex;
  justify-content: space-between;
  gap: 5px;
  padding: 5px 8px;
  color: var(--md-sys-color-on-surface-variant);
  background: var(--md-sys-color-surface-container-low);
  font-size: 11px;
}
.asset-graph-meta {
  margin: 0;
  padding: 2px 4px;
  font-size: 12px;
  color: var(--md-sys-color-on-surface-variant);
}
.asset-graph-meta pre { max-height: 15vh; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; }
.asset-compare-inspector {
  max-height: min(25vh, 180px);
  overflow: auto;
  background: var(--md-sys-color-surface-container-low);
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--app-radius-sm);
  font-size: 12px;
}
.asset-inspector-side { display: grid; align-content: start; justify-items: start; padding: 6px 8px; gap: 3px; overflow-wrap: anywhere; }
.asset-inspector-side small { color: var(--md-sys-color-on-surface-variant); }
.asset-inspector-side summary, .asset-graph-meta summary { cursor: pointer; }
.asset-inspector-side dl { margin: 4px 0; }
.asset-inspector-side dt { font-weight: 600; }
.asset-inspector-side dd { margin: 0 0 4px; white-space: pre-wrap; }
</style>
