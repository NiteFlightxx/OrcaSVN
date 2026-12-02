import type { AssetStash } from '@/api/workflows'
import type { StashEntry } from '@/types'

export function stashRecords(full: AssetStash[], legacy: StashEntry[]) {
  return [
    ...full.map((entry) => ({ key: 'full:' + entry.id, id: entry.id, kind: 'full' as const,
      name: entry.name, branch: entry.identity.url, count: entry.nodes.length })),
    ...legacy.map((entry) => ({ key: 'legacy:' + entry.id, id: entry.id, kind: 'legacy' as const,
      name: entry.name, branch: entry.workspacePath, count: entry.files.length })),
  ]
}

export function selectedStashKey(records: ReturnType<typeof stashRecords>, id: unknown, kind: unknown) {
  if (typeof id === 'string') {
    const key = `${kind === 'legacy' ? 'legacy' : 'full'}:${id}`
    return records.some((entry) => entry.key === key) ? key : ''
  }
  return records[0]?.key || ''
}
