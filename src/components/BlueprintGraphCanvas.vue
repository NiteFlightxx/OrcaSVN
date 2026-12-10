<template>
  <div
    ref="viewport" class="asset-graph-canvas" :class="{ dragging: drag }"
    :style="grid" tabindex="0" :aria-label="label"
    @wheel.prevent="wheel" @pointerdown="startPan" @pointermove="movePan"
    @pointerup="endPan" @pointercancel="endPan" @lostpointercapture="drag = null" @keydown.self="keyPan"
  >
    <div v-if="!scene.nodes.length" class="asset-graph-empty">{{ emptyMessage }}</div>
    <div v-else class="asset-graph-world" :style="{ transform }">
      <svg class="asset-graph-wires" aria-hidden="true">
        <g v-for="wire in visibleWires" :key="wire.key">
          <path class="asset-graph-wire"
            :class="[marks.wires.get(wire.key), { execution: wire.from.data.category === 'exec', selected: selection?.wire === wire.key }]"
            :d="wire.path" :stroke="wire.from.color" vector-effect="non-scaling-stroke" />
          <path class="wire-hit" :d="wire.path" vector-effect="non-scaling-stroke"
            @click="emit('select', { node: wire.from.node, pin: wire.from.key, wire: wire.key, to: wire.to.key })" />
        </g>
      </svg>
      <article v-for="node in visibleNodes" :key="node.data.id" class="asset-graph-node"
        :class="[node.kind, marks.nodes.get(node.data.id), { selected: selectedNodes.has(node.data.id) }]"
        :style="{ left: node.x + 'px', top: node.y + 'px', width: node.width + 'px', height: node.height + 'px' }"
      >
        <button type="button" class="asset-node-title"
          :title="node.data.title || node.data.name" :aria-label="node.data.title || node.data.name"
          :aria-pressed="selectedNodes.has(node.data.id)" @click="emit('select', { node: node.data.id })"
        >
          <span class="node-type-mark" aria-hidden="true"></span>
          <span class="node-title-text">{{ node.title }}</span>
        </button>
        <button v-for="pin in node.pins" :key="pin.key" type="button" class="asset-graph-pin"
          :class="[marks.pins.get(pin.key), {
            output: pin.data.output, exec: pin.data.category === 'exec',
            connected: pin.connected, selected: isSelectedPin(pin.key),
          }]"
          :title="[pin.data.label, pin.data.typeLabel, pin.data.defaultValue, pin.data.tooltip].filter(Boolean).join(' · ')"
          :aria-label="node.data.title + ' · ' + pin.data.label"
          :aria-pressed="isSelectedPin(pin.key)"
          :style="{ top: pin.y - node.y - PIN_ROW / 2 + 'px', width: pin.width + 'px', '--pin-color': pin.color }"
          @click="emit('select', { node: node.data.id, pin: pin.key })"
        >
          <span class="pin-dot" aria-hidden="true"></span>
          <span v-if="pin.label" class="pin-name">{{ pin.label }}</span>
          <span v-if="pin.defaultText && !pin.connected" class="pin-value">{{ pin.defaultText }}</span>
        </button>
      </article>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { clampZoom, inViewport, PIN_ROW, type Camera, type Marks, type Scene, type Selection } from '@/utils/blueprintCompare'

const props = defineProps<{
  label: string
  emptyMessage: string
  camera: Camera
  scene: Scene
  marks: Marks
  selection?: Selection
}>()
const emit = defineEmits<{
  camera: [value: Camera]
  select: [value?: Selection]
  fit: []
}>()
const viewport = ref<HTMLElement>()
const size = ref({ width: 0, height: 0 })
const drag = ref<{ pointer: number; x: number; y: number; camera: Camera; moved: boolean } | null>(null)
const offset = computed(() => ({
  x: size.value.width / 2 - props.camera.x * props.camera.zoom,
  y: size.value.height / 2 - props.camera.y * props.camera.zoom,
}))
const transform = computed(() => `translate(${offset.value.x}px, ${offset.value.y}px) scale(${props.camera.zoom})`)
const grid = computed(() => {
  const scaled = 16 * props.camera.zoom
  const step = scaled * 2 ** Math.max(0, Math.ceil(Math.log2(8 / scaled)))
  const major = step * 8
  const sizeAt = (unit: number) => `${unit}px ${unit}px`
  const positionAt = (unit: number) => `${offset.value.x % unit}px ${offset.value.y % unit}px`
  return {
    backgroundSize: [sizeAt(major), sizeAt(major), sizeAt(step), sizeAt(step)].join(', '),
    backgroundPosition: [positionAt(major), positionAt(major), positionAt(step), positionAt(step)].join(', '),
  }
})
const visibleBounds = computed(() => {
  const width = (size.value.width + 180) / props.camera.zoom
  const height = (size.value.height + 180) / props.camera.zoom
  return { x: props.camera.x - width / 2, y: props.camera.y - height / 2, width, height }
})
const visibleNodes = computed(() => props.scene.nodes.length <= 300
  ? props.scene.nodes : props.scene.nodes.filter(node => inViewport(node, visibleBounds.value)))
const visibleWires = computed(() => props.scene.wires.length <= 450
  ? props.scene.wires : props.scene.wires.filter(wire => inViewport(wire.bounds, visibleBounds.value)))
const selectedNodes = computed(() => {
  const node = props.selection?.node
  const other = props.selection?.to ? props.scene.byPin.get(props.selection.to)?.node : undefined
  return new Set([node, other].filter(Boolean))
})
function isSelectedPin(key: string) { return key === props.selection?.pin || key === props.selection?.to }

let observer: ResizeObserver | undefined
onMounted(() => {
  observer = new ResizeObserver(([entry]) => {
    size.value = { width: entry.contentRect.width, height: entry.contentRect.height }
  })
  if (viewport.value) observer.observe(viewport.value)
})
onBeforeUnmount(() => observer?.disconnect())
function measure() {
  return { width: viewport.value?.clientWidth || 260, height: viewport.value?.clientHeight || 320 }
}
defineExpose({ measure })

function zoomBy(factor: number, x = 0, y = 0) {
  const camera = props.camera
  const zoom = clampZoom(camera.zoom * factor)
  const anchor = 1 / camera.zoom - 1 / zoom
  emit('camera', { x: camera.x + x * anchor, y: camera.y + y * anchor, zoom })
}
function wheel(event: WheelEvent) {
  const rect = viewport.value?.getBoundingClientRect()
  if (!rect) return
  const dy = Math.max(-300, Math.min(300, event.deltaY * (event.deltaMode === 1 ? 16 : 1)))
  zoomBy(Math.exp(-dy * .002), event.clientX - rect.left - rect.width / 2, event.clientY - rect.top - rect.height / 2)
}
function startPan(event: PointerEvent) {
  if (drag.value || (event.button !== 0 && event.button !== 1)) return
  if (event.button === 0 && (event.target as Element).closest('button, .wire-hit')) return
  event.preventDefault()
  viewport.value?.focus({ preventScroll: true })
  viewport.value?.setPointerCapture(event.pointerId)
  drag.value = { pointer: event.pointerId, x: event.clientX, y: event.clientY, camera: props.camera, moved: false }
}
function movePan(event: PointerEvent) {
  const start = drag.value
  if (start?.pointer !== event.pointerId) return
  const dx = event.clientX - start.x, dy = event.clientY - start.y
  if (!start.moved && Math.abs(dx) + Math.abs(dy) < 3) return
  start.moved = true
  const { x, y, zoom } = start.camera
  emit('camera', { x: x - dx / zoom, y: y - dy / zoom, zoom })
}
function endPan(event: PointerEvent) {
  if (drag.value?.pointer !== event.pointerId) return
  if (!drag.value.moved && event.type === 'pointerup' && event.button === 0) emit('select')
  drag.value = null
}
function keyPan(event: KeyboardEvent) {
  const { x, y, zoom } = props.camera
  const step = 48 / zoom
  switch (event.key) {
    case '+': case '=': zoomBy(1.2); break
    case '-': zoomBy(1 / 1.2); break
    case 'Home': emit('fit'); break
    case 'ArrowLeft': emit('camera', { x: x - step, y, zoom }); break
    case 'ArrowRight': emit('camera', { x: x + step, y, zoom }); break
    case 'ArrowUp': emit('camera', { x, y: y - step, zoom }); break
    case 'ArrowDown': emit('camera', { x, y: y + step, zoom }); break
    default: return
  }
  event.preventDefault()
}
</script>

<style scoped>
.asset-graph-canvas {
  position: relative;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  isolation: isolate;
  cursor: grab;
  touch-action: none;
  user-select: none;
  color: #eeeef1;
  background-color: var(--asset-grid-surface);
  background-image:
    linear-gradient(90deg, var(--asset-grid-major) 1px, transparent 1px),
    linear-gradient(var(--asset-grid-major) 1px, transparent 1px),
    linear-gradient(90deg, var(--asset-grid-minor) 1px, transparent 1px),
    linear-gradient(var(--asset-grid-minor) 1px, transparent 1px);
}
.asset-graph-canvas.dragging { cursor: grabbing; }
.asset-graph-canvas:focus-visible { outline: 2px solid var(--asset-grid-selection); outline-offset: -2px; }
.asset-graph-world { position: absolute; width: 1px; height: 1px; transform-origin: 0 0; }
.asset-graph-wires {
  position: absolute;
  inset: 0 auto auto 0;
  overflow: visible;
  width: 1px;
  height: 1px;
  z-index: 1;
  pointer-events: none;
}
.asset-graph-wire { fill: none; stroke-width: 1.65; opacity: .91; }
.asset-graph-wire.execution { stroke-width: 2.15; }
.asset-graph-wire.added { stroke: var(--asset-diff-added); stroke-width: 2.5; }
.asset-graph-wire.removed { stroke: var(--asset-diff-removed); stroke-width: 2.5; stroke-dasharray: 6 3; }
.asset-graph-wire.selected { stroke: var(--asset-grid-selection); stroke-width: 3.7; opacity: 1; }
g:has(.wire-hit:hover) .asset-graph-wire { stroke-width: 3.4; opacity: 1; }
.wire-hit { stroke: transparent; stroke-width: 10; fill: none; pointer-events: stroke; cursor: pointer; }

.asset-graph-node {
  --node-ink: #758397;
  --node-header: #343b47;
  --node-body: #25262b;
  --node-outline: #0c0d11;
  --node-diff: transparent;
  position: absolute;
  z-index: 2;
  background: var(--node-body);
  border-radius: 5px;
  box-shadow: 0 0 0 1px var(--node-outline), 0 0 0 2px var(--node-diff), 0 4px 11px #0b0b0c75;
}
.asset-graph-node.event { --node-header: #6a2836; --node-ink: #ffa9b2; }
.asset-graph-node.entry { --node-header: #584173; --node-ink: #dacbf3; }
.asset-graph-node.function { --node-header: #28567b; --node-ink: #b6defa; }
.asset-graph-node.pure { --node-header: #315f47; --node-ink: #b8e9ac; }
.asset-graph-node.variable { --node-header: #365852; --node-ink: #acddd4; }
.asset-graph-node.macro { --node-header: #55526c; --node-ink: #d8cbed; }
.asset-graph-node.flow { --node-header: #41444f; --node-ink: #e7e4ec; }
.asset-graph-node.animation { --node-header: #4b456c; --node-ink: #ddd0f4; }
.asset-graph-node.comment {
  z-index: 0;
  --node-header: #5a4937;
  --node-ink: #efcb94;
  --node-outline: #7d6548;
  --node-body: #7b583a29;
}
.asset-graph-node.compact { --node-header: #2e3837; --node-ink: #8ec5b7; border-radius: 16px; }
.asset-graph-node.reroute { --node-body: #31333a; border-radius: 12px; }
.asset-graph-node.added { --node-diff: var(--asset-diff-added); }
.asset-graph-node.removed { --node-diff: var(--asset-diff-removed); }
.asset-graph-node.modified { --node-diff: var(--asset-diff-modified); }
.asset-graph-node.moved { --node-diff: var(--asset-diff-moved); }
.asset-graph-node.selected { outline: 2px solid var(--asset-grid-selection); outline-offset: 3px; }
.asset-node-title, .asset-graph-pin { border: 0; font-family: inherit; color: inherit; cursor: pointer; }
.asset-node-title {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
  height: 27px;
  padding: 0 8px;
  border-radius: 5px 5px 0 0;
  background: linear-gradient(180deg, #ffffff17, transparent 72%), var(--node-header);
  box-shadow: inset 0 -1px #10111585;
  font-size: 12px;
  font-weight: 650;
  text-align: left;
}
.node-title-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.node-type-mark {
  flex: 0 0 9px;
  width: 9px;
  height: 9px;
  border: 1.5px solid var(--node-ink);
  border-radius: 2px;
}
.event .node-type-mark { background: var(--node-ink); border-radius: 6px; }
.entry .node-type-mark, .macro .node-type-mark { transform: rotate(45deg); border-radius: 1px; }
.pure .node-type-mark, .variable .node-type-mark { width: 8px; height: 8px; border-radius: 50%; }
.comment .node-type-mark { height: 10px; border-radius: 2px 2px 2px 0; }
.compact .asset-node-title {
  height: 100%;
  padding: 0 15px 0 10px;
  border-radius: inherit;
  font-size: 11px;
  box-shadow: none;
}
.compact .node-type-mark, .reroute .node-type-mark, .reroute .node-title-text { display: none; }
.reroute .asset-node-title { height: 100%; border-radius: inherit; background: transparent; box-shadow: none; }
.asset-graph-pin {
  position: absolute;
  display: flex;
  align-items: center;
  gap: 5px;
  left: -5px;
  height: 22px;
  padding: 0;
  background: transparent;
  font-size: 11px;
  text-align: left;
}
.asset-graph-pin.output { left: auto; right: -5px; flex-direction: row-reverse; text-align: right; }
.asset-graph-pin.added { background: color-mix(in srgb, var(--asset-diff-added) 16%, transparent); }
.asset-graph-pin.removed { background: color-mix(in srgb, var(--asset-diff-removed) 16%, transparent); }
.asset-graph-pin.modified { background: color-mix(in srgb, var(--asset-diff-modified) 16%, transparent); }
.asset-graph-pin:hover, .asset-graph-pin.selected { background: color-mix(in srgb, var(--asset-grid-selection) 26%, transparent); }
.pin-dot {
  position: relative;
  flex: 0 0 10px;
  width: 10px;
  height: 10px;
  box-sizing: border-box;
  border: 1.5px solid var(--pin-color);
  border-radius: 50%;
  background: var(--node-body);
}
.connected .pin-dot { background: var(--pin-color); }
.exec .pin-dot {
  height: 12px;
  border: 0;
  background: var(--pin-color);
  clip-path: polygon(0 13%, 52% 13%, 100% 50%, 52% 87%, 0 87%);
}
.exec:not(.connected) .pin-dot::after {
  content: '';
  position: absolute;
  inset: 2px;
  background: var(--node-body);
  clip-path: inherit;
}
.pin-name, .pin-value { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pin-value {
  flex: 0 1 auto;
  max-width: 90px;
  min-width: 0;
  min-height: 14px;
  padding: 0 4px;
  border: 1px solid #4d4e55;
  border-radius: 3px;
  background: #18191d;
  color: #e3ddd3;
  font-size: 10px;
  line-height: 13px;
}
.asset-graph-empty {
  display: grid;
  height: 100%;
  place-items: center;
  padding: 10px;
  text-align: center;
  color: #bdc8da;
  font-size: 12px;
}
</style>
