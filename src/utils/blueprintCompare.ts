export interface BlueprintEndpoint { node: string; pin: string }
export interface BlueprintPin {
  id: string
  name: string
  label: string
  output: boolean
  category: string
  typeLabel: string
  defaultValue: string | null
  tooltip: string
  hidden: boolean
  links: BlueprintEndpoint[]
}
export interface BlueprintNode {
  id: string
  name: string
  title: string
  class: string
  x: number
  y: number
  width: number | null
  height: number | null
  comment: boolean
  properties: Record<string, string>
  pins: BlueprintPin[]
}
export interface BlueprintGraph {
  key: string
  guid: string | null
  name: string
  class: string
  nodes: BlueprintNode[]
}
interface GraphSnapshot {
  graphs: BlueprintGraph[]
  warnings: string[]
}
export interface BlueprintComparison {
  base: GraphSnapshot | null
  working: GraphSnapshot | null
  baseError: string | null
  workingError: string | null
}
export interface GraphPair {
  key: string
  name: string
  base?: BlueprintGraph
  working?: BlueprintGraph
}
export type Side = 'base' | 'working'
export type ChangeKind = 'added' | 'removed' | 'modified' | 'moved'
export interface Selection { node: string; pin?: string; wire?: string; to?: string }
export interface Change {
  kind: ChangeKind
  label: string
  selection?: Selection
}
export interface Point { x: number; y: number }
export interface Bounds extends Point { width: number; height: number }
export interface Camera extends Point { zoom: number }

export function pairGraphs(comparison: BlueprintComparison): GraphPair[] {
  const base = comparison.base?.graphs ?? []
  const working = comparison.working?.graphs ?? []
  const byPath = new Map(base.map(graph => [graph.key, graph]))
  const workingPaths = new Set(working.map(graph => graph.key))
  const unpairedBase = new Map<string, BlueprintGraph[]>()
  const workingGuids = new Map<string, number>()
  for (const graph of base) {
    if (graph.guid && !workingPaths.has(graph.key)) {
      const matches = unpairedBase.get(graph.guid) ?? []
      matches.push(graph)
      unpairedBase.set(graph.guid, matches)
    }
  }
  for (const graph of working) {
    if (graph.guid) workingGuids.set(graph.guid, (workingGuids.get(graph.guid) ?? 0) + 1)
  }
  const paired = new Set<BlueprintGraph>()
  const result = working.map<GraphPair>(graph => {
    const sameGuid = graph.guid && workingGuids.get(graph.guid) === 1 ? unpairedBase.get(graph.guid) : undefined
    const before = byPath.get(graph.key) ?? (sameGuid?.length === 1 ? sameGuid[0] : undefined)
    if (before) paired.add(before)
    const name = before && before.name !== graph.name ? before.name + ' → ' + graph.name : graph.name
    return { key: 'working:' + graph.key, name, base: before, working: graph }
  })
  for (const graph of base) {
    if (!paired.has(graph)) result.push({ key: 'base:' + graph.key, name: graph.name, base: graph })
  }
  return result
}

export const pinKey = (node: string, pin: string) => JSON.stringify([node, pin])
const HEADER = 27
export const PIN_ROW = 22
export const clampZoom = (zoom: number) => Math.max(0.035, Math.min(2.4, zoom))
const COLORS: Record<string, string> = {
  exec: '#f5f1e8', bool: '#e45160', int: '#55c5b4', int64: '#67cfc0', byte: '#68b48b', enum: '#68b48b',
  float: '#a8d86b', real: '#a8d86b', object: '#63b4f1', class: '#b391e9', interface: '#b5c0e9',
  softobject: '#86b6d7', softclass: '#aa9bcd', string: '#e076bc', text: '#e89aa9', name: '#ce9ae8',
  struct: '#79accd', delegate: '#e45b68', mcdelegate: '#e45b68', pose: '#eee3c4', wildcard: '#a3a7ad',
}

type NodeKind = 'generic' | 'comment' | 'event' | 'entry' | 'function' | 'pure'
  | 'variable' | 'compact' | 'macro' | 'flow' | 'animation' | 'reroute'

interface ScenePin extends Point {
  key: string
  node: string
  data: BlueprintPin
  color: string
  width: number
  label: string
  defaultText: string
  connected: boolean
}
interface SceneNode extends Bounds {
  data: BlueprintNode
  pins: ScenePin[]
  title: string
  kind: NodeKind
}
interface Wire {
  key: string
  from: ScenePin
  to: ScenePin
  path: string
  bounds: Bounds
}
export interface Scene {
  nodes: SceneNode[]
  byNode: Map<string, SceneNode>
  byPin: Map<string, ScenePin>
  wires: Wire[]
  byWire: Map<string, Wire>
  bounds?: Bounds
}

export function union(a?: Bounds, b?: Bounds): Bounds | undefined {
  if (!a || !b) return a ?? b
  const x = Math.min(a.x, b.x)
  const y = Math.min(a.y, b.y)
  return { x, y, width: Math.max(a.x + a.width, b.x + b.width) - x, height: Math.max(a.y + a.height, b.y + b.height) - y }
}
export function inViewport(object: Bounds, viewport: Bounds) {
  return object.x <= viewport.x + viewport.width && viewport.x <= object.x + object.width
    && object.y <= viewport.y + viewport.height && viewport.y <= object.y + object.height
}

function nodeKind(node: BlueprintNode, pins: BlueprintPin[]): NodeKind {
  const type = node.class
  if (node.comment) return 'comment'
  if (type === 'K2Node_Knot' && pins.length === 2) return 'reroute'
  if (type.startsWith('AnimGraphNode_') || type.startsWith('AnimState')) return 'animation'
  if (type.startsWith('K2Node_Variable')) {
    return type === 'K2Node_VariableGet' && pins.length === 1 && pins[0].output ? 'compact' : 'variable'
  }
  if (type.startsWith('K2Node_') && /Event|EnhancedInputAction|InputAction|InputKey|InputAxis/.test(type)) return 'event'
  if (/^K2Node_(FunctionEntry|FunctionResult|Tunnel)$/.test(type)) return 'entry'
  if (/^K2Node_(MacroInstance|Composite)$/.test(type)) return 'macro'
  if (/^K2Node_(IfThenElse|ExecutionSequence|Switch)/.test(type)) return 'flow'
  if (type.startsWith('K2Node_CallFunction') || type === 'K2Node_CallParentFunction') {
    return pins.some(pin => pin.category === 'exec') ? 'function' : 'pure'
  }
  return 'generic'
}

function nodeLabel(node: BlueprintNode, kind: NodeKind) {
  const title = node.title || node.name
  if (kind === 'compact') return title.replace(/^Get /, '')
  if ((kind === 'function' || kind === 'pure') && title.startsWith('Call ')) {
    const nativeName = title.slice(5)
    return nativeName.split('::').pop()?.replace(/_/g, ' ').replace(/([a-z0-9])([A-Z])/g, '$1 $2') || title
  }
  return title
}

function pinLabel(pin: BlueprintPin) {
  return pin.category === 'exec' && (pin.name === 'execute' || pin.name === 'then') ? '' : pin.label
}
function pinDefaultText(pin: BlueprintPin) {
  if (pin.output || pin.category === 'exec' || pin.links.length || !pin.defaultValue) return ''
  const value = pin.defaultValue
  return value.length > 20 ? value.slice(0, 19) + '…' : value
}
function pinGroupWidth(pins: BlueprintPin[]) {
  return pins.reduce((width, pin) => {
    const label = Math.min(pinLabel(pin).length * 6, 116)
    const value = pinDefaultText(pin)
    const chipWidth = value ? Math.min(value.length * 6 + 15, 96) : 0
    return Math.max(width, label + chipWidth + 22)
  }, 0)
}

export function makeScene(graph?: BlueprintGraph): Scene {
  const byNode = new Map<string, SceneNode>()
  const byPin = new Map<string, ScenePin>()
  const byWire = new Map<string, Wire>()
  let bounds: Bounds | undefined
  for (const data of graph?.nodes ?? []) {
    const pins = data.pins.filter(pin => !pin.hidden || pin.links.length)
    const inputs = pins.filter(pin => !pin.output)
    const outputs = pins.filter(pin => pin.output)
    const kind = nodeKind(data, pins)
    const title = nodeLabel(data, kind)
    const compact = kind === 'compact' || kind === 'reroute'
    const inputWidth = compact ? 18 : pinGroupWidth(inputs)
    const outputWidth = compact ? 18 : pinGroupWidth(outputs)
    const titleWidth = Math.min(title.length * 7 + 34, 225)
    let width = Math.max(88, titleWidth, inputWidth + outputWidth + 7)
    let height = HEADER + Math.max(inputs.length, outputs.length) * PIN_ROW + 5
    if (kind === 'comment') {
      width = Math.max(120, data.width ?? 250)
      height = Math.max(HEADER, data.height ?? 125)
    } else if (compact) {
      width = kind === 'reroute' ? 24 : Math.max(78, Math.min(title.length * 7 + 26, 190))
      height = kind === 'reroute' ? 18 : 27
    }
    const endpoints = [inputs, outputs].flatMap((list, column) => list.map((pin, index) => {
      const key = pinKey(data.id, pin.id)
      const endpoint: ScenePin = {
        key, node: data.id, data: pin, x: data.x + column * width,
        y: data.y + (compact ? height / 2 : HEADER + (index + .5) * PIN_ROW),
        width: column ? outputWidth : inputWidth, color: COLORS[pin.category] ?? '#a3a7ad',
        label: compact ? '' : pinLabel(pin), defaultText: compact ? '' : pinDefaultText(pin), connected: false,
      }
      byPin.set(key, endpoint)
      return endpoint
    }))
    const node = { data, pins: endpoints, title, kind, x: data.x, y: data.y, width, height }
    byNode.set(data.id, node)
    bounds = union(bounds, node)
  }
  for (const endpoint of byPin.values()) {
    for (const link of endpoint.data.links) {
      const peer = byPin.get(pinKey(link.node, link.pin))
      if (!peer || endpoint.data.output === peer.data.output) continue
      const [from, to] = endpoint.data.output ? [endpoint, peer] : [peer, endpoint]
      const key = from.key + '>' + to.key
      if (byWire.has(key)) continue
      from.connected = to.connected = true
      const bend = Math.max(32, Math.min(220, Math.abs(to.x - from.x) * .42 + Math.abs(to.y - from.y) * .15))
      const x = Math.min(from.x, to.x - bend)
      const y = Math.min(from.y, to.y)
      const right = Math.max(from.x + bend, to.x)
      byWire.set(key, {
        key, from, to,
        path: `M ${from.x} ${from.y} C ${from.x + bend} ${from.y} ${to.x - bend} ${to.y} ${to.x} ${to.y}`,
        bounds: { x, y, width: right - x, height: Math.abs(from.y - to.y) },
      })
    }
  }
  return { nodes: [...byNode.values()], byNode, byPin, wires: [...byWire.values()], byWire, bounds }
}

export interface Marks {
  nodes: Map<string, ChangeKind>
  pins: Map<string, ChangeKind>
  wires: Map<string, ChangeKind>
}
const emptyMarks = (): Marks => ({ nodes: new Map(), pins: new Map(), wires: new Map() })
const pinFields = (pin: BlueprintPin) => JSON.stringify([
  pin.name, pin.label, pin.output, pin.category, pin.typeLabel, pin.defaultValue, pin.hidden,
])

function nodeChange(a: BlueprintNode, b: BlueprintNode): ChangeKind | undefined {
  if (a.class !== b.class || a.title !== b.title || JSON.stringify(a.properties) !== JSON.stringify(b.properties)) return 'modified'
  if (a.x !== b.x || a.y !== b.y || a.width !== b.width || a.height !== b.height) return 'moved'
  return undefined
}

export function graphChange({ base, working }: GraphPair): ChangeKind | undefined {
  if (!base) return working ? 'added' : undefined
  if (!working) return 'removed'
  if (base.name !== working.name || base.class !== working.class || base.nodes.length !== working.nodes.length) return 'modified'
  const before = new Map(base.nodes.map(node => [node.id, node]))
  for (const node of working.nodes) {
    const old = before.get(node.id)
    if (!old || nodeChange(old, node) || old.pins.length !== node.pins.length) return 'modified'
    const pins = new Map(old.pins.map(pin => [pin.id, pin]))
    for (const pin of node.pins) {
      const previous = pins.get(pin.id)
      if (!previous || pinFields(previous) !== pinFields(pin)) return 'modified'
      const oldLinks = new Set(previous.links.map(link => pinKey(link.node, link.pin)))
      const newLinks = new Set(pin.links.map(link => pinKey(link.node, link.pin)))
      if (oldLinks.size !== newLinks.size || [...newLinks].some(link => !oldLinks.has(link))) return 'modified'
    }
  }
  return undefined
}

export function compareScenes(base: Scene, working: Scene, comparable: boolean) {
  const marks = { base: emptyMarks(), working: emptyMarks() }
  const changes: Change[] = []
  if (!comparable) return { marks, changes }

  function markNode(node: SceneNode, kind: ChangeKind, side: Side) {
    marks[side].nodes.set(node.data.id, kind)
    changes.push({ kind, label: node.data.title || node.data.name, selection: { node: node.data.id } })
  }
  for (const old of base.nodes) {
    const current = working.byNode.get(old.data.id)
    if (!current) {
      markNode(old, 'removed', 'base')
      continue
    }
    const a = old.data
    const b = current.data
    const kind = nodeChange(a, b)
    if (kind) {
      marks.base.nodes.set(a.id, kind)
      markNode(current, kind, 'working')
    }
    const previous = new Map(a.pins.map(pin => [pin.id, pin]))
    const next = new Map(b.pins.map(pin => [pin.id, pin]))
    for (const pinId of new Set([...previous.keys(), ...next.keys()])) {
      const l = previous.get(pinId)
      const r = next.get(pinId)
      if (l && r && pinFields(l) === pinFields(r)) continue
      const pin = pinKey(a.id, pinId)
      const kind = !l ? 'added' : !r ? 'removed' : 'modified'
      if (l) marks.base.pins.set(pin, kind)
      if (r) marks.working.pins.set(pin, kind)
      changes.push({ kind, label: (b.title || b.name) + ' · ' + (r?.label || l?.label || pinId), selection: { node: a.id, pin } })
    }
  }
  for (const node of working.nodes) {
    if (!base.byNode.has(node.data.id)) markNode(node, 'added', 'working')
  }
  function markWires(from: Scene, to: Scene, side: Side, kind: 'added' | 'removed') {
    for (const wire of from.wires) {
      if (to.byWire.has(wire.key)) continue
      marks[side].wires.set(wire.key, kind)
      const title = (pin: ScenePin) => (from.byNode.get(pin.node)?.data.title ?? '') + ' · ' + pin.data.label
      changes.push({
        kind, label: title(wire.from) + ' → ' + title(wire.to),
        selection: { node: wire.from.node, pin: wire.from.key, wire: wire.key, to: wire.to.key },
      })
    }
  }
  markWires(base, working, 'base', 'removed')
  markWires(working, base, 'working', 'added')
  return { marks, changes }
}
